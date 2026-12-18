"""Independent TLS integration tests. Uses only disposable synthetic accounts/data."""
import argparse
from contextlib import closing
import email
import imaplib
import json
import os
from pathlib import Path
import secrets
import signal
import hashlib
import http.client
import http.server
import threading
import traceback
import sys
from urllib.parse import urlsplit
import smtplib
import socket
import sqlite3
import ssl
import subprocess
import tempfile
import time
import unittest
import uuid
from email.message import EmailMessage
from email.policy import SMTP

CONFIG = None


def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class StorageProxy(http.server.ThreadingHTTPServer):
    daemon_threads=True
    allow_reuse_address=True
    def handle_error(self,request,client_address):
        # Retain exception type/location only; never signed headers or arguments.
        error=sys.exc_info()[1]
        frames=traceback.extract_tb(sys.exc_info()[2])
        self.proxy_errors.append({"type":type(error).__name__,"location":[(Path(f.filename).name,f.lineno,f.name) for f in frames]})


class ProxyHandler(http.server.BaseHTTPRequestHandler):
    protocol_version="HTTP/1.1"
    def log_message(self,*args):
        pass
    def forward(self):
        self.connection.settimeout(5)
        if not self.server.available:
            self.send_response(503);self.send_header("Content-Length","0");self.end_headers();return
        if self.command=="GET":
            with self.server.stall_condition:
                self.server.get_requests+=1
                stalled=self.server.stall_gets
                if stalled:
                    self.server.active_stalled_gets+=1
                    self.server.stall_condition.notify_all()
            if stalled:
                try:self.server.release_gets.wait(timeout=4)
                finally:
                    with self.server.stall_condition:self.server.active_stalled_gets-=1
        size=int(self.headers.get("Content-Length","0"))
        if size>16*1024*1024:
            self.send_error(413);return
        body=self.rfile.read(size) if size else None
        upstream=self.server.upstream
        connection=http.client.HTTPConnection(upstream.hostname,upstream.port,timeout=5)
        try:
            headers={k:v for k,v in self.headers.items() if k.lower() not in ("connection","transfer-encoding")}
            connection.request(self.command,self.path,body=body,headers=headers)
            response=connection.getresponse();data=response.read(16*1024*1024+1)
            if self.command=="PUT" and self.server.fail_put_response_once and response.status in (200,201):
                self.server.fail_put_response_once=False
                self.close_connection=True
                self.connection.shutdown(socket.SHUT_RDWR)
                self.connection.close()
                return
            self.send_response(response.status)
            for key,value in response.getheaders():
                if key.lower() not in ("connection","transfer-encoding","content-length","server","date"):
                    self.send_header(key,value)
            self.send_header("Content-Length",str(len(data)));self.end_headers()
            if self.command!="HEAD":self.wfile.write(data)
        finally:connection.close()
    do_GET=forward
    do_PUT=forward
    do_DELETE=forward
    do_HEAD=forward
    do_POST=forward


class Protocol(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp = tempfile.TemporaryDirectory(prefix="mail-engine-protocol-")
        cls.data = Path(cls.temp.name) / "data"
        cls.env = os.environ.copy()
        cls.env.update(RUST_LOG="mail_engine=debug", MAIL_ENGINE_BLOB_BACKEND="filesystem", MAIL_ENGINE_DATA=str(cls.data), MAIL_ENGINE_TLS_CERT=CONFIG.cert,
                       MAIL_ENGINE_TLS_KEY=CONFIG.key, MAIL_ENGINE_IMAP_ADDR=f"127.0.0.1:{port()}",
                       MAIL_ENGINE_SMTP_ADDR=f"127.0.0.1:{port()}", MAIL_ENGINE_DAV_ADDR=f"127.0.0.1:{port()}")
        cls.s3 = None
        cls.proxy = None
        if CONFIG.s3_profile:
            import boto3
            from botocore.config import Config
            profile = json.loads(Path(CONFIG.s3_profile).read_text())
            upstream = urlsplit(profile["endpoint"])
            if upstream.hostname not in ("localhost", "127.0.0.1") or upstream.scheme != "http":
                raise RuntimeError("S3 fixture upstream must be local HTTP")
            cls.proxy = StorageProxy(("127.0.0.1", port()), ProxyHandler)
            cls.proxy.upstream = upstream
            cls.proxy.proxy_errors = []
            cls.proxy.available = True
            cls.proxy.fail_put_response_once = False
            cls.proxy.stall_gets = False
            cls.proxy.stall_condition = threading.Condition()
            cls.proxy.active_stalled_gets = 0
            cls.proxy.get_requests = 0
            cls.proxy.release_gets = threading.Event()
            cls.proxy.release_gets.set()
            cls.proxy_thread = threading.Thread(target=cls.proxy.serve_forever, daemon=True)
            cls.proxy_thread.start()
            profile["endpoint"] = f"http://127.0.0.1:{cls.proxy.server_port}"
            profile["prefix"] += "/tests-" + uuid.uuid4().hex
            cls.s3_profile = profile
            profile_path = Path(cls.temp.name) / "s3-profile.json"
            fd = os.open(profile_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "w") as f:
                json.dump(profile, f)
            cls.env.update(MAIL_ENGINE_BLOB_BACKEND="s3", MAIL_ENGINE_S3_CONFIG=str(profile_path))
            cls.s3 = boto3.client("s3", endpoint_url=profile["endpoint"], region_name=profile["region"],
                                  aws_access_key_id=profile["access_key"], aws_secret_access_key=profile["secret_key"],
                                  config=Config(signature_version="s3v4", retries={"max_attempts": 0},
                                                connect_timeout=2, read_timeout=5,
                                                s3={"addressing_style": "path"},
                                                request_checksum_calculation="when_required",
                                                response_checksum_validation="when_required"))
            cls.s3.head_bucket(Bucket=profile["bucket"])
        cls.imap_port = int(cls.env["MAIL_ENGINE_IMAP_ADDR"].rsplit(":", 1)[1])
        cls.smtp_port = int(cls.env["MAIL_ENGINE_SMTP_ADDR"].rsplit(":", 1)[1])
        cls.dav_port = int(cls.env["MAIL_ENGINE_DAV_ADDR"].rsplit(":", 1)[1])
        cls.ctx = ssl.create_default_context(cafile=CONFIG.ca)
        cls.accounts = [("one@protocol.test", secrets.token_urlsafe(24)),
                        ("two@protocol.test", secrets.token_urlsafe(24))]
        for login, password in cls.accounts:
            result = subprocess.run([CONFIG.binary, "create-account", login], input=password + "\n",
                                    text=True, capture_output=True, env=cls.env)
            if result.returncode:
                raise RuntimeError("synthetic account creation failed: " + result.stderr)
        cls.start()

    @classmethod
    def start(cls):
        cls.server_generation = getattr(cls, "server_generation", 0) + 1
        cls.log = open(Path(cls.temp.name) / "server.log", "ab")
        cls.server = subprocess.Popen([CONFIG.binary, "serve"], env=cls.env,
                                      stdout=cls.log, stderr=cls.log)
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            if cls.server.poll() is not None:
                raise RuntimeError("local test server exited; see private test log")
            try:
                with socket.create_connection(("127.0.0.1", cls.imap_port), timeout=.2):
                    return
            except OSError:
                time.sleep(.05)
        raise RuntimeError("local TLS listener not ready")

    @classmethod
    def stop(cls, kill=False):
        cls.server.send_signal(signal.SIGKILL if kill else signal.SIGINT)
        cls.server.wait(timeout=10)
        cls.log.close()

    @classmethod
    def tearDownClass(cls):
        if cls.server.poll() is None:
            cls.stop()
        if cls.s3:
            if cls.proxy.proxy_errors:
                print("SANITIZED_PROXY_ERRORS",json.dumps(cls.proxy.proxy_errors[:3]),file=sys.stderr)
            prefix = cls.s3_profile["prefix"] + "/"
            while True:
                result = cls.s3.list_objects_v2(Bucket=cls.s3_profile["bucket"], Prefix=prefix)
                objects = result.get("Contents", [])
                if not objects:
                    break
                for obj in objects:
                    if not obj["Key"].startswith(prefix):
                        raise AssertionError("refusing cleanup outside owned test namespace")
                    cls.s3.delete_object(Bucket=cls.s3_profile["bucket"], Key=obj["Key"])
            cls.s3.close()
        if cls.proxy:
            cls.proxy.shutdown()
            cls.proxy.server_close()
            cls.proxy_thread.join(timeout=5)
        cls.temp.cleanup()

    def connection(self, account=0):
        c = imaplib.IMAP4_SSL("localhost", self.imap_port, ssl_context=self.ctx, timeout=5)
        c.login(*self.accounts[account])
        c._mail_engine_server_generation = self.server_generation
        self.addCleanup(lambda: self.safe_logout(c))
        return c

    @staticmethod
    def safe_logout(c):
        try:
            c.logout()
        except (OSError, imaplib.IMAP4.error):
            pass
        finally:
            try:
                c.shutdown()
            except (OSError, AttributeError):
                pass

    def folder(self, c):
        name = "test-" + uuid.uuid4().hex[:12]
        self.assertEqual(c.create(name)[0], "OK")
        self.addCleanup(lambda: self.safe_delete(c, name))
        return name

    @classmethod
    def safe_delete(cls, c, name):
        # A restart invalidates old TLS sessions; their folders belong to the
        # disposable profile removed by tearDownClass, not the stale socket.
        if c.state == "LOGOUT" or getattr(c, "_mail_engine_server_generation", None) != cls.server_generation:
            return
        try:
            c.delete(name)
        except imaplib.IMAP4.abort:
            # A deliberate SIGKILL invalidates old sessions; the owned temporary
            # data directory is still removed after stopping the replacement.
            pass

    def fixture(self):
        msg = EmailMessage(policy=SMTP)
        msg["From"] = "Synthetic Sender <sender@example.test>"
        msg["To"] = self.accounts[0][0]
        msg["Subject"] = "Protocol attachment example"
        msg["Date"] = "Thu, 17 Dec 2026 18:00:00 +0000"
        msg["Message-ID"] = "<" + uuid.uuid4().hex + "@protocol.test>"
        msg.set_content("Synthetic body with a .dot-prefixed line.\n.second line\n")
        msg.add_attachment(bytes(range(256)), maintype="application", subtype="octet-stream", filename="bytes.bin")
        return msg.as_bytes()

    def blob_bytes(self, hash_value):
        if self.s3:
            response=self.s3.get_object(Bucket=self.s3_profile["bucket"], Key=self.s3_profile["prefix"]+"/blobs/"+hash_value)
            with closing(response["Body"]) as body:
                return body.read(16*1024*1024+1)
        return (self.data/"blobs"/hash_value).read_bytes()

    def test_01_capabilities_and_auth(self):
        c = self.connection()
        self.assertIn("IMAP4REV1", c.capabilities)
        self.assertIn("UIDPLUS", c.capabilities)
        bad = imaplib.IMAP4_SSL("localhost", self.imap_port, ssl_context=self.ctx, timeout=5)
        with self.assertRaises(imaplib.IMAP4.error):
            bad.login(self.accounts[0][0], "incorrect-password")
        bad.logout()

    def test_02_exact_append_fetch_mime_partial(self):
        c = self.connection(); folder = self.folder(c); raw = self.fixture()
        self.assertEqual(c.append(folder, None, None, raw)[0], "OK")
        self.assertEqual(c.select(folder)[1], [b"1"])
        result = c.uid("FETCH", "1", "(UID FLAGS RFC822.SIZE ENVELOPE BODYSTRUCTURE BODY.PEEK[])")
        self.assertEqual(result[0], "OK")
        body = next(v[1] for v in result[1] if isinstance(v, tuple))
        self.assertEqual(body, raw)
        parsed = email.message_from_bytes(body, policy=email.policy.default)
        self.assertEqual(next(parsed.iter_attachments()).get_payload(decode=True), bytes(range(256)))
        result = c.uid("FETCH", "1", "(BODY.PEEK[]<7.25>)")
        self.assertEqual(next(v[1] for v in result[1] if isinstance(v, tuple)), raw[7:32])
        result = c.uid("FETCH", "1", "(BODY.PEEK[2])")
        self.assertEqual(result[0], "OK")
        import base64
        self.assertEqual(base64.b64decode(next(v[1] for v in result[1] if isinstance(v, tuple))), bytes(range(256)))

    def test_03_flags_search_readonly(self):
        c=self.connection();f=self.folder(c);c.append(f,None,None,self.fixture());c.select(f)
        self.assertEqual(c.uid("STORE","1","+FLAGS",r"(\Seen \Flagged)")[0],"OK")
        self.assertEqual(c.uid("SEARCH",None,"SEEN","FLAGGED")[1],[b"1"])
        self.assertEqual(c.uid("SEARCH",None,"UNSEEN")[1],[b""])
        self.assertEqual(c.uid("SEARCH",None,"SUBJECT",'"attachment"')[1],[b"1"])
        self.assertEqual(c.select(f,readonly=True)[0],"OK")
        self.assertEqual(c.uid("STORE","1","+FLAGS",r"(\Deleted)")[0],"NO")

    def test_04_copy_move_expunge_monotonic_uid(self):
        c=self.connection();a=self.folder(c);b=self.folder(c);c.append(a,None,None,self.fixture());c.select(a)
        self.assertEqual(c.uid("COPY","1",b)[0],"OK")
        self.assertEqual(c.uid("MOVE","1",b)[0],"OK")
        self.assertEqual(c.select(a)[1],[b"0"])
        c.append(a,None,None,self.fixture());c.select(a)
        self.assertEqual(c.uid("SEARCH",None,"ALL")[1],[b"2"])
        c.uid("STORE","2","+FLAGS",r"(\Deleted)")
        self.assertEqual(c.expunge()[0],"OK");self.assertEqual(c.uid("SEARCH",None,"ALL")[1],[b""])
        self.assertEqual(c.select(b)[1],[b"2"])

    def test_05_subscriptions_status_rename(self):
        c=self.connection();f=self.folder(c)
        self.assertEqual(c.unsubscribe(f)[0],"OK");self.assertFalse(any(f.encode() in x for x in c.lsub()[1] if x))
        self.assertEqual(c.subscribe(f)[0],"OK");self.assertTrue(any(f.encode() in x for x in c.lsub()[1] if x))
        self.assertEqual(c.status(f,"(MESSAGES RECENT UIDNEXT UIDVALIDITY UNSEEN)")[0],"OK")
        moved=f+"-renamed";self.assertEqual(c.rename(f,moved)[0],"OK");self.assertEqual(c.rename(moved,f)[0],"OK")
        self.assertEqual(c.noop()[0],"OK")

    def test_06_cross_account_folder_denial(self):
        one=self.connection();f=self.folder(one);one.append(f,None,None,self.fixture())
        two=self.connection(1)
        self.assertEqual(two.select(f)[0],"NO")
        self.assertEqual(two.status(f,"(MESSAGES)")[0],"NO")
        self.assertEqual(two.append(f,None,None,self.fixture())[0],"NO")

    def test_07_idle_concurrent_notifications_and_partial_done(self):
        c=self.connection();f=self.folder(c);c.select(f)
        other=self.connection();other.select(f)
        tag=c._new_tag();c.send(tag+b" IDLE\r\n");self.assertTrue(c.readline().startswith(b"+"))
        other.append(f,None,None,self.fixture())
        for _ in range(5):
            if b"1 EXISTS" in c.readline():break
        else:self.fail("IDLE did not notify append")
        c.send(b"DO")
        other.uid("STORE","1","+FLAGS",r"(\Flagged)")
        time.sleep(.1);c.send(b"NE\r\n")
        for _ in range(10):
            if c.readline().startswith(tag+b" OK"):break
        else:self.fail("partial DONE lost after notification")
        self.assertEqual(c.noop()[0],"OK")

    def test_08_smtp_capture_and_sender_denial(self):
        login,password=self.accounts[0];raw=self.fixture()
        def captures():
            with closing(sqlite3.connect(f"file:{self.data/'metadata.sqlite'}?mode=ro",uri=True)) as db:
                return db.execute("SELECT blob_hash,state FROM submissions ORDER BY rowid").fetchall()
        before=len(captures())
        with smtplib.SMTP_SSL("localhost",self.smtp_port,context=self.ctx,timeout=5) as s:
            s.login(login,password)
            self.assertEqual(s.mail("forged@protocol.test")[0],553)
            self.assertEqual(s.sendmail(login,[self.accounts[1][0]],raw),{})
            self.assertEqual(len(captures()),before+1)
            # A second deliberate transaction is not silently content-deduplicated.
            self.assertEqual(s.sendmail(login,[self.accounts[1][0]],raw),{})
            self.assertEqual(len(captures()),before+2)
        h,state=captures()[-1]
        self.assertEqual(state,"captured");self.assertEqual(self.blob_bytes(h),raw)

    def test_09_tls_hostname_and_literal_limit(self):
        with socket.create_connection(("127.0.0.1",self.imap_port),timeout=5) as s:
            with self.assertRaises(ssl.SSLCertVerificationError):self.ctx.wrap_socket(s,server_hostname="wrong.example.test")
        with socket.create_connection(("127.0.0.1",self.imap_port),timeout=5) as raw:
            with self.ctx.wrap_socket(raw,server_hostname="localhost") as s:
                with s.makefile("rb") as stream:
                    stream.readline()
                    s.sendall(b"A APPEND INBOX {999999999}\r\n")
                    self.assertIn(b"TOOBIG",stream.readline())

    def test_10_recent_assignment_and_inbox_rename(self):
        c=self.connection(1);c.append("INBOX",None,None,self.fixture());c.select("INBOX")
        self.assertEqual(c.search(None,"RECENT")[1],[b"1"])
        other=self.connection(1);other.select("INBOX");self.assertEqual(other.search(None,"RECENT")[1],[b""])
        original=c.response("UIDVALIDITY")[1][0]
        name="renamed-inbox-"+uuid.uuid4().hex[:8]
        self.assertEqual(c.rename("INBOX",name)[0],"OK");self.assertEqual(c.select(name)[1],[b"1"])
        self.assertEqual(c.response("UIDVALIDITY")[1][0],original)
        self.assertEqual(c.select("INBOX")[1],[b"0"])
        c.delete(name)

    def test_11_other_client_expunge_preserves_sequence_mapping(self):
        c=self.connection();f=self.folder(c)
        for _ in range(2):c.append(f,None,None,self.fixture())
        c.select(f);other=self.connection();other.select(f)
        other.uid("STORE","1","+FLAGS",r"(\Deleted)");other.expunge()
        result=c.fetch("2","(UID FLAGS)")
        self.assertEqual(result[0],"OK");self.assertIn(b"UID 2",b" ".join(v for v in result[1] if isinstance(v,bytes)))
        result=c.fetch("1","(UID)");self.assertFalse(any(b"UID 2" in v for v in result[1] if isinstance(v,bytes)))
        c.noop();result=c.fetch("1","(UID)")
        self.assertIn(b"UID 2",b" ".join(v for v in result[1] if isinstance(v,bytes)))

    def test_12_concurrent_flags_do_not_lose_updates(self):
        from concurrent.futures import ThreadPoolExecutor
        from threading import Barrier
        c=self.connection();f=self.folder(c);c.append(f,None,None,self.fixture());c.select(f)
        other=self.connection();other.select(f)
        for _ in range(8):
            c.uid("STORE","1","FLAGS","()")
            barrier=Barrier(2)
            def update(client,flag):
                barrier.wait(timeout=5)
                return client.uid("STORE","1","+FLAGS",flag)[0]
            with ThreadPoolExecutor(max_workers=2) as pool:
                first=pool.submit(update,c,r"(\Flagged)");second=pool.submit(update,other,r"(\Answered)")
                self.assertEqual(first.result(timeout=5),"OK");self.assertEqual(second.result(timeout=5),"OK")
            data=b" ".join(x for x in c.uid("FETCH","1","(FLAGS)")[1] if isinstance(x,bytes))
            self.assertIn(b"\\Flagged",data);self.assertIn(b"\\Answered",data)

    def test_13_search_decodes_encoded_mime_body(self):
        c=self.connection();f=self.folder(c)
        msg=EmailMessage(policy=SMTP);msg["Subject"]="Encoded MIME";msg.set_content("A uniquely searchable decoded phrase.",cte="base64")
        c.append(f,None,None,msg.as_bytes());c.select(f)
        self.assertEqual(c.uid("SEARCH",None,"BODY",'"uniquely searchable"')[1],[b"1"])
        self.assertEqual(c.uid("SEARCH",None,"TEXT",'"decoded phrase"')[1],[b"1"])

    def test_14_smtp_requires_authentication(self):
        with smtplib.SMTP_SSL("localhost",self.smtp_port,context=self.ctx,timeout=5) as s:
            s.ehlo();self.assertEqual(s.mail(self.accounts[0][0])[0],530)
            with self.assertRaises(smtplib.SMTPAuthenticationError):s.login(self.accounts[0][0],"incorrect-password")

    def test_15_concurrent_append_allocates_distinct_uids(self):
        from concurrent.futures import ThreadPoolExecutor
        c=self.connection();f=self.folder(c);fixture=self.fixture()
        def append_batch(_):
            other=imaplib.IMAP4_SSL("localhost",self.imap_port,ssl_context=self.ctx,timeout=5)
            try:
                other.login(*self.accounts[0])
                for _ in range(4):
                    if other.append(f,None,None,fixture)[0]!="OK":raise AssertionError("append failed")
            finally:self.safe_logout(other)
        with ThreadPoolExecutor(max_workers=4) as pool:list(pool.map(append_batch,range(4)))
        c.select(f);self.assertEqual(c.uid("SEARCH",None,"ALL")[1][0].split(),[str(i).encode() for i in range(1,17)])

    def test_16_diagnostics_exclude_credentials_and_content(self):
        log=(Path(self.temp.name)/"server.log").read_text()
        self.assertIn("local protocol command",log)
        for login,password in self.accounts:
            self.assertNotIn(login,log);self.assertNotIn(password,log)
        self.assertNotIn("uniquely searchable decoded phrase",log)
        self.assertNotIn("Protocol attachment example",log)
        self.assertNotIn("sender@example.test",log)

    def test_17_public_bind_is_rejected(self):
        with tempfile.TemporaryDirectory(prefix="mail-engine-bind-negative-") as directory:
            env=self.env.copy();env["MAIL_ENGINE_DATA"]=directory;env["MAIL_ENGINE_IMAP_ADDR"]="0.0.0.0:19993"
            result=subprocess.run([CONFIG.binary,"serve"],env=env,capture_output=True,text=True,timeout=5)
            self.assertNotEqual(result.returncode,0);self.assertIn("loopback",result.stderr)

    def test_18_backend_mismatch_is_rejected(self):
        env=self.env.copy()
        if self.s3:
            env["MAIL_ENGINE_BLOB_BACKEND"]="filesystem"
        else:
            profile={"endpoint":"http://127.0.0.1:9","bucket":"synthetic-bucket","region":"test","prefix":"different","access_key":"synthetic-key","secret_key":"synthetic-secret"}
            p=Path(self.temp.name)/"mismatch.json"
            fd=os.open(p,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
            with os.fdopen(fd,"w") as f:json.dump(profile,f)
            env.update(MAIL_ENGINE_BLOB_BACKEND="s3",MAIL_ENGINE_S3_CONFIG=str(p))
        result=subprocess.run([CONFIG.binary,"status"],env=env,capture_output=True,text=True,timeout=10)
        self.assertNotEqual(result.returncode,0);self.assertIn("backend does not match",result.stderr)
        c=self.connection();self.assertEqual(c.select("INBOX")[0],"OK")

    def test_19_s3_outage_recovery_has_no_visible_partial_message(self):
        if not self.s3:self.skipTest("S3-compatible fixture not selected")
        c=self.connection();f=self.folder(c);raw=self.fixture();c.select(f)
        self.proxy.available=False
        try:self.assertEqual(c.append(f,None,None,raw)[0],"NO")
        finally:self.proxy.available=True
        self.assertEqual(c.uid("SEARCH",None,"ALL")[1],[b""])
        self.assertEqual(c.append(f,None,None,raw)[0],"OK")
        self.assertEqual(c.uid("SEARCH",None,"ALL")[1],[b"1"])

    def test_20_s3_uncertain_put_keeps_orphan_recoverable(self):
        if not self.s3:self.skipTest("S3-compatible fixture not selected")
        c=self.connection();f=self.folder(c);raw=self.fixture();c.select(f)
        h=hashlib.sha256(raw).hexdigest();self.proxy.fail_put_response_once=True
        self.assertEqual(c.append(f,None,None,raw)[0],"NO")
        self.assertEqual(c.uid("SEARCH",None,"ALL")[1],[b""])
        self.assertEqual(self.blob_bytes(h),raw)
        self.assertEqual(c.append(f,None,None,raw)[0],"OK")
        self.assertEqual(c.uid("SEARCH",None,"ALL")[1],[b"1"])

    def test_21_submission_reply_loss_preserves_attempts(self):
        from smtp_proxy import TLSProxy
        raw=self.fixture();login,password=self.accounts[0]
        with closing(sqlite3.connect(f"file:{self.data/'metadata.sqlite'}?mode=ro",uri=True)) as db:
            before=db.execute("SELECT count(*) FROM submissions").fetchone()[0]
        with TLSProxy(0,self.smtp_port,CONFIG.cert,CONFIG.key,CONFIG.ca) as proxy:
            proxy.drop_next_success=True
            with self.assertRaises(smtplib.SMTPServerDisconnected):
                with smtplib.SMTP_SSL("localhost",proxy.server_address[1],context=self.ctx,timeout=5) as client:
                    client.login(login,password);client.sendmail(login,[self.accounts[1][0]],raw)
            with smtplib.SMTP_SSL("localhost",proxy.server_address[1],context=self.ctx,timeout=5) as client:
                client.login(login,password)
                client.mail(login);client.rcpt(self.accounts[1][0])
                code,answer=client.data(raw)
                self.assertEqual(code,250);self.assertIn(b"Captured as ",answer)
            records=[x for x in proxy.records if x["command"]=="DATA"]
            self.assertEqual([x["relayed"] for x in records],[False,True])
            self.assertEqual(len({x["receipt"] for x in records}),2)
        with closing(sqlite3.connect(f"file:{self.data/'metadata.sqlite'}?mode=ro",uri=True)) as db:
            self.assertEqual(db.execute("SELECT count(*) FROM submissions").fetchone()[0],before+2)
            deadline=time.monotonic()+2
            while True:
                attempts=db.execute("SELECT s.id,s.blob_hash,r.session,r.reply_state FROM submissions s JOIN submission_replies r ON r.submission=s.id ORDER BY s.rowid DESC LIMIT 2").fetchall()
                if all(row[3]=="written" for row in attempts) or time.monotonic()>deadline:break
                time.sleep(.01)
        self.assertEqual(len(attempts),2);self.assertNotEqual(attempts[0][2],attempts[1][2])
        for receipt,h,session,state in attempts:
            self.assertEqual(self.blob_bytes(h),raw);self.assertEqual(state,"written")
        # A server-side written reply cannot prove the client received it.

    def test_22_stalled_objects_do_not_block_control_or_metadata(self):
        if not self.s3:self.skipTest("S3-compatible fixture not selected")
        from concurrent.futures import ThreadPoolExecutor
        owner=self.connection();f=self.folder(owner);raw=self.fixture();owner.append(f,None,None,raw)
        slow=[self.connection() for _ in range(4)]
        for c in slow:c.select(f)
        self.proxy.release_gets.clear();self.proxy.stall_gets=True
        with ThreadPoolExecutor(max_workers=4) as pool:
            futures=[pool.submit(c.uid,"FETCH","1","(BODY.PEEK[])") for c in slow]
            try:
                with self.proxy.stall_condition:
                    self.assertTrue(self.proxy.stall_condition.wait_for(lambda:self.proxy.active_stalled_gets==4,timeout=3))
                    before=self.proxy.get_requests
                control=imaplib.IMAP4_SSL("localhost",self.imap_port,ssl_context=self.ctx,timeout=2)
                self.addCleanup(lambda:self.safe_logout(control))
                control.login(*self.accounts[0]);self.assertEqual(control.noop()[0],"OK");control.select(f)
                self.assertEqual(control.uid("FETCH","1","(UID FLAGS RFC822.SIZE INTERNALDATE)")[0],"OK")
                self.assertEqual(control.uid("SEARCH",None,"ALL")[1],[b"1"])
                with smtplib.SMTP_SSL("localhost",self.smtp_port,context=self.ctx,timeout=2) as smtp:
                    self.assertEqual(smtp.ehlo()[0],250);self.assertEqual(smtp.noop()[0],250)
                with self.proxy.stall_condition:self.assertEqual(self.proxy.get_requests,before)
            finally:
                self.proxy.stall_gets=False;self.proxy.release_gets.set()
            for future in futures:
                result=future.result(timeout=5);self.assertEqual(result[0],"OK")
                self.assertEqual(next(x[1] for x in result[1] if isinstance(x,tuple)),raw)

    def test_23_complete_backup_restores_without_source_storage(self):
        c=self.connection();f=self.folder(c);raw=self.fixture()
        self.assertEqual(c.append(f,r"(\Flagged)",None,raw)[0],"OK");c.select(f)
        validity=c.response("UIDVALIDITY")[1][0]
        backup=Path(self.temp.name)/"complete-backup"
        result=subprocess.run([CONFIG.binary,"backup",str(backup)],env=self.env,capture_output=True,text=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr)
        self.assertEqual(subprocess.run([CONFIG.binary,"verify-backup",str(backup)],env=self.env,capture_output=True,timeout=10).returncode,0)
        before=hashlib.sha256((backup/"metadata.sqlite").read_bytes()).hexdigest()
        restored=Path(self.temp.name)/"restored-profile"
        # Restore must not discover/contact the original storage configuration.
        broken=self.env.copy();broken["MAIL_ENGINE_S3_CONFIG"]="/nonexistent/private-profile"
        if self.proxy:self.proxy.available=False
        child=None;client=None
        try:
            result=subprocess.run([CONFIG.binary,"restore-filesystem",str(backup),str(restored)],env=broken,capture_output=True,text=True,timeout=20)
            self.assertEqual(result.returncode,0,result.stderr)
            tables=["principals","mailboxes","folders","messages","submissions","submission_replies","subscriptions"]
            with closing(sqlite3.connect(backup/"metadata.sqlite")) as original,closing(sqlite3.connect(restored/"metadata.sqlite")) as recovered:
                for table in tables:
                    self.assertEqual(sorted(original.execute("SELECT * FROM "+table).fetchall()),sorted(recovered.execute("SELECT * FROM "+table).fetchall()),table)
                self.assertEqual(recovered.execute("SELECT backend_identity FROM storage_configuration").fetchone()[0],"filesystem-v1")
            env=self.env.copy();env.update(MAIL_ENGINE_DATA=str(restored),MAIL_ENGINE_BLOB_BACKEND="filesystem",MAIL_ENGINE_IMAP_ADDR=f"127.0.0.1:{port()}",MAIL_ENGINE_SMTP_ADDR=f"127.0.0.1:{port()}", MAIL_ENGINE_DAV_ADDR=f"127.0.0.1:{port()}")
            child=subprocess.Popen([CONFIG.binary,"serve"],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            number=int(env["MAIL_ENGINE_IMAP_ADDR"].rsplit(":",1)[1]);deadline=time.monotonic()+5
            while True:
                try:
                    client=imaplib.IMAP4_SSL("localhost",number,ssl_context=self.ctx,timeout=2);break
                except ConnectionRefusedError:
                    if time.monotonic()>deadline:raise
                    time.sleep(.05)
            client.login(*self.accounts[0]);self.assertEqual(client.select(f)[0],"OK")
            self.assertEqual(client.response("UIDVALIDITY")[1][0],validity)
            result=client.uid("FETCH","1","(FLAGS BODY.PEEK[])")
            self.assertEqual(next(x[1] for x in result[1] if isinstance(x,tuple)),raw)
            self.assertIn(b"\\Flagged",next(x[0] for x in result[1] if isinstance(x,tuple)))
        finally:
            if client:self.safe_logout(client)
            if child:
                child.send_signal(signal.SIGINT);child.wait(timeout=5)
            if self.proxy:self.proxy.available=True
        self.assertEqual(hashlib.sha256((backup/"metadata.sqlite").read_bytes()).hexdigest(),before)
        self.assertEqual(c.noop()[0],"OK")

    def test_24_failed_storage_backup_publishes_nothing(self):
        if not self.s3:self.skipTest("S3-compatible fixture not selected")
        c=self.connection();f=self.folder(c);c.append(f,None,None,self.fixture())
        destination=Path(self.temp.name)/"failed-backup"
        self.proxy.available=False
        try:
            result=subprocess.run([CONFIG.binary,"backup",str(destination)],env=self.env,capture_output=True,text=True,timeout=15)
            self.assertNotEqual(result.returncode,0)
        finally:self.proxy.available=True
        self.assertFalse(destination.exists())
        self.assertFalse(list(Path(self.temp.name).glob(".mail-engine-snapshot-*")))
        self.assertEqual(c.select(f)[1],[b"1"])

    def test_25_online_snapshot_has_consistent_uid_frontier(self):
        from concurrent.futures import ThreadPoolExecutor
        owner=self.connection();f=self.folder(owner);raw=self.fixture();started=threading.Event();stop=threading.Event()
        def writer():
            client=imaplib.IMAP4_SSL("localhost",self.imap_port,ssl_context=self.ctx,timeout=5)
            count=0
            try:
                client.login(*self.accounts[0])
                while not stop.is_set() and count<64:
                    self.assertEqual(client.append(f,None,None,raw)[0],"OK");count+=1;started.set()
                    stop.wait(.005)
            finally:self.safe_logout(client)
            return count
        with ThreadPoolExecutor(max_workers=1) as pool:
            future=pool.submit(writer)
            try:
                self.assertTrue(started.wait(timeout=3))
                snapshot=Path(self.temp.name)/"online-backup"
                result=subprocess.run([CONFIG.binary,"backup",str(snapshot)],env=self.env,capture_output=True,text=True,timeout=30)
                self.assertEqual(result.returncode,0,result.stderr)
            finally:stop.set()
            final=future.result(timeout=5)
        with closing(sqlite3.connect(snapshot/"metadata.sqlite")) as db:
            validity,next_uid=db.execute("SELECT validity,next_uid FROM folders WHERE name=?",(f,)).fetchone()
            rows=db.execute("SELECT m.uid FROM messages m JOIN folders f ON f.id=m.folder WHERE f.name=? ORDER BY m.uid",(f,)).fetchall()
            self.assertEqual(rows,[(i,) for i in range(1,next_uid)])
            self.assertGreaterEqual(len(rows),1);self.assertLessEqual(len(rows),final)
        self.assertEqual(subprocess.run([CONFIG.binary,"verify-backup",str(snapshot)],capture_output=True,timeout=10).returncode,0)

    def test_26_deep_mime_cannot_abort_service_or_hide_original_bytes(self):
        c=self.connection();f=self.folder(c)
        depth=1024
        raw=b"Subject: Guarded synthetic depth\r\n"+b"".join(f"Content-Type: multipart/mixed; boundary=b{i}\r\n\r\n--b{i}\r\n".encode() for i in range(depth))+b"Content-Type: text/plain\r\n\r\nsynthetic depth test\r\n"+b"".join(f"\r\n--b{i}--\r\n".encode() for i in reversed(range(depth)))
        self.assertEqual(c.append(f,None,None,raw)[0],"OK");c.select(f)
        self.assertEqual(c.uid("FETCH","1","(BODYSTRUCTURE)")[0],"NO")
        self.assertIsNone(self.server.poll());self.assertEqual(c.noop()[0],"OK")
        result=c.uid("FETCH","1","(BODY.PEEK[])")
        self.assertEqual(next(x[1] for x in result[1] if isinstance(x,tuple)),raw)
        self.assertEqual(c.uid("FETCH","1","(ENVELOPE BODY.PEEK[HEADER])")[0],"OK")
        self.assertEqual(c.uid("SEARCH",None,"BODY",'"depth test"')[0],"NO")
        self.assertEqual(c.uid("SEARCH",None,"SUBJECT",'"Guarded synthetic depth"')[1],[b"1"])
        self.assertEqual(c.append(f,None,None,self.fixture())[0],"OK")
        self.assertEqual(c.uid("FETCH","2","(BODYSTRUCTURE)")[0],"OK")
        other=self.connection(1);self.assertEqual(other.noop()[0],"OK")

    def test_27_hierarchy_rename_collision_and_deleted_parent(self):
        c=self.connection();root='tree-'+uuid.uuid4().hex[:8]
        leaf=root+'/projects/2026'
        self.assertEqual(c.create(leaf+'/')[0],'OK')
        rows=c.list('""','"'+root+'*"')[1]
        self.assertTrue(any(b'\\HasChildren' in row and ('"'+root+'"').encode() in row for row in rows))
        self.assertTrue(any(b'\\HasNoChildren' in row and leaf.encode() in row for row in rows))
        self.assertEqual(len(c.list('""','"'+root+'/%"')[1]),1)
        self.assertEqual(c.append(leaf,None,None,self.fixture())[0],'OK');c.select(leaf)
        validity=c.response('UIDVALIDITY')[1]
        self.assertEqual(c.create(root+'-dest')[0],'OK')
        self.assertEqual(c.rename(root,root+'-dest')[0],'NO')
        self.assertEqual(c.select(leaf)[0],'OK')
        self.assertEqual(c.rename(root,root+'/loop')[0],'NO')
        self.assertEqual(c.delete(root+'/projects')[0],'OK')
        rows=c.list('""','"'+root+'/projects"')[1]
        self.assertTrue(any(b'\\Noselect' in row and b'\\HasChildren' in row for row in rows))
        self.assertEqual(c.rename(root,root+'-moved')[0],'OK')
        self.assertEqual(c.select(root+'-moved/projects/2026')[0],'OK')
        self.assertEqual(c.response('UIDVALIDITY')[1],validity)
        self.assertEqual(c.uid('SEARCH',None,'ALL')[1],[b'1'])

    def test_28_international_mailboxes_and_subscription_lifetime(self):
        import base64
        def wire(text):
            out='';pending=''
            for ch in text:
                if ' '<=ch<='~':
                    if pending:out+='&'+base64.b64encode(pending.encode('utf-16-be')).decode().rstrip('=').replace('/',',')+'-';pending=''
                    out+='&-' if ch=='&' else ch
                else:pending+=ch
            if pending:out+='&'+base64.b64encode(pending.encode('utf-16-be')).decode().rstrip('=').replace('/',',')+'-'
            return out
        c=self.connection();root='intl-'+uuid.uuid4().hex[:8];name=root+'/'+wire('旅行 & Café 📬')
        qname='\"'+name+'\"'
        self.assertEqual(c.create(qname)[0],'OK');self.assertEqual(c.append(qname,None,None,self.fixture())[0],'OK')
        self.assertEqual(c.select(qname)[0],'OK');v=c.response('UIDVALIDITY')[1]
        self.assertTrue(any(name.encode() in row for row in c.list('""','"'+root+'/*"')[1]))
        c.logout();c=self.connection();self.assertEqual(c.select(qname)[0],'OK');self.assertEqual(c.response('UIDVALIDITY')[1],v)
        self.assertEqual(c.delete(qname)[0],'OK')
        self.assertTrue(any(name.encode() in row for row in c.lsub()[1] if row))
        self.assertEqual(c.unsubscribe(qname)[0],'OK');c.logout();c=self.connection()
        self.assertFalse(any(name.encode() in row for row in c.lsub()[1] if row))
        for bad in [root+'/&oops',root+'/&AGE-',root+'/&2AA-',root+'//bad']:
            self.assertEqual(c.create(bad)[0],'NO')
        self.assertEqual(c.noop()[0],'OK')

    def test_29_nested_attached_message_sections(self):
        c=self.connection();f=self.folder(c)
        grand=b'From: grand@example.test\r\nSubject: Grandchild\r\nContent-Type: text/plain\r\n\r\ngrandchild body\r\n'
        innerhead=b'From: inner@example.test\r\nSubject: Attached message\r\nX-Fold: alpha\r\n beta\r\nContent-Type: multipart/mixed; boundary=i\r\n\r\n'
        innerbody=b'--i\r\nContent-Type: text/plain\r\n\r\ninner text\r\n--i\r\nContent-Type: message/rfc822\r\n\r\n'+grand+b'\r\n--i--\r\n'
        inner=innerhead+innerbody
        wrapper=b'Content-Type: message/rfc822\r\nContent-Disposition: attachment; filename=forward.eml\r\n\r\n'
        raw=b'From: outer@example.test\r\nSubject: Forwarded messages\r\nContent-Type: multipart/mixed; boundary=o\r\n\r\n--o\r\nContent-Type: text/plain\r\n\r\nouter\r\n--o\r\n'+wrapper+inner+b'\r\n--o--\r\n'
        c.append(f,None,None,raw);c.select(f)
        def fetch(section):
            status,rows=c.uid('FETCH','1','(BODY.PEEK['+section+'])');self.assertEqual(status,'OK')
            return next((row[1] for row in rows if isinstance(row,tuple)),None)
        self.assertEqual(fetch('2'),inner)
        self.assertEqual(fetch('2.MIME'),wrapper)
        self.assertEqual(fetch('2.HEADER'),innerhead)
        self.assertEqual(fetch('2.TEXT'),innerbody)
        self.assertEqual(fetch('2.1'),b'inner text')
        self.assertEqual(fetch('2.2.HEADER'),grand.split(b'\r\n\r\n')[0]+b'\r\n\r\n')
        self.assertEqual(fetch('2.2.1'),b'grandchild body\r\n')
        self.assertEqual(fetch('2.HEADER.FIELDS (SUBJECT X-FOLD)'),b'Subject: Attached message\r\nX-Fold: alpha\r\n beta\r\n\r\n')
        self.assertIsNone(fetch('2.1.HEADER'));self.assertIsNone(fetch('2.9'))
        status,rows=c.uid('FETCH','1','(BODYSTRUCTURE)');self.assertEqual(status,'OK');self.assertIn(b'Grandchild',b''.join(x for x in rows if isinstance(x,bytes)))
        self.assertEqual(c.uid('FETCH','1','(BODY.PEEK[2.TEXT]<3.17>)')[1][0][1],innerbody[3:20])
        self.assertEqual(c.uid('SEARCH',None,'UNSEEN')[1],[b'1'])

    def test_30_examine_preserves_recent_and_read_state(self):
        c=self.connection();f=self.folder(c);c.append(f,None,None,self.fixture())
        self.assertEqual(c.select(f,readonly=True)[0],'OK');self.assertEqual(c.response('RECENT')[1],[b'1'])
        c.uid('FETCH','1','(BODY[])');c.noop();c.logout()
        c=self.connection();c.select(f)
        self.assertEqual(c.response('RECENT')[1],[b'1'])
        self.assertEqual(c.uid('SEARCH',None,'UNSEEN')[1],[b'1'])
        c.logout();c=self.connection();c.select(f)
        self.assertEqual(c.response('RECENT')[1],[b'0'])

    def test_31_reconnect_reconciles_offline_mailbox_changes(self):
        c=self.connection();f=self.folder(c)
        originals=[self.fixture() for _ in range(4)]
        for raw in originals[:3]:c.append(f,None,None,raw)
        c.select(f);validity=c.response('UIDVALIDITY')[1];c.logout()
        other=self.connection();other.select(f)
        other.uid('STORE','2','+FLAGS',r'(\Seen \Flagged)')
        other.uid('STORE','1','+FLAGS',r'(\Deleted)');other.expunge();other.append(f,None,None,originals[3]);other.logout()
        c=self.connection();c.select(f);self.assertEqual(c.response('UIDVALIDITY')[1],validity)
        self.assertEqual(c.uid('SEARCH',None,'ALL')[1],[b'2 3 4'])
        self.assertEqual(c.uid('SEARCH',None,'SEEN','FLAGGED')[1],[b'2'])
        rows=c.uid('FETCH','2:4','(UID BODY.PEEK[])')[1]
        self.assertEqual([x[1] for x in rows if isinstance(x,tuple)],originals[1:])

    def test_32_smtp_session_reuse_reset_recipients_and_exact_bytes(self):
        raw=('From: '+self.accounts[0][0]+'\r\nTo: '+self.accounts[1][0]+'\r\nSubject: Client session compatibility\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\nCafé 日本語\r\n.first\r\n..second\r\n.\r\n').encode()
        with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:
            before=db.execute('select count(*) from submissions').fetchone()[0]
        with smtplib.SMTP_SSL('localhost',self.smtp_port,context=self.ctx,timeout=10) as smtp:
            smtp.ehlo();self.assertIn('8bitmime',smtp.esmtp_features);smtp.login(*self.accounts[0])
            self.assertEqual(smtp.mail(self.accounts[0][0])[0],250)
            self.assertEqual(smtp.rcpt(self.accounts[1][0])[0],250)
            self.assertEqual(smtp.rset()[0],250)
            self.assertEqual(smtp.docmd('DATA')[0],503)
            self.assertEqual(smtp.noop()[0],250)
            self.assertEqual(smtp.sendmail(self.accounts[0][0],[self.accounts[0][0],self.accounts[1][0]],raw,mail_options=['BODY=8BITMIME']),{})
            self.assertEqual(smtp.sendmail(self.accounts[0][0],[self.accounts[1][0]],raw),{})
        with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:
            self.assertEqual(db.execute('select count(*) from submissions').fetchone()[0],before+2)
            rows=db.execute('select recipients,blob_hash from submissions order by rowid desc limit 2').fetchall()
        self.assertEqual(json.loads(rows[0][0]),[self.accounts[1][0]])
        self.assertEqual(json.loads(rows[1][0]),[self.accounts[0][0],self.accounts[1][0]])
        for _,h in rows:self.assertEqual(self.blob_bytes(h),raw)

    def test_33_thousand_message_metadata_and_large_attachment(self):
        c=self.connection();c.sock.settimeout(30);f=self.folder(c)
        raw=b'From: scale@example.test\r\nSubject: Daily mailbox fixture\r\n\r\nsmall retained body\r\n'
        for _ in range(1000):self.assertEqual(c.append(f,None,None,raw)[0],'OK')
        self.assertEqual(c.select(f)[1],[b'1000']);validity=c.response('UIDVALIDITY')[1]
        self.assertEqual(c.uid('STORE','1:1000','+FLAGS.SILENT',r'(\Seen)')[0],'OK')
        rows=c.uid('FETCH','1:1000','(UID FLAGS RFC822.SIZE)')[1]
        self.assertEqual(sum(isinstance(row,bytes) and b'UID ' in row for row in rows),1000)
        self.assertEqual(c.uid('SEARCH',None,'SEEN')[1][0].split(),[str(i).encode() for i in range(1,1001)])
        attachment=bytes(range(256))*8192
        message=EmailMessage(policy=SMTP);message['From']='scale@example.test';message['Subject']='Large attachment';message.set_content('Large daily-use attachment fixture');message.add_attachment(attachment,maintype='application',subtype='octet-stream',filename='two-megabytes.bin');large=message.as_bytes()
        c.append(f,None,None,large)
        fetched=c.uid('FETCH','1001','(BODY.PEEK[])')[1]
        self.assertEqual(next(x[1] for x in fetched if isinstance(x,tuple)),large)
        part=c.uid('FETCH','1001','(BODY.PEEK[2])')[1]
        import base64
        self.assertEqual(base64.b64decode(next(x[1] for x in part if isinstance(x,tuple))),attachment)
        c.logout();c=self.connection();c.select(f)
        self.assertEqual(c.response('UIDVALIDITY')[1],validity)
        self.assertEqual(c.response('UIDNEXT')[1],[b'1002'])
        self.assertEqual(c.uid('SEARCH',None,'UNSEEN')[1],[b'1001'])

    def test_34_uidplus_assignments_and_selective_expunge(self):
        c=self.connection();self.assertIn('UIDPLUS',c.capabilities);src=self.folder(c);dst=self.folder(c)
        assigned=[]
        for _ in range(3):
            self.assertEqual(c.append(src,None,None,self.fixture())[0],'OK')
            assigned.append(c.response('APPENDUID')[1][0].split())
        self.assertEqual([x[1] for x in assigned],[b'1',b'2',b'3'])
        self.assertEqual(len({x[0] for x in assigned}),1)
        c.append(dst,None,None,self.fixture());dest_validity=c.response('APPENDUID')[1][0].split()[0]
        c.select(src);self.assertEqual(c.uid('COPY','1,3,999',dst)[0],'OK')
        self.assertEqual(c.response('COPYUID')[1],[dest_validity+b' 1,3 2,3'])
        c.uid('STORE','1:2','+FLAGS.SILENT',r'(\Deleted)')
        self.assertEqual(c.uid('EXPUNGE','1,3,999')[0],'OK')
        self.assertEqual(c.uid('SEARCH',None,'ALL')[1],[b'2 3'])
        self.assertEqual(c.uid('SEARCH',None,'DELETED')[1],[b'2'])
        self.assertEqual(c.uid('MOVE','3',dst)[0],'OK')
        self.assertEqual(c.response('COPYUID')[1],[dest_validity+b' 3 4'])
        self.assertEqual(c.uid('SEARCH',None,'ALL')[1],[b'2'])
        c.select(src,readonly=True)
        self.assertEqual(c.uid('EXPUNGE','2')[0],'NO')
        c.select(src);self.assertEqual(c.uid('SEARCH',None,'ALL')[1],[b'2'])
        c.uid('EXPUNGE','2');self.assertEqual(c.uid('SEARCH',None,'ALL')[1],[b''])
        c.select(dst);self.assertEqual(c.uid('SEARCH',None,'ALL')[1],[b'1 2 3 4'])

    def test_35_single_attached_message_and_eight_bit_literal(self):
        c=self.connection();f=self.folder(c)
        inner=b'From: nested@example.test\r\nSubject: Standalone attachment\r\nContent-Type: text/plain\r\n\r\nattached single body\r\n'
        raw=b'From: wrapper@example.test\r\nContent-Type: message/rfc822\r\n\r\n'+inner
        c.append(f,None,None,raw);c.select(f)
        for section,expected in [('1',inner),('1.HEADER',inner.split(b'\r\n\r\n')[0]+b'\r\n\r\n'),('1.1',b'attached single body\r\n')]:
            rows=c.uid('FETCH','1','(BODY.PEEK['+section+'])')[1]
            self.assertEqual(next(x[1] for x in rows if isinstance(x,tuple)),expected)
        binary=b'From: binary@example.test\r\nContent-Type: application/octet-stream\r\nContent-Transfer-Encoding: 8bit\r\n\r\n'+bytes(range(128,256))
        c.append(f,None,None,binary)
        self.assertEqual(next(x[1] for x in c.uid('FETCH','2','(BODY.PEEK[])')[1] if isinstance(x,tuple)),binary)

    def test_36_concurrent_expunge_preserves_copy_move_sequence_targets(self):
        c=self.connection();src=self.folder(c);dst=self.folder(c)
        originals=[self.fixture() for _ in range(3)]
        for raw in originals:c.append(src,None,None,raw)
        c.select(src)
        other=self.connection();other.select(src);other.uid('STORE','1','+FLAGS',r'(\Deleted)');other.expunge()
        self.assertEqual(c.copy('2',dst)[0],'OK')
        self.assertEqual(c.uid('SEARCH',None,'ALL')[1],[b'2 3'])
        # COPY's completion now reports the expunge; sequence 2 is original UID 3.
        self.assertEqual(c._simple_command('MOVE','2',dst)[0],'OK')
        c.select(dst);rows=c.uid('FETCH','1:2','(BODY.PEEK[])')[1]
        self.assertEqual([x[1] for x in rows if isinstance(x,tuple)],originals[1:])

    def test_37_deleted_recreated_folder_requires_new_selection(self):
        stale=self.connection();f=self.folder(stale);raw=self.fixture()
        stale.append(f,None,None,raw);stale.select(f);old=stale.response('UIDVALIDITY')[1]
        other=self.connection();other.delete(f);other.create(f);other.append(f,None,None,raw)
        self.assertEqual(stale.uid('FETCH','1','(BODY.PEEK[])')[0],'NO')
        self.assertEqual(stale.uid('STORE','1','+FLAGS',r'(\Deleted)')[0],'NO')
        stale.select(f);self.assertNotEqual(stale.response('UIDVALIDITY')[1],old)
        self.assertEqual(stale.uid('SEARCH',None,'DELETED')[1],[b''])
        self.assertEqual(next(x[1] for x in stale.uid('FETCH','1','(BODY.PEEK[])')[1] if isinstance(x,tuple)),raw)

    def test_38_revocation_closes_idle_and_denies_established_submission(self):
        login='revoked-'+uuid.uuid4().hex+'@protocol.test';password=secrets.token_urlsafe(24)
        r=subprocess.run([CONFIG.binary,'create-account',login],input=password,env=self.env,text=True,capture_output=True);self.assertEqual(r.returncode,0)
        idle=imaplib.IMAP4_SSL('localhost',self.imap_port,ssl_context=self.ctx,timeout=4);self.addCleanup(lambda:self.safe_logout(idle));idle.login(login,password);idle.select('INBOX')
        idle.send(idle._new_tag()+b' IDLE\r\n');self.assertTrue(idle.readline().startswith(b'+'))
        c=imaplib.IMAP4_SSL('localhost',self.imap_port,ssl_context=self.ctx,timeout=4);self.addCleanup(lambda:self.safe_logout(c));c.login(login,password)
        smtp=smtplib.SMTP_SSL('localhost',self.smtp_port,context=self.ctx,timeout=4);self.addCleanup(smtp.close);smtp.login(login,password)
        data=smtplib.SMTP_SSL('localhost',self.smtp_port,context=self.ctx,timeout=4);self.addCleanup(data.close);data.login(login,password);data.mail(login);data.rcpt('receiver@protocol.test');self.assertEqual(data.docmd('DATA')[0],354)
        import base64
        dav=http.client.HTTPSConnection('localhost',self.dav_port,context=self.ctx,timeout=4);self.addCleanup(dav.close)
        headers={'Authorization':'Basic '+base64.b64encode((login+':'+password).encode()).decode(),'Depth':'0'}
        dav.request('PROPFIND','/dav/',headers=headers);reply=dav.getresponse();reply.read();self.assertEqual(reply.status,207)
        with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:before=db.execute('SELECT count(*) FROM submissions').fetchone()[0]
        r=subprocess.run([CONFIG.binary,'disable-account',login],env=self.env,capture_output=True);self.assertEqual(r.returncode,0)
        dav.request('PROPFIND','/dav/',headers=headers);reply=dav.getresponse();reply.read();self.assertEqual(reply.status,401)
        self.assertIn(b'BYE',idle.readline())
        with self.assertRaises(imaplib.IMAP4.abort):c.noop()
        self.assertEqual(smtp.noop()[0],421)
        data.send(b'From: revoked@protocol.test\r\n\r\nSynthetic revoked submission\r\n.\r\n');self.assertEqual(data.getreply()[0],451)
        with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:self.assertEqual(db.execute('SELECT count(*) FROM submissions').fetchone()[0],before)
        self.assertEqual(self.connection().noop()[0],'OK')

    def test_39_three_client_competing_moves_and_recoverable_restore(self):
        import concurrent.futures
        for _ in range(4):
            clients=[self.connection() for _ in range(3)]
            source=self.folder(clients[0]);destinations=[self.folder(clients[0]) for _ in range(2)]
            originals=[self.fixture(),self.fixture()]
            for raw in originals:self.assertEqual(clients[0].append(source,None,None,raw)[0],'OK')
            for c in clients:self.assertEqual(c.select(source)[0],'OK')
            validity=clients[2].response('UIDVALIDITY')[1]
            barrier=threading.Barrier(3)
            def change(index):
                barrier.wait(timeout=5)
                if index<2:return clients[index].uid('MOVE','1',destinations[index])[0]
                return clients[index].uid('STORE','2','+FLAGS.SILENT',r'(\Flagged)')[0]
            with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:
                self.assertEqual(list(pool.map(change,range(3))),['OK']*3)
            observer=clients[2];self.assertEqual(observer.select(source)[1],[b'1'])
            self.assertEqual(observer.response('UIDVALIDITY')[1],validity)
            self.assertEqual(observer.uid('SEARCH',None,'ALL')[1],[b'2'])
            self.assertEqual(observer.uid('SEARCH',None,'FLAGGED')[1],[b'2'])
            self.assertEqual(observer.uid('STORE','1','+FLAGS.SILENT',r'(\Deleted)')[0],'OK')
            self.assertEqual(observer.uid('SEARCH',None,'DELETED')[1],[b''])
            self.assertEqual(next(x[1] for x in observer.uid('FETCH','2','(BODY.PEEK[])')[1] if isinstance(x,tuple)),originals[1])
            winners=[]
            for destination in destinations:
                count=int(observer.select(destination)[1][0])
                self.assertIn(count,(0,1))
                if count:
                    winners.append(destination)
                    self.assertEqual(next(x[1] for x in observer.uid('FETCH','1','(BODY.PEEK[])')[1] if isinstance(x,tuple)),originals[0])
            self.assertEqual(len(winners),1)
            observer.select(winners[0]);self.assertEqual(observer.uid('MOVE','1',source)[0],'OK')
            self.assertEqual(observer.select(winners[0])[1],[b'0'])
            self.assertEqual(observer.select(source)[1],[b'2'])
            self.assertEqual(observer.response('UIDVALIDITY')[1],validity)
            self.assertEqual(observer.response('UIDNEXT')[1],[b'4'])
            self.assertEqual(observer.uid('SEARCH',None,'ALL')[1],[b'2 3'])
            self.assertEqual([x[1] for x in observer.uid('FETCH','2:3','(BODY.PEEK[])')[1] if isinstance(x,tuple)],[originals[1],originals[0]])

    def test_40_inline_cid_and_continued_international_filename(self):
        import base64
        c=self.connection();f=self.folder(c)
        photo=(Path(__file__).parent/'fixtures/dav/contact-photo.png').read_bytes()
        filename='2026—旅行-café-'+('資料'*20)+'.bin';attachment=bytes(range(256))*16
        msg=EmailMessage(policy=SMTP);msg['From']='mime@protocol.test';msg['Subject']='CID and RFC2231';msg.set_content('Plain fallback café 日本語.');msg.add_alternative('<p>HTML café 日本語.</p><img src="cid:checkerboard@protocol.test">',subtype='html');msg.get_payload()[1].add_related(photo,maintype='image',subtype='png',cid='<checkerboard@protocol.test>',disposition='inline',filename='checkerboard.png');msg.add_attachment(attachment,maintype='application',subtype='octet-stream',filename=filename);raw=msg.as_bytes();self.assertIn(b'filename*0*=',raw)
        self.assertEqual(c.append(f,None,None,raw)[0],'OK');c.select(f)
        def fetch(section):
            status,rows=c.uid('FETCH','1','(BODY.PEEK['+section+'])');self.assertEqual(status,'OK');return next(x[1] for x in rows if isinstance(x,tuple))
        self.assertEqual(fetch(''),raw)
        self.assertEqual(base64.b64decode(fetch('1.2.2')),photo)
        self.assertIn(b'Content-ID: <checkerboard@protocol.test>',fetch('1.2.2.MIME'))
        self.assertEqual(base64.b64decode(fetch('2')),attachment)
        parsed=email.message_from_bytes(fetch('2.MIME'),policy=SMTP)
        self.assertEqual(parsed.get_filename(),filename)
        status,rows=c.uid('FETCH','1','(BODYSTRUCTURE)');self.assertEqual(status,'OK')
        wire=b''.join(x[0]+x[1] if isinstance(x,tuple) else x for x in rows if isinstance(x,(bytes,tuple)))
        self.assertIn(b'<checkerboard@protocol.test>',wire);self.assertIn(filename.encode(),wire)
        self.assertEqual(c.uid('SEARCH',None,'UNSEEN')[1],[b'1'])

    def test_41_message_global_is_opaque_in_imap4rev1(self):
        c=self.connection();f=self.folder(c);self.assertNotIn(b'IMAP4REV2',c.capability()[1][0].upper())
        inner='From: 旅行 <inner@protocol.test>\r\nSubject: Global café 日本語\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nOpaque global content café 日本語.\r\n'.encode()
        wrapper=b'Content-Type: message/global\r\nContent-Disposition: attachment; filename=global.eml\r\nContent-Transfer-Encoding: 8bit\r\n\r\n'
        raw=b'From: outer@protocol.test\r\nSubject: Global wrapper\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n--g\r\nContent-Type: text/plain\r\n\r\nouter\r\n--g\r\n'+wrapper+inner+b'\r\n--g--\r\n'
        self.assertEqual(c.append(f,None,None,raw)[0],'OK');c.select(f)
        for section,expected in [('',raw),('2',inner),('2.MIME',wrapper)]:
            rows=c.uid('FETCH','1','(BODY.PEEK['+section+'])')[1];self.assertEqual(next(x[1] for x in rows if isinstance(x,tuple)),expected)
        status,rows=c.uid('FETCH','1','(BODYSTRUCTURE)');self.assertEqual(status,'OK');wire=b''.join(x for x in rows if isinstance(x,bytes));self.assertIn(b'"MESSAGE" "GLOBAL"',wire);self.assertNotIn(b'Global caf',wire)
        self.assertFalse(any(isinstance(x,tuple) for x in c.uid('FETCH','1','(BODY.PEEK[2.HEADER])')[1]))

    def recovery_attempts(self, raw):
        digest=hashlib.sha256(raw).hexdigest()
        with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:
            rows=db.execute('SELECT s.id,s.blob_hash,r.session,r.reply_state FROM submissions s LEFT JOIN submission_replies r ON r.submission=s.id WHERE s.blob_hash=? ORDER BY s.rowid',(digest,)).fetchall()
        for row in rows:
            self.assertIsNotNone(row[2]);self.assertIn(row[3],('pending','written','uncertain'));self.assertEqual(self.blob_bytes(row[1]),raw)
        return rows

    def assert_recovery_mailbox(self, client, folder, expected):
        self.assertEqual(client.select(folder)[0],'OK')
        self.assertEqual(client.uid('SEARCH',None,'ALL')[1],[b' '.join(str(uid).encode() for uid in sorted(expected))])
        for uid,raw in expected.items():
            status,rows=client.uid('FETCH',str(uid),'(BODY.PEEK[])')
            self.assertEqual(status,'OK')
            self.assertEqual(next(row[1] for row in rows if isinstance(row,tuple)),raw)

    def recovery_send(self, raw):
        with smtplib.SMTP_SSL('localhost',self.smtp_port,context=self.ctx,timeout=10) as smtp:
            smtp.login(*self.accounts[0]);smtp.mail(self.accounts[0][0]);smtp.rcpt(self.accounts[1][0])
            code,answer=smtp.data(raw)
            self.assertEqual(code,250);self.assertIn(b'Captured as ',answer)
        return answer

    def test_42_offline_submission_partial_data_and_draft_handoff(self):
        client=self.connection();drafts=self.folder(client);sent=self.folder(client);raw=self.fixture()
        self.assertEqual(client.append(drafts,r'(\Draft)',None,raw)[0],'OK')
        self.stop(kill=True)
        try:
            with self.assertRaises(OSError):socket.create_connection(('127.0.0.1',self.smtp_port),timeout=1)
        finally:self.start()
        client=self.connection();self.assert_recovery_mailbox(client,drafts,{1:raw})
        # The client has not completed DATA, so losing the connection must not accept it.
        smtp=smtplib.SMTP_SSL('localhost',self.smtp_port,context=self.ctx,timeout=5)
        smtp.login(*self.accounts[0]);smtp.mail(self.accounts[0][0]);smtp.rcpt(self.accounts[1][0])
        self.assertEqual(smtp.docmd('DATA')[0],354);smtp.send(raw[:len(raw)//2]);smtp.close()
        self.stop(kill=True)
        try:self.assertEqual(self.recovery_attempts(raw),[])
        finally:self.start()
        client=self.connection();self.assert_recovery_mailbox(client,drafts,{1:raw});self.assert_recovery_mailbox(client,sent,{})
        self.recovery_send(raw)
        self.assertEqual(client.append(sent,r'(\Seen)',None,raw)[0],'OK')
        self.assert_recovery_mailbox(client,sent,{1:raw})
        client.select(drafts);client.uid('STORE','1','+FLAGS.SILENT',r'(\Deleted)');self.assertEqual(client.uid('EXPUNGE','1')[0],'OK')
        self.stop(kill=True);self.start()
        client=self.connection();self.assert_recovery_mailbox(client,drafts,{});self.assert_recovery_mailbox(client,sent,{1:raw})
        attempts=self.recovery_attempts(raw);self.assertEqual(len(attempts),1);self.assertEqual(self.blob_bytes(attempts[0][1]),raw)

    def test_43_capture_rejection_and_sent_append_failure_keep_draft(self):
        client=self.connection();drafts=self.folder(client);sent=self.folder(client);raw=self.fixture()
        self.assertEqual(client.append(drafts,r'(\Draft)',None,raw)[0],'OK')
        # Faults apply only to this suite's disposable metadata database.
        with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:
            db.execute("CREATE TRIGGER recovery_capture_failure BEFORE INSERT ON submissions BEGIN SELECT RAISE(ABORT,'synthetic capture fault'); END");db.commit()
        try:
            with smtplib.SMTP_SSL('localhost',self.smtp_port,context=self.ctx,timeout=10) as smtp:
                smtp.login(*self.accounts[0]);smtp.mail(self.accounts[0][0]);smtp.rcpt(self.accounts[1][0])
                self.assertEqual(smtp.data(raw)[0],451);self.assertEqual(smtp.noop()[0],250)
                self.assertEqual(smtp.docmd('DATA')[0],503)
            self.assertEqual(self.recovery_attempts(raw),[])
            self.assert_recovery_mailbox(client,drafts,{1:raw});self.assert_recovery_mailbox(client,sent,{})
        finally:
            with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:db.execute('DROP TRIGGER recovery_capture_failure');db.commit()
        self.recovery_send(raw)
        with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:
            db.execute("CREATE TRIGGER recovery_sent_failure BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT,'synthetic sent fault'); END");db.commit()
        try:
            self.assertEqual(client.append(sent,r'(\Seen)',None,raw)[0],'NO')
            self.assert_recovery_mailbox(client,drafts,{1:raw});self.assert_recovery_mailbox(client,sent,{})
            self.assertEqual(len(self.recovery_attempts(raw)),1)
        finally:
            with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:db.execute('DROP TRIGGER recovery_sent_failure');db.commit()
        # SMTP is already accepted: retry only the Sent APPEND, never resubmit DATA.
        self.assertEqual(client.append(sent,r'(\Seen)',None,raw)[0],'OK')
        self.assert_recovery_mailbox(client,sent,{1:raw});self.assertEqual(len(self.recovery_attempts(raw)),1)
        client.select(drafts);client.uid('STORE','1','+FLAGS.SILENT',r'(\Deleted)');client.uid('EXPUNGE','1')
        self.stop(kill=True);self.start()
        client=self.connection();self.assert_recovery_mailbox(client,drafts,{});self.assert_recovery_mailbox(client,sent,{1:raw})
        self.assertEqual(len(self.recovery_attempts(raw)),1)

    def test_44_accepted_send_and_unobserved_sent_append_survive_crashes(self):
        client=self.connection();drafts=self.folder(client);sent=self.folder(client);raw=self.fixture()
        self.assertEqual(client.append(drafts,r'(\Draft)',None,raw)[0],'OK');self.recovery_send(raw)
        self.stop(kill=True);self.start()
        client=self.connection();self.assert_recovery_mailbox(client,drafts,{1:raw});self.assert_recovery_mailbox(client,sent,{})
        self.assertEqual(len(self.recovery_attempts(raw)),1)
        # Simulate a client crash before consuming its tagged APPEND completion.
        uncertain=self.connection()
        uncertain.send(('unobserved APPEND "'+sent+'" (\\Seen) {'+str(len(raw))+'+}\r\n').encode()+raw+b'\r\n')
        deadline=time.monotonic()+5
        while True:
            with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:
                present=db.execute('SELECT count(*) FROM messages m JOIN folders f ON f.id=m.folder WHERE f.name=? AND m.blob_hash=?',(sent,hashlib.sha256(raw).hexdigest())).fetchone()[0]
            if present:break
            self.assertLess(time.monotonic(),deadline,'Sent APPEND did not commit');time.sleep(.01)
        self.stop(kill=True);self.start()
        client=self.connection();self.assert_recovery_mailbox(client,sent,{1:raw});self.assert_recovery_mailbox(client,drafts,{1:raw})
        message_id=email.message_from_bytes(raw)['Message-ID']
        self.assertEqual(client.select(sent)[0],'OK')
        self.assertEqual(client.uid('SEARCH',None,'HEADER','Message-ID','"'+message_id+'"')[1],[b'1'])
        # The exact Sent copy was reconciled after reconnect; only then remove this draft.
        client.select(drafts);client.uid('STORE','1','+FLAGS.SILENT',r'(\Deleted)');client.uid('EXPUNGE','1')
        self.assert_recovery_mailbox(client,drafts,{});self.assert_recovery_mailbox(client,sent,{1:raw})
        self.assertEqual(len(self.recovery_attempts(raw)),1)

    def test_45_interrupted_draft_replacement_preserves_peer_version(self):
        client=self.connection();drafts=self.folder(client);old=self.fixture()
        parsed=email.message_from_bytes(old,policy=SMTP);parsed.get_payload(0).set_content('Peer draft edit, café 日本語.');peer=parsed.as_bytes()
        parsed.get_payload(0).set_content('Local offline draft edit, café 日本語.');latest=parsed.as_bytes()
        self.assertEqual(email.message_from_bytes(peer)['Message-ID'],email.message_from_bytes(latest)['Message-ID'])
        for raw in [old,peer,latest]:self.assertEqual(client.append(drafts,r'(\Draft)',None,raw)[0],'OK')
        self.stop(kill=True);self.start()
        client=self.connection();self.assert_recovery_mailbox(client,drafts,{1:old,2:peer,3:latest})
        # A Message-ID match does not authorize deleting a peer's distinct draft version.
        client.uid('STORE','1','+FLAGS.SILENT',r'(\Deleted)');self.assertEqual(client.uid('EXPUNGE','1')[0],'OK')
        self.assert_recovery_mailbox(client,drafts,{2:peer,3:latest})
        message_id=email.message_from_bytes(old)['Message-ID']
        self.assertEqual(client.uid('SEARCH',None,'HEADER','Message-ID','"'+message_id+'"')[1],[b'2 3'])
        self.assertEqual(client.uid('SEARCH',None,'DRAFT')[1],[b'2 3'])
        for raw in [old,peer,latest]:self.assertEqual(self.recovery_attempts(raw),[])

    def test_46_three_session_draft_append_expunge_and_flags_race(self):
        from concurrent.futures import ThreadPoolExecutor
        for _ in range(4):
            clients=[self.connection() for _ in range(3)];drafts=self.folder(clients[0]);raw=[self.fixture() for _ in range(4)]
            for value in raw[:3]:self.assertEqual(clients[0].append(drafts,r'(\Draft)',None,value)[0],'OK')
            for c in clients:c.select(drafts)
            validity=clients[0].response('UIDVALIDITY')[1]
            clients[0].uid('STORE','1,3','+FLAGS.SILENT',r'(\Deleted)');barrier=threading.Barrier(3)
            def change(index):
                barrier.wait(timeout=5)
                if index==0:return clients[index].append(drafts,r'(\Draft)',None,raw[3])[0]
                if index==1:return clients[index].uid('EXPUNGE','1')[0]
                return clients[index].uid('STORE','2','+FLAGS.SILENT',r'(\Flagged)')[0]
            with ThreadPoolExecutor(max_workers=3) as pool:self.assertEqual(list(pool.map(change,range(3))),['OK']*3)
            self.assert_recovery_mailbox(clients[0],drafts,{2:raw[1],3:raw[2],4:raw[3]})
            self.assertEqual(clients[0].response('UIDVALIDITY')[1],validity)
            self.assertEqual(clients[0].response('UIDNEXT')[1],[b'5'])
            self.assertEqual(clients[0].uid('SEARCH',None,'DELETED')[1],[b'3'])
            self.assertEqual(clients[0].uid('SEARCH',None,'FLAGGED')[1],[b'2'])
            self.stop(kill=True);self.start()
            observer=self.connection();self.assert_recovery_mailbox(observer,drafts,{2:raw[1],3:raw[2],4:raw[3]})
            self.assertEqual(observer.response('UIDVALIDITY')[1],validity)
            self.assertEqual(observer.uid('SEARCH',None,'DELETED')[1],[b'3'])
            self.assertEqual(observer.uid('SEARCH',None,'FLAGGED')[1],[b'2'])

    def test_47_stalled_sent_append_cannot_target_recreated_folder(self):
        if not self.s3:self.skipTest('S3-compatible fixture not selected')
        from concurrent.futures import ThreadPoolExecutor
        client=self.connection();drafts=self.folder(client);sent=self.folder(client);raw=self.fixture()
        self.assertEqual(client.append(drafts,r'(\Draft)',None,raw)[0],'OK');self.recovery_send(raw)
        client.select(sent);validity=client.response('UIDVALIDITY')[1];peer=self.connection()
        self.proxy.release_gets.clear();self.proxy.stall_gets=True
        with ThreadPoolExecutor(max_workers=1) as pool:
            future=pool.submit(client.append,sent,r'(\Seen)',None,raw)
            try:
                with self.proxy.stall_condition:self.assertTrue(self.proxy.stall_condition.wait_for(lambda:self.proxy.active_stalled_gets>0,timeout=3))
                self.assertEqual(peer.delete(sent)[0],'OK');self.assertEqual(peer.create(sent)[0],'OK')
            finally:self.proxy.stall_gets=False;self.proxy.release_gets.set()
            self.assertEqual(future.result(timeout=10)[0],'NO')
        self.assert_recovery_mailbox(peer,sent,{})
        self.assertNotEqual(peer.response('UIDVALIDITY')[1],validity);self.assertEqual(peer.response('UIDNEXT')[1],[b'1'])
        self.assert_recovery_mailbox(peer,drafts,{1:raw});self.assertEqual(len(self.recovery_attempts(raw)),1)
        self.assertEqual(peer.append(sent,r'(\Seen)',None,raw)[0],'OK');self.assert_recovery_mailbox(peer,sent,{1:raw})
        self.assertEqual(len(self.recovery_attempts(raw)),1)

    def test_48_move_versus_selective_delete_preserves_neighbor_and_identity(self):
        from concurrent.futures import ThreadPoolExecutor
        for _ in range(6):
            clients=[self.connection() for _ in range(3)];source=self.folder(clients[0]);destination=self.folder(clients[0]);raw=[self.fixture() for _ in range(3)]
            for value in raw:self.assertEqual(clients[0].append(source,r'(\Seen)',None,value)[0],'OK')
            for c in clients:c.select(source)
            validity=clients[0].response('UIDVALIDITY')[1]
            clients[0].uid('STORE','1,3','+FLAGS.SILENT',r'(\Deleted)');barrier=threading.Barrier(3)
            def change(index):
                barrier.wait(timeout=5)
                if index==0:return clients[index].uid('MOVE','1',destination)[0]
                if index==1:return clients[index].uid('EXPUNGE','1')[0]
                return clients[index].uid('STORE','2','+FLAGS.SILENT',r'(\Flagged)')[0]
            with ThreadPoolExecutor(max_workers=3) as pool:self.assertEqual(list(pool.map(change,range(3))),['OK']*3)
            observer=clients[2];self.assert_recovery_mailbox(observer,source,{2:raw[1],3:raw[2]})
            self.assertEqual(observer.response('UIDVALIDITY')[1],validity);self.assertEqual(observer.response('UIDNEXT')[1],[b'4'])
            self.assertEqual(observer.uid('SEARCH',None,'DELETED')[1],[b'3'])
            self.assertEqual(observer.uid('SEARCH',None,'FLAGGED')[1],[b'2'])
            # Replaying a stale deletion must not hit the shifted neighbor or moved copy.
            self.assertEqual(observer.uid('STORE','1','+FLAGS.SILENT',r'(\Deleted)')[0],'OK')
            self.assertEqual(observer.uid('EXPUNGE','1')[0],'OK')
            self.assert_recovery_mailbox(observer,source,{2:raw[1],3:raw[2]})
            self.assertEqual(observer.select(destination)[0],'OK');uids=observer.uid('SEARCH',None,'ALL')[1][0]
            self.assertIn(uids,(b'',b'1'))
            expected={} if not uids else {1:raw[0]}
            self.assert_recovery_mailbox(observer,destination,expected)
            self.assertEqual(observer.response('UIDNEXT')[1],[b'1' if not uids else b'2'])
            self.stop(kill=True);self.start()
            observer=self.connection();self.assert_recovery_mailbox(observer,source,{2:raw[1],3:raw[2]})
            self.assertEqual(observer.response('UIDVALIDITY')[1],validity)
            self.assertEqual(observer.uid('SEARCH',None,'DELETED')[1],[b'3'])
            self.assertEqual(observer.uid('SEARCH',None,'FLAGGED')[1],[b'2'])
            self.assert_recovery_mailbox(observer,destination,expected)

    def test_49_lost_submission_reply_keeps_draft_and_preserves_retry_attempt(self):
        from smtp_proxy import TLSProxy
        client=self.connection();drafts=self.folder(client);sent=self.folder(client);raw=self.fixture()
        self.assertEqual(client.append(drafts,r'(\Draft)',None,raw)[0],'OK')
        with TLSProxy(0,self.smtp_port,CONFIG.cert,CONFIG.key,CONFIG.ca) as proxy:
            proxy.drop_next_success=True
            with self.assertRaises(smtplib.SMTPServerDisconnected):
                with smtplib.SMTP_SSL('localhost',proxy.server_address[1],context=self.ctx,timeout=5) as smtp:
                    smtp.login(*self.accounts[0]);smtp.sendmail(self.accounts[0][0],[self.accounts[1][0]],raw)
            records=[row for row in proxy.records if row['command']=='DATA']
            self.assertEqual(len(records),1);self.assertFalse(records[0]['relayed'])
        self.assertEqual(len(self.recovery_attempts(raw)),1)
        self.assert_recovery_mailbox(client,drafts,{1:raw});self.assert_recovery_mailbox(client,sent,{})
        self.stop(kill=True);self.start()
        client=self.connection();self.assert_recovery_mailbox(client,drafts,{1:raw});self.assert_recovery_mailbox(client,sent,{})
        # A generic SMTP retry is a new accepted transaction, not an idempotent key.
        self.recovery_send(raw)
        attempts=self.recovery_attempts(raw);self.assertEqual(len(attempts),2)
        self.assertEqual(len({row[0] for row in attempts}),2);self.assertEqual(len({row[2] for row in attempts}),2)
        self.assertEqual(client.append(sent,r'(\Seen)',None,raw)[0],'OK')
        client.select(drafts);client.uid('STORE','1','+FLAGS.SILENT',r'(\Deleted)');client.uid('EXPUNGE','1')
        self.assert_recovery_mailbox(client,drafts,{});self.assert_recovery_mailbox(client,sent,{1:raw})
        self.assertEqual(len(self.recovery_attempts(raw)),2)

    def test_50_operator_receipt_recovery_is_guarded_atomic_and_repeatable(self):
        client=self.connection();drafts=self.folder(client);sent=self.folder(client)
        raw=self.fixture();draft=b'Subject: explicitly selected older draft\r\nMessage-ID: <other-draft@protocol.test>\r\n\r\nOlder saved edit.\r\n';neighbor=self.fixture()
        self.assertEqual(client.append(drafts,r'(\Draft)',None,draft)[0],'OK')
        self.assertEqual(client.append(drafts,r'(\Draft \Deleted)',None,neighbor)[0],'OK')
        client.select(drafts);validity=client.response('UIDVALIDITY')[1][0].decode()
        self.recovery_send(raw);receipt=self.recovery_attempts(raw)[0][0]
        args=[CONFIG.binary,'recover-submission',self.accounts[0][0],receipt,'--sent-folder',sent,'--retire-draft',drafts,validity,'1',hashlib.sha256(draft).hexdigest()]
        def run(extra=(),account=0):
            command=list(args);command[2]=self.accounts[account][0]
            return subprocess.run(command+list(extra),input=self.accounts[account][1]+'\n',env=self.env,capture_output=True,text=True,timeout=15)
        preview=run();self.assertEqual(preview.returncode,0,preview.stderr);plan=json.loads(preview.stdout);self.assertEqual(plan['status'],'preview');self.assertFalse(plan['sent_reused'])
        self.assert_recovery_mailbox(client,drafts,{1:draft,2:neighbor});self.assert_recovery_mailbox(client,sent,{})
        self.assertNotEqual(run(('--apply',),account=1).returncode,0)
        with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:
            db.execute("CREATE TRIGGER operator_recovery_fault BEFORE INSERT ON submission_recoveries BEGIN SELECT RAISE(ABORT,'synthetic recovery journal fault'); END");db.commit()
        try:
            self.assertNotEqual(run(('--apply',)).returncode,0)
            self.assert_recovery_mailbox(client,drafts,{1:draft,2:neighbor});self.assert_recovery_mailbox(client,sent,{})
        finally:
            with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:db.execute('DROP TRIGGER operator_recovery_fault');db.commit()
        applied=run(('--apply',));self.assertEqual(applied.returncode,0,applied.stderr);report=json.loads(applied.stdout);self.assertEqual(report['status'],'applied')
        self.assert_recovery_mailbox(client,drafts,{2:neighbor});self.assert_recovery_mailbox(client,sent,{1:raw})
        client.select('Trash');uid=report['retired_draft']['trash']['uid'];rows=client.uid('FETCH',str(uid),'(BODY.PEEK[])')[1];self.assertEqual(next(x[1] for x in rows if isinstance(x,tuple)),draft)
        self.assertEqual(len(self.recovery_attempts(raw)),1)
        self.stop(kill=True);self.start();client=self.connection()
        again=run(('--apply',));self.assertEqual(again.returncode,0,again.stderr);self.assertEqual(json.loads(again.stdout)['status'],'already_recovered')
        self.assert_recovery_mailbox(client,drafts,{2:neighbor});self.assert_recovery_mailbox(client,sent,{1:raw});self.assertEqual(len(self.recovery_attempts(raw)),1)
        client.select(drafts);self.assertEqual(client.uid('SEARCH',None,'DELETED')[1],[b'2'])

    def recovery_cli(self, receipt, sent, drafts, validity, uid, digest, apply=False):
        command=[CONFIG.binary,'recover-submission',self.accounts[0][0],receipt,'--sent-folder',sent,'--retire-draft',drafts,str(validity),str(uid),digest]
        if apply:command.append('--apply')
        result=subprocess.run(command,input=self.accounts[0][1]+'\n',env=self.env,capture_output=True,text=True,timeout=20)
        self.assertEqual(result.returncode,0,result.stderr)
        return json.loads(result.stdout)

    def test_51_lost_reply_reconciles_receipt_without_another_submission(self):
        from smtp_proxy import TLSProxy
        c=self.connection();drafts=self.folder(c);sent=self.folder(c);raw=self.fixture()
        self.assertEqual(c.append(drafts,r'(\Draft)',None,raw)[0],'OK');c.select(drafts);validity=int(c.response('UIDVALIDITY')[1][0])
        with TLSProxy(0,self.smtp_port,CONFIG.cert,CONFIG.key,CONFIG.ca) as proxy:
            proxy.drop_next_success=True
            with self.assertRaises(smtplib.SMTPServerDisconnected):
                with smtplib.SMTP_SSL('localhost',proxy.server_address[1],context=self.ctx,timeout=5) as smtp:
                    smtp.login(*self.accounts[0]);smtp.sendmail(self.accounts[0][0],[self.accounts[1][0]],raw)
            lost=[x for x in proxy.records if x['command']=='DATA'];self.assertEqual(len(lost),1);self.assertFalse(lost[0]['relayed']);receipt=lost[0]['receipt']
        attempts=self.recovery_attempts(raw);self.assertEqual(len(attempts),1);self.assertEqual(attempts[0][0],receipt)
        self.assert_recovery_mailbox(c,drafts,{1:raw});self.assert_recovery_mailbox(c,sent,{})
        self.stop(kill=True);self.start();c=self.connection()
        preview=self.recovery_cli(receipt,sent,drafts,validity,1,hashlib.sha256(raw).hexdigest());self.assertEqual(preview['status'],'preview')
        # Server-side written does not negate the observed downstream reply loss.
        self.assertEqual(preview['reply_state'],'written')
        report=self.recovery_cli(receipt,sent,drafts,validity,1,hashlib.sha256(raw).hexdigest(),True)
        self.assertEqual(report['status'],'applied');self.assert_recovery_mailbox(c,sent,{1:raw});self.assert_recovery_mailbox(c,drafts,{})
        self.assertEqual(self.recovery_cli(receipt,sent,drafts,validity,1,hashlib.sha256(raw).hexdigest(),True)['status'],'already_recovered')
        self.assertEqual(self.recovery_attempts(raw),attempts)

    def test_52_failed_reply_journal_update_preserves_pending_capture(self):
        c=self.connection();drafts=self.folder(c);sent=self.folder(c);raw=self.fixture();c.append(drafts,r'(\Draft)',None,raw);c.select(drafts);validity=int(c.response('UIDVALIDITY')[1][0])
        with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:
            db.execute("CREATE TRIGGER reply_journal_fault BEFORE UPDATE ON submission_replies BEGIN SELECT RAISE(ABORT,'synthetic reply journal update failure'); END");db.commit()
        try:
            with smtplib.SMTP_SSL('localhost',self.smtp_port,context=self.ctx,timeout=5) as smtp:
                smtp.login(*self.accounts[0]);smtp.mail(self.accounts[0][0]);smtp.rcpt(self.accounts[1][0]);code,reply=smtp.data(raw);self.assertEqual(code,250);self.assertEqual(smtp.noop()[0],250)
            attempts=self.recovery_attempts(raw);self.assertEqual(len(attempts),1);self.assertEqual(attempts[0][3],'pending')
        finally:
            with closing(sqlite3.connect(self.data/'metadata.sqlite')) as db:db.execute('DROP TRIGGER reply_journal_fault');db.commit()
        self.stop(kill=True);self.start();c=self.connection()
        report=self.recovery_cli(attempts[0][0],sent,drafts,validity,1,hashlib.sha256(raw).hexdigest(),True)
        self.assertEqual(report['reply_state'],'pending');self.assert_recovery_mailbox(c,sent,{1:raw});self.assert_recovery_mailbox(c,drafts,{})
        self.assertEqual(self.recovery_attempts(raw),attempts)

    def test_53_transport_failure_after_commit_is_recoverable_without_resend(self):
        if not self.proxy:self.skipTest('requires controlled S3 object-read gate')
        import struct
        c=self.connection();drafts=self.folder(c);sent=self.folder(c);raw=self.fixture();c.append(drafts,r'(\Draft)',None,raw);c.select(drafts);validity=int(c.response('UIDVALIDITY')[1][0])
        smtp=smtplib.SMTP_SSL('localhost',self.smtp_port,context=self.ctx,timeout=5)
        smtp.login(*self.accounts[0]);smtp.mail(self.accounts[0][0]);smtp.rcpt(self.accounts[1][0]);self.assertEqual(smtp.docmd('DATA')[0],354)
        with self.proxy.stall_condition:self.proxy.stall_gets=True;self.proxy.release_gets.clear()
        try:
            smtp.send(raw.replace(b'\r\n.',b'\r\n..')+b'.\r\n')
            with self.proxy.stall_condition:
                self.assertTrue(self.proxy.stall_condition.wait_for(lambda:self.proxy.active_stalled_gets>0,timeout=3))
            smtp.sock.setsockopt(socket.SOL_SOCKET,socket.SO_LINGER,struct.pack('ii',1,0));smtp.close()
            # The loopback TCP reset precedes the gated metadata commit/reply write.
            time.sleep(.1)
        finally:
            smtp.close()
            with self.proxy.stall_condition:self.proxy.stall_gets=False;self.proxy.release_gets.set()
        deadline=time.monotonic()+5
        while True:
            attempts=self.recovery_attempts(raw)
            if attempts and attempts[0][3]!='pending':break
            self.assertLess(time.monotonic(),deadline);time.sleep(.02)
        self.assertEqual(len(attempts),1);self.assertEqual(attempts[0][3],'uncertain')
        self.stop(kill=True);self.start();c=self.connection()
        report=self.recovery_cli(attempts[0][0],sent,drafts,validity,1,hashlib.sha256(raw).hexdigest(),True)
        self.assertEqual(report['reply_state'],'uncertain');self.assert_recovery_mailbox(c,sent,{1:raw});self.assert_recovery_mailbox(c,drafts,{})
        self.assertEqual(self.recovery_attempts(raw),attempts)

    def test_99_kill_restart_retains_acknowledged_bytes_uid(self):
        c=self.connection();f=self.folder(c);raw=self.fixture();c.append(f,None,None,raw);c.select(f)
        validity=c.response("UIDVALIDITY")[1][0]
        self.stop(kill=True);self.start()
        c=self.connection();self.assertEqual(c.select(f)[1],[b"1"])
        self.assertEqual(c.response("UIDVALIDITY")[1][0],validity)
        result=c.uid("FETCH","1","(BODY.PEEK[])")
        self.assertEqual(next(v[1] for v in result[1] if isinstance(v,tuple)),raw)
        c.delete(f)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    for flag in ["binary","cert","key","ca"]:parser.add_argument("--"+flag,required=True)
    parser.add_argument("--s3-profile",help="Owner-only synthetic loopback S3 fixture profile; requires optional boto3")
    CONFIG,rest=parser.parse_known_args()
    CONFIG.binary=str(Path(CONFIG.binary).resolve())
    unittest.main(argv=[__file__]+rest,verbosity=2)
