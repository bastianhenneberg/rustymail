#!/usr/bin/env python3
"""A read-only guard between RustyMail's core and a real mail server.

For measurements against a mailbox that is in use (#12010). It forwards
reading and refuses everything that could change the mailbox, before it
reaches the server:

- JMAP (plain HTTP in, HTTPS out): GET for session, download and event
  source; POST to the API only if every method is a reading one. Upload,
  `*/set`, `*/import`, `*/copy`, `PushSubscription/*` and all else: 403.
- IMAP (TLS in with a self-signed certificate, TLS out): an allow-list of
  verbs. EXAMINE, never SELECT; FETCH only with BODY.PEEK / BINARY.PEEK,
  never BODY[, BINARY[ or RFC822 / RFC822.TEXT (they set \\Seen).

After the first refused login it forwards nothing more at all: failed
logins can get the address blocked, and one is enough to stop.

It logs counts, sizes and times as JSON lines, never contents, headers or
credentials. Control by files in --control: `cut` closes every open
connection (then removed), `hang` lets new connections hang while present.

  read_only_proxy.py --jmap-listen 18443 --jmap-upstream https://mail.example.com \
      --imap-listen 18993 --imap-upstream mail.example.com:993 \
      --cert cert.pem --key key.pem --log events.jsonl --control ctl/
"""

import argparse
import http.client
import json
import os
import re
import socket
import ssl
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from socketserver import ThreadingTCPServer, BaseRequestHandler
from urllib.parse import urlsplit

READING_JMAP_METHODS = {
    "Core/echo",
    "Mailbox/get", "Mailbox/changes", "Mailbox/query", "Mailbox/queryChanges",
    "Email/get", "Email/query", "Email/changes", "Email/queryChanges",
    "Thread/get", "Thread/changes",
    "SearchSnippet/get",
    "Identity/get",
}

READING_IMAP_VERBS = {
    "CAPABILITY", "NOOP", "LOGOUT", "LOGIN", "AUTHENTICATE", "ENABLE", "ID",
    "NAMESPACE", "LIST", "LSUB", "STATUS", "EXAMINE", "SEARCH", "FETCH",
    "IDLE", "CLOSE", "UNSELECT", "GETMETADATA", "CHECK",
}
READING_IMAP_UID_VERBS = {"FETCH", "SEARCH"}
# Items that set \Seen when fetched.
SEEN_SETTING = re.compile(r"BODY\[|BINARY\[|\bRFC822(?!\.SIZE|\.HEADER)\b")
LITERAL = re.compile(rb"\{(\d+)(\+?)\}\r\n$")


class Ledger:
    """What happened, without contents. Shared by both proxies."""

    def __init__(self, path, control):
        self.path = path
        self.control = control
        self.lock = threading.Lock()
        self.login_refused = False
        self.connections = set()
        os.makedirs(control, exist_ok=True)

    def write(self, **event):
        event["t"] = round(time.time(), 4)
        with self.lock:
            with open(self.path, "a") as log:
                log.write(json.dumps(event) + "\n")

    def refuse_logins(self, where):
        if not self.login_refused:
            self.login_refused = True
            self.write(kind="login_refused", where=where)
            print(f"LOGIN REFUSED ({where}): forwarding nothing more", file=sys.stderr, flush=True)

    def hanging(self):
        return os.path.exists(os.path.join(self.control, "hang"))

    def track(self, sock):
        with self.lock:
            self.connections.add(sock)

    def untrack(self, sock):
        with self.lock:
            self.connections.discard(sock)

    def watch_cut(self):
        cut = os.path.join(self.control, "cut")
        while True:
            if os.path.exists(cut):
                with self.lock:
                    open_ones = list(self.connections)
                for sock in open_ones:
                    try:
                        sock.shutdown(socket.SHUT_RDWR)
                    except OSError:
                        pass
                    try:
                        sock.close()
                    except OSError:
                        pass
                os.remove(cut)
                self.write(kind="cut", connections=len(open_ones))
            time.sleep(0.05)

    def hold_while_hanging(self):
        """A connection begun while `hang` is present gets no answer, ever."""
        if self.hanging():
            self.write(kind="hanging_connection")
            while True:
                time.sleep(3600)


# --------------------------------------------------------------------------
# JMAP
# --------------------------------------------------------------------------

def jmap_handler(ledger, upstream, own_base):
    target = urlsplit(upstream)
    upstream_base = f"{target.scheme}://{target.netloc}"
    context = ssl.create_default_context()

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *_):
            pass

        def setup(self):
            super().setup()
            ledger.track(self.connection)
            ledger.hold_while_hanging()

        def finish(self):
            if getattr(self, "upstream", None) is not None:
                self.upstream.close()
            ledger.untrack(self.connection)
            super().finish()

        def refuse(self, status, reason, **event):
            ledger.write(kind="jmap", status=status, blocked=reason, path_kind=self.path_kind(), **event)
            body = json.dumps({"blocked": reason}).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def path_kind(self):
            path = self.path
            if "well-known" in path or "session" in path:
                return "session"
            if "eventsource" in path:
                return "eventsource"
            if "download" in path:
                return "download"
            if "upload" in path:
                return "upload"
            return "api"

        def do_GET(self):
            self.forward("GET", None)

        def do_POST(self):
            length = int(self.headers.get("Content-Length") or 0)
            body = self.rfile.read(length)
            kind = self.path_kind()
            if kind != "api":
                return self.refuse(403, f"POST to {kind}")
            try:
                calls = json.loads(body).get("methodCalls", [])
                methods = [call[0] for call in calls]
            except (ValueError, AttributeError, IndexError, TypeError):
                return self.refuse(403, "unreadable request")
            writing = [m for m in methods if m not in READING_JMAP_METHODS]
            if writing:
                return self.refuse(403, "writing method", methods=methods)
            self.forward("POST", body, methods=methods)

        def do_PUT(self):
            self.refuse(403, "PUT")

        def do_DELETE(self):
            self.refuse(403, "DELETE")

        def do_PATCH(self):
            self.refuse(403, "PATCH")

        def forward(self, verb, body, methods=None):
            if ledger.login_refused:
                return self.refuse(503, "after refused login")
            kind = self.path_kind()
            started = time.time()
            # One upstream connection per client connection, kept alive like
            # the app's own: a TLS handshake per request would be measured
            # as the server's time. The push stream gets one of its own.
            if kind == "eventsource" or getattr(self, "upstream", None) is None:
                connection = http.client.HTTPSConnection(target.hostname, target.port or 443,
                                                         context=context, timeout=600)
                if kind != "eventsource":
                    self.upstream = connection
            else:
                connection = self.upstream
            headers = {name: value for name, value in self.headers.items()
                       if name.lower() not in ("host", "connection", "accept-encoding", "content-length")}
            headers["Host"] = target.netloc
            if body is not None:
                headers["Content-Length"] = str(len(body))
            try:
                try:
                    connection.request(verb, self.path, body=body, headers=headers)
                    response = connection.getresponse()
                except (http.client.RemoteDisconnected, BrokenPipeError, ConnectionResetError):
                    # The kept connection was closed by the server meanwhile:
                    # once more on a new one. Only reading gets here.
                    connection.close()
                    connection = http.client.HTTPSConnection(target.hostname, target.port or 443,
                                                             context=context, timeout=600)
                    if kind != "eventsource":
                        self.upstream = connection
                    connection.request(verb, self.path, body=body, headers=headers)
                    response = connection.getresponse()
            except OSError as error:
                ledger.write(kind="jmap", path_kind=kind, error=type(error).__name__)
                self.send_error(502)
                return
            if response.status == 401:
                ledger.refuse_logins("jmap")
            if kind == "eventsource" and response.status == 200:
                return self.stream(response, started)
            data = response.read()
            if kind == "session" or (response.getheader("Content-Type") or "").startswith("application/json"):
                data = data.replace(upstream_base.encode(), own_base.encode())
            self.send_response(response.status)
            for name, value in response.getheaders():
                low = name.lower()
                if low in ("content-length", "transfer-encoding", "connection", "content-encoding"):
                    continue
                if low == "location":
                    value = value.replace(upstream_base, own_base)
                self.send_header(name, value)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            ledger.write(kind="jmap", path_kind=kind, verb=verb, status=response.status,
                         methods=methods, bytes_out=len(body or b""), bytes_in=len(data),
                         ms=round((time.time() - started) * 1000, 1))

        def stream(self, response, started):
            self.send_response(200)
            self.send_header("Content-Type", response.getheader("Content-Type") or "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.flush()
            ledger.write(kind="jmap", path_kind="eventsource", status=200, opened=True,
                         ms=round((time.time() - started) * 1000, 1))
            total = 0
            try:
                while True:
                    chunk = response.read1(65536)
                    if not chunk:
                        break
                    total += len(chunk)
                    ledger.write(kind="jmap", path_kind="eventsource", chunk=len(chunk))
                    self.wfile.write(chunk)
                    self.wfile.flush()
            except OSError:
                pass
            ledger.write(kind="jmap", path_kind="eventsource", closed=True, bytes_in=total)
            self.close_connection = True

    return Handler


# --------------------------------------------------------------------------
# IMAP
# --------------------------------------------------------------------------

def imap_verdict(line):
    """None if the command only reads, otherwise why not."""
    text = line.decode("utf-8", "replace").rstrip("\r\n")
    parts = text.split(" ", 3)
    if len(parts) < 2:
        return "no command"
    verb = parts[1].upper()
    if verb == "UID":
        if len(parts) < 3 or parts[2].upper() not in READING_IMAP_UID_VERBS:
            return "UID " + (parts[2].upper() if len(parts) > 2 else "")
        verb = parts[2].upper()
        rest = parts[3] if len(parts) > 3 else ""
    else:
        if verb not in READING_IMAP_VERBS:
            return verb
        rest = " ".join(parts[2:])
    if verb == "FETCH" and SEEN_SETTING.search(rest.upper()):
        return "FETCH that sets \\Seen"
    return None


def imap_verb(line):
    parts = line.decode("utf-8", "replace").split(" ", 3)
    if len(parts) < 2:
        return "?"
    verb = parts[1].upper().strip()
    if verb == "UID" and len(parts) > 2:
        return "UID " + parts[2].upper().strip()
    return verb


def imap_handler(ledger, upstream_host, upstream_port, insecure=False):
    context = ssl.create_default_context()
    if insecure:
        # Only for a local test server with a self-signed certificate.
        context.check_hostname = False
        context.verify_mode = ssl.CERT_NONE

    class Handler(BaseRequestHandler):
        def handle(self):
            client = self.request
            ledger.track(client)
            ledger.hold_while_hanging()
            if ledger.login_refused:
                client.sendall(b"* BYE read-only proxy: login was refused before\r\n")
                ledger.write(kind="imap", blocked="after refused login")
                return
            started = time.time()
            try:
                raw = socket.create_connection((upstream_host, upstream_port), timeout=600)
                server = context.wrap_socket(raw, server_hostname=upstream_host)
            except OSError as error:
                ledger.write(kind="imap", error=type(error).__name__)
                return
            ledger.track(server)
            ledger.write(kind="imap", connected=True, ms=round((time.time() - started) * 1000, 1))
            state = {"login_tags": set(), "sasl_tag": None, "idle_tag": None, "bytes_in": 0}
            pump = threading.Thread(target=self.from_server, args=(server, client, state), daemon=True)
            pump.start()
            try:
                self.from_client(client, server, state)
            finally:
                for sock in (server, client):
                    try:
                        sock.close()
                    except OSError:
                        pass
                ledger.untrack(server)
                ledger.untrack(client)
                ledger.write(kind="imap", closed=True, bytes_in=state["bytes_in"])

        def from_server(self, server, client, state):
            reader = server.makefile("rb")
            try:
                while True:
                    line = reader.readline()
                    if not line:
                        break
                    state["bytes_in"] += len(line)
                    tag = line.split(b" ", 1)[0].decode("ascii", "replace")
                    status = line.split(b" ", 2)[1].upper() if line.count(b" ") >= 1 else b""
                    if tag in state["login_tags"]:
                        state["login_tags"].discard(tag)
                        if status != b"OK":
                            ledger.refuse_logins("imap")
                    if state["sasl_tag"] == tag:
                        state["sasl_tag"] = None
                    if state["idle_tag"] == tag:
                        state["idle_tag"] = None
                    match = LITERAL.search(line)
                    client.sendall(line)
                    if match:
                        size = int(match.group(1))
                        data = reader.read(size)
                        state["bytes_in"] += len(data)
                        client.sendall(data)
            except OSError:
                pass
            try:
                client.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

        def from_client(self, client, server, state):
            reader = client.makefile("rb")
            while True:
                line = reader.readline()
                if not line:
                    return
                if state["sasl_tag"] is not None or (state["idle_tag"] is not None
                                                     and line.strip().upper() == b"DONE"):
                    # SASL data or the end of an IDLE: no command of its own.
                    server.sendall(line)
                    continue
                verdict = imap_verdict(line)
                tag = line.split(b" ", 1)[0]
                verb = imap_verb(line)
                if ledger.login_refused:
                    verdict = "after refused login"
                if verdict is not None:
                    ledger.write(kind="imap", verb=verb, blocked=verdict)
                    client.sendall(tag + b" NO [CANNOT] read-only proxy refused this command\r\n")
                    # A non-synchronizing literal ("{n+}") follows anyway and
                    # belongs to the refused command; for "{n}" the client
                    # waits for "+" and, given NO, sends nothing.
                    match = LITERAL.search(line)
                    if match and match.group(2) == b"+":
                        reader.read(int(match.group(1)))
                    continue
                ledger.write(kind="imap", verb=verb)
                tag_text = tag.decode("ascii", "replace")
                if verb in ("LOGIN", "AUTHENTICATE"):
                    state["login_tags"].add(tag_text)
                if verb == "AUTHENTICATE":
                    state["sasl_tag"] = tag_text
                if verb == "IDLE":
                    state["idle_tag"] = tag_text
                # A command may continue after literals ("{n}"): the parts
                # belong to it and are forwarded unchecked as data.
                while True:
                    server.sendall(line)
                    match = LITERAL.search(line)
                    if not match:
                        break
                    server.sendall(reader.read(int(match.group(1))))
                    line = reader.readline()
                    if not line:
                        return

    return Handler


class QuietTCPServer(ThreadingTCPServer):
    daemon_threads = True
    allow_reuse_address = True


class QuietHTTPServer(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--jmap-listen", type=int)
    parser.add_argument("--jmap-upstream")
    parser.add_argument("--imap-listen", type=int)
    parser.add_argument("--imap-upstream")
    parser.add_argument("--imap-upstream-insecure", action="store_true",
                        help="test servers only: do not verify the upstream certificate")
    parser.add_argument("--cert")
    parser.add_argument("--key")
    parser.add_argument("--log", required=True)
    parser.add_argument("--control", required=True)
    args = parser.parse_args()

    ledger = Ledger(args.log, args.control)
    threading.Thread(target=ledger.watch_cut, daemon=True).start()
    servers = []
    if args.jmap_listen:
        own_base = f"http://127.0.0.1:{args.jmap_listen}"
        handler = jmap_handler(ledger, args.jmap_upstream, own_base)
        servers.append(QuietHTTPServer(("127.0.0.1", args.jmap_listen), handler))
    if args.imap_listen:
        host, port = args.imap_upstream.rsplit(":", 1)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(args.cert, args.key)

        class TlsServer(QuietTCPServer):
            def get_request(self):
                sock, address = self.socket.accept()
                return tls.wrap_socket(sock, server_side=True), address

        servers.append(TlsServer(("127.0.0.1", args.imap_listen), imap_handler(ledger, host, int(port), args.imap_upstream_insecure)))
    for server in servers:
        threading.Thread(target=server.serve_forever, daemon=True).start()
    print("ready", flush=True)
    try:
        while True:
            time.sleep(3600)
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
