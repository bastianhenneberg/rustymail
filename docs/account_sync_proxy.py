#!/usr/bin/env python3
"""Stands between an app and GreenMail to check "Jetzt abgleichen" (#11907).

    docs/account_sync_proxy.py [--target localhost:3993] [--port 5993] [--control 5792]

IMAPS with a certificate issued just now (only a test build accepts it). It
hides IDLE: with it the app hears of new mail by itself, and nobody could tell
what the button did. Without it the app polls once a minute.

    curl localhost:5792/pass                   through unchanged
    curl localhost:5792/hold                   nothing gets through until "pass"
    curl localhost:5792/down                   no server at all
    curl localhost:5792/mail/<user>/<subject>  puts an unread mail into the inbox of
                                               <user>@localhost, in an IMAP session
                                               of its own past the proxy
                                               (login and password: the address)
"""

import argparse
import asyncio
import email.message
import email.utils
import imaplib
import os
import ssl
import subprocess
import tempfile
import time
import urllib.parse


def unchecked():
    context = ssl.create_default_context()
    context.check_hostname = False
    context.verify_mode = ssl.CERT_NONE
    return context


class Proxy:
    def __init__(self, target):
        self.host, port = target.rsplit(":", 1)
        self.port = int(port)
        self.mode = "pass"
        self.changed = asyncio.Condition()
        self.open = set()

    async def switch(self, mode):
        async with self.changed:
            self.mode = mode
            self.changed.notify_all()
        if mode == "down":
            for writer in list(self.open):
                writer.close()

    async def connect(self, from_app, to_app):
        if self.mode == "down":
            to_app.close()
            return
        pair = {to_app}
        self.open.add(to_app)
        try:
            from_server, to_server = await asyncio.open_connection(self.host, self.port, ssl=unchecked())
            pair.add(to_server)
            self.open.add(to_server)
            ways = [
                asyncio.ensure_future(self.forward(from_app, to_server)),
                asyncio.ensure_future(self.back(from_server, to_app)),
            ]
            _, rest = await asyncio.wait(ways, return_when=asyncio.FIRST_COMPLETED)
            for way in rest:
                way.cancel()
            await asyncio.gather(*ways, return_exceptions=True)
        except OSError as error:
            print("connection:", error, flush=True)
        finally:
            for writer in pair:
                self.open.discard(writer)
                writer.close()

    async def forward(self, reader, writer):
        while piece := await reader.read(65536):
            async with self.changed:
                await self.changed.wait_for(lambda: self.mode != "hold")
            writer.write(piece)
            await writer.drain()

    async def back(self, reader, writer):
        while piece := await reader.read(65536):
            # Same length, so that no literal count is off.
            if b"CAPABILITY" in piece:
                piece = piece.replace(b" IDLE", b" XDLE")
            writer.write(piece)
            await writer.drain()

    def deliver(self, user, subject):
        address = f"{user}@localhost"
        mail = email.message.EmailMessage()
        mail["From"] = "Lena Sommer <lena@example.org>"
        mail["To"] = address
        mail["Subject"] = subject
        mail["Date"] = email.utils.formatdate(localtime=True)
        mail["Message-ID"] = email.utils.make_msgid(domain="example.org")
        mail.set_content("Erfundene Testpost.\n")
        with imaplib.IMAP4_SSL(self.host, self.port, ssl_context=unchecked()) as session:
            session.login(address, address)
            answer, _ = session.append("INBOX", None, imaplib.Time2Internaldate(time.time()), mail.as_bytes())
            assert answer == "OK", answer

    async def control(self, reader, writer):
        request = await reader.readline()
        if not request:
            # Only looked whether somebody is listening.
            writer.close()
            return
        path = request.split()[1].decode().strip("/")
        while (await reader.readline()).strip():
            pass
        word, *rest = [urllib.parse.unquote(part) for part in path.split("/")]
        status = "200 OK"
        if word in ("pass", "hold", "down"):
            await self.switch(word)
        elif word == "mail" and len(rest) == 2:
            await asyncio.to_thread(self.deliver, *rest)
        else:
            status = "404 Unknown"
        print(f"{time.time():.3f} {path} {status}", flush=True)
        writer.write(f"HTTP/1.1 {status}\r\nContent-Length: 3\r\nConnection: close\r\n\r\nok\n".encode())
        await writer.drain()
        writer.close()


def certificate():
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    with tempfile.TemporaryDirectory() as folder:
        key, cert, config = (os.path.join(folder, name) for name in ("k.pem", "c.pem", "c.cnf"))
        # With an extension: otherwise the Mac's LibreSSL issues version 1,
        # and rustls only takes version 3.
        with open(config, "w") as file:
            file.write("[req]\ndistinguished_name=n\nx509_extensions=e\n[n]\n[e]\nsubjectAltName=DNS:localhost\n")
        command = "openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=localhost -config".split()
        subprocess.run(command + [config, "-keyout", key, "-out", cert], check=True, stderr=subprocess.DEVNULL)
        context.load_cert_chain(cert, key)
    return context


async def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--target", default="localhost:3993")
    parser.add_argument("--port", type=int, default=5993)
    parser.add_argument("--control", type=int, default=5792)
    choice = parser.parse_args()
    proxy = Proxy(choice.target)
    await asyncio.start_server(proxy.connect, "localhost", choice.port, ssl=certificate())
    await asyncio.start_server(proxy.control, "localhost", choice.control)
    print("ready", flush=True)
    await asyncio.Event().wait()


if __name__ == "__main__":
    asyncio.run(main())
