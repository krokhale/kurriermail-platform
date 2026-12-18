"""Bounded synthetic lifecycle soak; no production data or external delivery."""
import argparse
import hashlib
import imaplib
import json
import os
from pathlib import Path
import signal
import smtplib
import sqlite3
import subprocess
import sys
import time
import traceback
from contextlib import closing
import protocol


def sha_file(path):
    h=hashlib.sha256()
    with open(path,"rb") as f:
        for chunk in iter(lambda:f.read(1024*1024),b""):h.update(chunk)
    return h.hexdigest()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("binary","cert","key","ca","report"):parser.add_argument("--"+name,required=True)
    parser.add_argument("--s3-profile")
    parser.add_argument("--seconds",type=float,default=300)
    parser.add_argument("--interval",type=float,default=30)
    parser.add_argument("--idle-renew-seconds",type=float,default=1500)
    args=parser.parse_args()
    if not (0<args.seconds<=10800 and .1<=args.interval<=120 and .1<=args.idle_renew_seconds<=1500):parser.error("bounded duration/interval required")
    report_path=Path(args.report)
    fd=os.open(report_path,os.O_CREAT|os.O_EXCL|os.O_WRONLY,0o600);os.close(fd)
    started=time.monotonic()
    result={"status":"starting","requested_seconds":args.seconds,"interval_seconds":args.interval,"idle_renew_seconds":args.idle_renew_seconds,
            "binary_sha256":sha_file(args.binary),"cycles":0,"restarts":0,"long_idle_renewals":0,
            "storage_outages_recovered":0,"snapshots_verified":0,"captured_transactions":0,
            "exact_message_fetches":0,"independent_protocol_client":True,"native_ui_test":False}
    source_root=Path(__file__).resolve().parent.parent
    result["runtime_source_sha256"]={str(p.relative_to(source_root)):sha_file(p) for p in sorted((source_root/"src").glob("*.rs"))}
    result["source_git_head_at_start"]=subprocess.check_output(["git","rev-parse","HEAD"],cwd=source_root,text=True).strip()
    phase="setup";ready=False;clients=[];case=None;long_idle=None;idle_tag=None
    def save():
        result["elapsed_seconds"]=round(time.monotonic()-started,3)
        report_path.write_text(json.dumps(result,indent=2))
    def connect(account=0):
        c=imaplib.IMAP4_SSL("localhost",protocol.Protocol.imap_port,ssl_context=protocol.Protocol.ctx,timeout=10)
        c.login(*protocol.Protocol.accounts[account]);clients.append(c);return c
    def begin_idle(c):
        tag=c._new_tag();c.send(tag+b" IDLE\r\n")
        if not c.readline().startswith(b"+"):raise AssertionError("IDLE continuation missing")
        return tag
    def end_idle(c,tag):
        c.send(b"DONE\r\n")
        for _ in range(128):
            line=c.readline()
            if line.startswith(tag+b" OK"):
                c.tagged_commands.pop(tag,None);return
        raise AssertionError("IDLE completion missing")
    try:
        protocol.CONFIG=args;protocol.Protocol.setUpClass();ready=True
        case=protocol.Protocol();owner=connect();folder="soak-owned-mailbox"
        assert owner.create(folder)[0]=="OK";owner.select(folder)
        validity=owner.response("UIDVALIDITY")[1][0]
        watcher=connect();watcher.select(folder)
        stranger=connect(1);assert stranger.select(folder)[0]=="NO"
        long_idle=connect(1);long_idle.select("INBOX");idle_tag=begin_idle(long_idle);idle_since=time.monotonic()
        expected={};deadline=started+args.seconds;result["status"]="running";save()
        while time.monotonic()<deadline:
            cycle=result["cycles"]+1;phase="idle_append_fetch"
            tag=begin_idle(watcher)
            time.sleep(min(args.interval,max(0,deadline-time.monotonic())))
            raw=case.fixture();assert owner.append(folder,None,None,raw)[0]=="OK"
            target=f"{cycle} EXISTS".encode()
            for _ in range(128):
                if target in watcher.readline():break
            else:raise AssertionError("append notification missing")
            end_idle(watcher,tag)
            uids=watcher.uid("SEARCH",None,"ALL")[1][0].split()
            assert uids==[str(n).encode() for n in range(1,cycle+1)]
            found=watcher.uid("FETCH",str(cycle),"(BODY.PEEK[])")
            assert next(x[1] for x in found[1] if isinstance(x,tuple))==raw
            expected[cycle]=raw;result["exact_message_fetches"]+=1
            phase="flags_and_isolation"
            assert owner.uid("STORE",str(cycle),"+FLAGS",r"(\Flagged)")[0]=="OK"
            flags=watcher.uid("FETCH",str(cycle),"(FLAGS)")[1]
            assert b"\\Flagged" in b" ".join(x for x in flags if isinstance(x,bytes))
            assert stranger.select(folder)[0]=="NO"
            if cycle%5==0:
                phase="smtp_receipt"
                with smtplib.SMTP_SSL("localhost",protocol.Protocol.smtp_port,context=protocol.Protocol.ctx,timeout=10) as smtp:
                    smtp.login(*protocol.Protocol.accounts[0]);smtp.mail(protocol.Protocol.accounts[0][0]);smtp.rcpt(protocol.Protocol.accounts[1][0]);code,reply=smtp.data(raw)
                    assert code==250 and b"Captured as " in reply
                result["captured_transactions"]+=1
            if protocol.Protocol.proxy and cycle%6==0:
                phase="storage_outage"
                protocol.Protocol.proxy.available=False
                try:assert owner.append(folder,None,None,case.fixture())[0]=="NO"
                finally:protocol.Protocol.proxy.available=True
                assert owner.uid("SEARCH",None,"ALL")[1][0].split()==uids
                result["storage_outages_recovered"]+=1
            if time.monotonic()-idle_since>=args.idle_renew_seconds:
                phase="long_idle_renewal"
                end_idle(long_idle,idle_tag);idle_tag=begin_idle(long_idle);idle_since=time.monotonic();result["long_idle_renewals"]+=1
            if cycle%20==0:
                phase="snapshot"
                backup=Path(protocol.Protocol.temp.name)/f"soak-snapshot-{cycle}"
                r=subprocess.run([args.binary,"backup",str(backup)],env=protocol.Protocol.env,capture_output=True,timeout=30)
                assert r.returncode==0
                r=subprocess.run([args.binary,"verify-backup",str(backup)],capture_output=True,timeout=20)
                assert r.returncode==0;result["snapshots_verified"]+=1
            if cycle%60==0:
                phase="restart"
                end_idle(long_idle,idle_tag);idle_tag=None
                for c in clients:protocol.Protocol.safe_logout(c)
                clients.clear();protocol.Protocol.stop(kill=True);protocol.Protocol.start()
                owner=connect();owner.select(folder);assert owner.response("UIDVALIDITY")[1][0]==validity
                watcher=connect();watcher.select(folder);stranger=connect(1)
                long_idle=connect(1);long_idle.select("INBOX");idle_tag=begin_idle(long_idle);idle_since=time.monotonic()
                for uid,original in expected.items():
                    found=owner.uid("FETCH",str(uid),"(BODY.PEEK[])")
                    assert next(x[1] for x in found[1] if isinstance(x,tuple))==original
                    result["exact_message_fetches"]+=1
                result["restarts"]+=1
            result["cycles"]=cycle;phase="cycle_complete";save()
            print(json.dumps({"cycle":cycle,"elapsed_seconds":result["elapsed_seconds"],"restarts":result["restarts"]}),flush=True)
        phase="final_receipt_integrity"
        with closing(sqlite3.connect(protocol.Protocol.data/"metadata.sqlite")) as db:
            captures=db.execute("SELECT s.blob_hash,r.reply_state FROM submissions s JOIN submission_replies r ON r.submission=s.id").fetchall()
            assert len(captures)==result["captured_transactions"]
            for h,state in captures:assert state=="written" and hashlib.sha256(case.blob_bytes(h)).hexdigest()==h
        result["status"]="passed"
    except (Exception,KeyboardInterrupt) as error:
        result.update(status="failed",failure_phase=phase,error_type=type(error).__name__,locations=[{"file":Path(x.filename).name,"line":x.lineno,"function":x.name} for x in traceback.extract_tb(error.__traceback__)])
    finally:
        if idle_tag and long_idle:
            try:end_idle(long_idle,idle_tag)
            except Exception:pass
        for c in clients:protocol.Protocol.safe_logout(c)
        if ready:
            try:protocol.Protocol.tearDownClass();result["owned_disposable_resources_cleaned"]=True
            except Exception as e:result.update(status="failed",cleanup_error_type=type(e).__name__)
        save();print(json.dumps(result),flush=True)
    return 0 if result["status"]=="passed" else 1


if __name__=="__main__":sys.exit(main())
