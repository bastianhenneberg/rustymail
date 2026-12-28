#!/usr/bin/env python3
"""Test mail for the header of the reading view (#12048), and the images in it.

    docs/reading_header_testpost.py serve [port]            the image server, default 18957
    docs/reading_header_testpost.py deliver [account] [image host]

Environment: READING_SMTP (default 3025), READING_IMAP (default 3143, plain).

Two conversations, everything in them invented:

* A help desk writes twice: a subject of two lines, a logo at the top right, a
  long signature repeated in the second mail. The mail server "confirms" the
  sender (Authentication-Results), so its images may load automatically.
* "Bildarten": one row per way a mail refers to an image or a server hands it
  out. A browser shows a green square in every row.
"""

import email.utils
import http.server
import imaplib
import os
import smtplib
import struct
import sys
import time
import zlib
from email.message import EmailMessage
from email.mime.image import MIMEImage
from email.mime.multipart import MIMEMultipart
from email.mime.nonmultipart import MIMENonMultipart
from email.mime.text import MIMEText
from email import encoders

NOW = time.time()
DESK = "Helpdesk Muster Textil <helpdesk@muster-textil.example>"


def png(width, height, rgb):
    rows = b"".join(b"\0" + bytes(rgb) * width for _ in range(height))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


GREEN = png(60, 30, (31, 136, 61))
SVG = b'<svg xmlns="http://www.w3.org/2000/svg" width="60" height="30"><rect width="60" height="30" fill="#1f883d"/></svg>'

# path: (status, content type or None, body)
ANSWERS = {
    "/png": (200, "image/png", GREEN),
    "/octet": (200, "application/octet-stream", GREEN),
    "/binary": (200, "binary/octet-stream", GREEN),
    "/none": (200, None, GREEN),
    "/plain": (200, "text/plain", GREEN),
    "/svg": (200, "image/svg+xml", SVG),
    "/query": (200, "image/png", GREEN),
    "/a": (200, "image/png", GREEN),
    "/html": (200, "text/html", b"<p>not an image</p>"),
}


class Images(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path = self.path.split("?")[0]
        if path == "/redirect":
            self.send_response(302)
            self.send_header("Location", "/png")
            self.end_headers()
            return
        status, kind, body = ANSWERS.get(path) or ((200, "image/png", GREEN) if path.startswith("/a") else (404, "text/plain", b""))
        self.send_response(status)
        if kind:
            self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def rows(host):
    base = f"http://{host}"
    return [
        ("image/png", f'<img src="{base}/png">'),
        ("application/octet-stream", f'<img src="{base}/octet">'),
        ("binary/octet-stream", f'<img src="{base}/binary">'),
        ("ohne Content-Type", f'<img src="{base}/none">'),
        ("text/plain", f'<img src="{base}/plain">'),
        ("SVG", f'<img src="{base}/svg">'),
        ("Weiterleitung", f'<img src="{base}/redirect">'),
        ("&amp;amp; in der Adresse", f'<img src="{base}/query?a=1&amp;b=2">'),
        ("| in der Adresse", f'<img src="{base}/query?a=1|2">'),
        ("Leerzeichen", f'<img src="{base}/a b.png">'),
        ("Umlaut", f'<img src="{base}/a-grün.png">'),
        ("[ ] in der Adresse", f'<img src="{base}/query?a[0]=1">'),
        ("ohne Schema //", f'<img src="//{host}/png">'),
        ("Zeilenumbruch in der Adresse", f'<img src="\n{base}/png\n">'),
        ("srcset", f'<img srcset="{base}/png 1x">'),
        ("background", f'<table><tr><td background="{base}/png" width="60" height="30"></td></tr></table>'),
        ("cid image/png", '<img src="cid:right@x">'),
        ("cid octet-stream", '<img src="cid:octet@x">'),
        ("cid mit &amp;amp;", '<img src="cid:a&amp;b@x">'),
        ("cid mit +", '<img src="cid:a+b@x">'),
    ]


def related(html, parts):
    m = MIMEMultipart("related")
    m.attach(MIMEText(html, "html", "utf-8"))
    for content_id, kind in parts:
        if kind == "png":
            part = MIMEImage(GREEN, "png")
        else:
            part = MIMENonMultipart("application", "octet-stream")
            part.set_payload(GREEN)
            encoders.encode_base64(part)
        part["Content-ID"] = f"<{content_id}>"
        part["Content-Disposition"] = 'inline; filename="logo.png"'
        m.attach(part)
    return m


SIGNATURE = (
    "<p>Mit freundlichen Grüßen</p><p>Mira Beispiel<br>Kundenservice<br>Muster Textil GmbH<br>"
    "Tel. 0123 456-10<br>Musterweg 5<br>12345 Musterstadt<br>Geschäftsführung: Pia Probe<br>"
    "Registergericht Musterstadt, HRB 1234<br>Diese Nachricht ist nur für den Empfänger bestimmt.</p>"
)


def desk_mail(account, host, number, text, quoted="", previous=None):
    html = (
        '<html><body style="font-family:Arial,sans-serif;font-size:15px">'
        f'<table width="100%"><tr><td>Ticket 4711</td><td align="right"><img src="http://{host}/binary" width="120" height="60" alt="Logo"></td></tr></table>'
        f"<p>{text}</p>{SIGNATURE}{quoted}</body></html>"
    )
    m = MIMEText(html, "html", "utf-8")
    m["Subject"] = ("Re: " if previous else "") + "Ihre Anfrage zu den Lieferzeiten der Poloshirts für das Sommerfest im nächsten Jahr"
    m["From"] = DESK
    m["Message-ID"] = f"<desk-{number}-{int(NOW)}@muster-textil.example>"
    if previous:
        m["In-Reply-To"] = m["References"] = previous
    return m


def deliver(account, host):
    # GreenMail creates the account with the first mail; the password is the address.
    with smtplib.SMTP("127.0.0.1", int(os.environ.get("READING_SMTP", 3025))) as smtp:
        first = EmailMessage()
        first["From"], first["To"], first["Subject"] = "a@muster-textil.example", account, "Konto anlegen"
        first.set_content("x")
        smtp.send_message(first)
    imap = imaplib.IMAP4("127.0.0.1", int(os.environ.get("READING_IMAP", 3143)))
    imap.login(account, account)
    imap.select("INBOX")
    imap.store("1:*", "+FLAGS", r"(\Deleted)")
    imap.expunge()

    one = desk_mail(account, host, 1, "wir haben Ihre Anfrage erhalten und melden uns bis morgen.")
    two = desk_mail(account, host, 2, "die Poloshirts sind ab Februar wieder lieferbar. Sollen wir Ihnen 40 Stück zurücklegen?", previous=one["Message-ID"])
    kinds = related(
        "<html><body><table cellpadding=4>" + "".join(f"<tr><td>{n}</td><td>{i}</td></tr>" for n, i in rows(host)) + "</table></body></html>",
        [("right@x", "png"), ("octet@x", "octet"), ("a&b@x", "png"), ("a+b@x", "png")],
    )
    kinds["Subject"], kinds["From"] = "Bildarten", "Bildprobe <probe@muster-textil.example>"
    for m, age, seen in ((one, 26 * 3600, True), (two, 600, False), (kinds, 7200, True)):
        # As the receiving server writes it: the sender is confirmed.
        m["Authentication-Results"] = "mx.localhost; dkim=pass header.d=muster-textil.example; dmarc=pass"
        m["To"] = f"Bastian Test <{account}>"
        m["Date"] = email.utils.formatdate(NOW - age)
        date = imaplib.Time2Internaldate(NOW - age)
        ok, answer = imap.append("INBOX", r"(\Seen)" if seen else "()", date, m.as_bytes())
        assert ok == "OK", answer
    print(account, "INBOX", imap.select("INBOX")[1][0].decode())
    imap.logout()


if __name__ == "__main__":
    if sys.argv[1:2] == ["serve"]:
        port = int(sys.argv[2]) if len(sys.argv) > 2 else 18957
        http.server.ThreadingHTTPServer(("127.0.0.1", port), Images).serve_forever()
    elif sys.argv[1:2] == ["deliver"]:
        deliver(*(sys.argv[2:] + ["kopf@localhost", "localhost:18957"][len(sys.argv) - 2:]))
    else:
        sys.exit(__doc__)
