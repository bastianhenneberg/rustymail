#!/usr/bin/env python3
"""Newsletters with remote images that are opened again and again (bug #2028).

    docs/reopen_testpost.py serve [port]                    the image server, default 19028
    docs/reopen_testpost.py deliver [account] [image host]

Environment: REOPEN_SMTP (default 3025), REOPEN_IMAP (default 3143, plain).

Everything in them is invented. The mail server "confirms" the senders, so
their images may be approved for good. The images are large and slow, and in two
of the mails one never comes: the mail has to stand there all the same.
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
from email.mime.text import MIMEText

NOW = time.time()


def png(width, height, one, two, alpha=None):
    """Broad diagonal stripes in two colours; `alpha` makes the second one see-through."""
    def pixel(colour, opacity):
        return bytes(colour) + (bytes([opacity]) if alpha is not None else b"")

    a, b = pixel(one, 255), pixel(two, 255 if alpha is None else alpha)
    line = (a * 60 + b * 60) * (width // 120 + 2)
    size = len(a)
    rows = b"".join(b"\0" + line[(y % 120) * size:(y % 120 + width) * size] for y in range(height))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 2 if alpha is None else 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


# path: (seconds to wait, image)
IMAGES = {
    "/logo": (0.1, png(240, 80, (64, 159, 255), (255, 255, 255), alpha=0)),
    "/hero": (0.8, png(1200, 900, (64, 159, 255), (23, 24, 26))),
    "/photo": (0.5, png(1280, 1600, (31, 136, 61), (240, 200, 60))),
    "/tall": (1.2, png(1200, 3000, (200, 70, 50), (250, 230, 220))),
    "/pixel": (0.0, png(1, 1, (255, 255, 255), (255, 255, 255), alpha=0)),
}


# A counting pixel whose server never answers: the app gives up after 15 seconds.
IMAGES["/hangs"] = (60, IMAGES["/pixel"][1])


class Server(http.server.ThreadingHTTPServer):
    request_queue_size = 64


class Images(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        wait, body = IMAGES.get(self.path.split("?")[0], (0, None))
        time.sleep(wait)
        self.send_response(200 if body else 404)
        self.send_header("Content-Type", "image/png")
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        self.wfile.write(body or b"")

    def handle_one_request(self):
        try:
            super().handle_one_request()
        except (BrokenPipeError, ConnectionResetError):
            self.close_connection = True  # The app gave up waiting.

    def log_message(self, form, *args):
        sys.stderr.write("%.3f %s\n" % (time.time(), form % args))


def files(count):
    return "".join(f'<tr><td class="text" style="padding:8px 40px;font:14px Arial">Datei {n:02}.pdf · {n * 3} MB</td></tr>' for n in range(1, count + 1))


def transfer(host):
    """A file service: grey ground, a white card of 600, its own dark version."""
    return f"""<!DOCTYPE html><html lang="de"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><meta name="color-scheme" content="light dark">
<meta name="supported-color-schemes" content="light dark"><style>
:root{{color-scheme:light dark}}body{{margin:0;padding:0;width:100%!important}}img{{border:0;display:block}}
@media only screen and (max-width:620px){{.card{{width:100%!important}}.fluid{{width:100%!important;height:auto!important}}}}
@media (prefers-color-scheme:dark){{body,.ground{{background:#000!important}}.card{{background:#17181a!important}}.text{{color:#f4f4f4!important}}}}
</style></head><body bgcolor="#f4f4f4"><table class="ground" width="100%" height="100%" bgcolor="#f4f4f4" cellpadding="0" cellspacing="0"><tr><td align="center">
<table class="card" width="600" bgcolor="#ffffff" cellpadding="0" cellspacing="0">
<tr><td align="center" style="padding:30px"><img src="{host}/logo" width="120" alt="Paketdienst"></td></tr>
<tr><td class="text" align="center" style="font:26px Arial;color:#17181a;padding:0 40px 20px">Jana Albrecht hat Ihnen Dateien geschickt</td></tr>
<tr><td><img class="fluid" src="{host}/hero" width="600" alt="Vorschau"></td></tr>{files(12)}
<tr><td><img class="fluid" src="{host}/photo" width="600" alt=""></td></tr>
<tr><td class="text" style="padding:30px 40px;font:12px Arial">Diese Übertragung läuft in sieben Tagen ab.</td></tr></table>
</td></tr></table><img src="{host}/hangs" width="1" height="1"></body></html>"""


def fixed(host):
    """No version for telephones: 640 wide, so WebKit has to fit it in.
    The long hidden preview text keeps WebKit busy, as a slower telephone would be."""
    return f"""<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">
<html><head><style>body{{margin:0;background:#17181a}}</style></head><body><div style="display:none">{"<span>&zwnj;&nbsp;</span>" * 40000}</div><table width="640" cellpadding="0" cellspacing="0" background="{host}/photo" bgcolor="#17181a">
<tr><td style="padding:20px"><img src="{host}/logo" width="240"></td></tr>
<tr><td style="color:#fff;font:30px Georgia;padding:20px">Ihre Rechnung liegt bereit</td></tr>
<tr><td><img src="{host}/hero" width="640"></td></tr>{files(20)}<tr><td><img src="{host}/hero" width="800"></td></tr></table><img src="{host}/hangs" width="1" height="1"></body></html>"""


def long(host):
    """Very long, all images without a size."""
    rows = "".join(f'<h2>Angebot {n}</h2><img src="{host}/tall?{n}" style="width:100%"><p>Beschreibung zu Angebot {n}.</p>' for n in range(1, 9))
    return f'<html><body style="margin:0;font-family:Arial"><h1>Winterkatalog</h1>{rows}</body></html>'


def announced(host):
    """Says it can do dark (`color-scheme`), but brings no dark colours."""
    return f"""<!DOCTYPE html><html><head><style>:root{{color-scheme:light dark;supported-color-schemes:light dark}}</style></head>
<body style="margin:0;padding:20px;font:16px Arial"><table width="100%"><tr><td align="center"><img src="{host}/logo" width="120"></td></tr>
<tr><td style="color:#17181a;font-size:26px">Ihre Dateien wurden heruntergeladen</td></tr>
<tr><td style="color:#17181a;padding:20px 0">Jana Albrecht hat Ihre Übertragung geöffnet.</td></tr>{files(8)}
<tr><td><img src="{host}/pixel" width="100%" height="200"></td></tr></table></body></html>"""


MAILS = [
    ("Dateien heruntergeladen", "Paketdienst Post <hallo@dateien.example>", announced),
    ("Dateien von Jana Albrecht", "Paketdienst Muster <noreply@paketdienst.example>", transfer),
    ("Rechnung Dezember", "Rechnungsstelle Muster <post@rechnung.example>", fixed),
    ("Winterkatalog", "Katalog Muster <news@katalog.example>", long),
]


def deliver(account, host):
    # GreenMail creates the account with the first mail; the password is the address.
    with smtplib.SMTP("127.0.0.1", int(os.environ.get("REOPEN_SMTP", 3025))) as smtp:
        first = EmailMessage()
        first["From"], first["To"], first["Subject"] = "a@paketdienst.example", account, "Konto anlegen"
        first.set_content("x")
        smtp.send_message(first)
    imap = imaplib.IMAP4("127.0.0.1", int(os.environ.get("REOPEN_IMAP", 3143)))
    imap.login(account, account)
    imap.select("INBOX")
    imap.store("1:*", "+FLAGS", r"(\Deleted)")
    imap.expunge()
    for number, (subject, sender, html) in enumerate(MAILS):
        mail = MIMEText(html(f"http://{host}"), "html", "utf-8")
        domain = sender.rstrip(">").split("@")[1]
        # As the receiving server writes it: the sender is confirmed.
        mail["Authentication-Results"] = f"mx.localhost; dkim=pass header.d={domain}; dmarc=pass"
        mail["Subject"], mail["From"], mail["To"] = subject, sender, f"Test <{account}>"
        mail["Message-ID"] = f"<reopen-{number}-{int(NOW)}@{domain}>"
        mail["Date"] = email.utils.formatdate(NOW - 600 * (number + 1))
        ok, answer = imap.append("INBOX", "()", imaplib.Time2Internaldate(NOW - 600 * (number + 1)), mail.as_bytes())
        assert ok == "OK", answer
    print(account, "INBOX", imap.select("INBOX")[1][0].decode())
    imap.logout()


if __name__ == "__main__":
    if sys.argv[1:2] == ["serve"]:
        port = int(sys.argv[2]) if len(sys.argv) > 2 else 19028
        Server(("127.0.0.1", port), Images).serve_forever()
    elif sys.argv[1:2] == ["deliver"]:
        deliver(*(sys.argv[2:] + ["schwarz@localhost", "localhost:19028"][len(sys.argv) - 2:]))
    else:
        sys.exit(__doc__)
