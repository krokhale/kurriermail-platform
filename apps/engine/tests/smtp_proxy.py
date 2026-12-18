"""Synthetic-only verified-TLS SMTP observer/fault proxy; never records payloads."""
import argparse
import json
import re
import socket
import socketserver
import ssl
import threading
from pathlib import Path


class TLSProxy(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, port, upstream_port, cert, key, ca):
        self.server_tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.server_tls.load_cert_chain(cert, key)
        self.client_tls = ssl.create_default_context(cafile=ca)
        self.upstream_port = upstream_port
        self.drop_next_success = False
        self.records = []
        self.lock = threading.Lock()
        self.slots = threading.BoundedSemaphore(16)
        self.record_path = None
        super().__init__(("127.0.0.1", port), Handler)
        self.thread = threading.Thread(target=self.serve_forever, daemon=True)

    def get_request(self):
        raw, address = super().get_request()
        raw.settimeout(10)
        try:
            return self.server_tls.wrap_socket(raw, server_side=True), address
        except BaseException:
            raw.close()
            raise

    def process_request(self, request, address):
        if not self.slots.acquire(blocking=False):
            self.shutdown_request(request)
            return
        try:
            super().process_request(request, address)
        except BaseException:
            self.slots.release()
            raise

    def process_request_thread(self, request, address):
        try:
            super().process_request_thread(request, address)
        finally:
            self.slots.release()

    def handle_error(self, request, address):
        # Test clients deliberately break TLS connections. No payloads/headers.
        pass

    def record(self, command, status, reply):
        with self.lock:
            drop = command == "DATA" and status == b"250" and self.drop_next_success
            if drop:
                self.drop_next_success = False
            receipt = re.search(rb"Captured as ([0-9a-f-]{36})", reply)
            record = {"command": command, "status": status.decode("ascii", "replace"),
                      "relayed": not drop}
            if receipt:
                record["receipt"] = receipt.group(1).decode("ascii")
            self.records.append(record)
            if self.record_path:
                self.record_path.write_text(json.dumps(self.records, indent=2))
            return drop

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *args):
        self.shutdown()
        self.server_close()
        self.thread.join(timeout=5)


def reply(stream):
    result = bytearray()
    for _ in range(64):
        line = stream.readline(65537)
        if not line or len(line) > 65536 or not line.endswith(b"\r\n"):
            raise ConnectionError("incomplete synthetic proxy response")
        result.extend(line)
        if len(line) < 4 or line[3:4] != b"-":
            return bytes(result), line[:3]
    raise ConnectionError("synthetic proxy response limit")


class Handler(socketserver.StreamRequestHandler):
    def handle(self):
        with socket.create_connection(("127.0.0.1", self.server.upstream_port), timeout=10) as raw:
            with self.server.client_tls.wrap_socket(raw, server_hostname="localhost") as upstream:
                with upstream.makefile("rb") as source:
                    data, status = reply(source)
                    self.wfile.write(data)
                    while True:
                        line = self.rfile.readline(65537)
                        if not line:
                            return
                        if len(line) > 65536 or not line.endswith(b"\r\n"):
                            raise ConnectionError("synthetic proxy line limit")
                        name = line.split(b" ", 1)[0].strip().upper()
                        command = name.decode() if name in (b"EHLO", b"HELO", b"AUTH", b"MAIL", b"RCPT", b"DATA", b"NOOP", b"RSET", b"QUIT") else "unknown"
                        upstream.sendall(line)
                        data, status = reply(source)
                        if command == "AUTH":
                            while status == b"334":
                                self.wfile.write(data)
                                secret = self.rfile.readline(4097)
                                if not secret or len(secret) > 4096:
                                    raise ConnectionError("synthetic proxy authentication limit")
                                upstream.sendall(secret)
                                data, status = reply(source)
                        if command == "DATA" and status == b"354":
                            self.wfile.write(data)
                            total = 0
                            while True:
                                content = self.rfile.readline(65537)
                                total += len(content)
                                if not content or len(content) > 65536 or total > 17 * 1024 * 1024:
                                    raise ConnectionError("synthetic proxy data limit")
                                upstream.sendall(content)
                                if content == b".\r\n":
                                    break
                            data, status = reply(source)
                        if self.server.record(command, status, data):
                            # The upstream has committed/written 250; the client sees no reply.
                            return
                        self.wfile.write(data)
                        if command == "QUIT":
                            return


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--upstream-port", type=int, required=True)
    parser.add_argument("--cert", required=True)
    parser.add_argument("--key", required=True)
    parser.add_argument("--ca", required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--drop-next-success", action="store_true")
    args = parser.parse_args()
    with TLSProxy(args.port, args.upstream_port, args.cert, args.key, args.ca) as proxy:
        proxy.drop_next_success = args.drop_next_success
        proxy.record_path = args.evidence
        print("Synthetic SMTP observer ready on loopback; no payload logging.", flush=True)
        try:
            threading.Event().wait()
        except KeyboardInterrupt:
            pass
