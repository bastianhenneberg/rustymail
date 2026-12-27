#!/usr/bin/env python3
"""Three mails in the inbox and three in the trash, for the empty trash tour (#12027).

    docs/empty_trash_testpost.py <address> [smtp port] [imaps port]

GreenMail makes the user at the first mail, password = address.
"""

import email.utils
import imaplib
import smtplib
import ssl
import sys
import time
from email.message import EmailMessage

address = sys.argv[1]
smtp_port = int(sys.argv[2]) if len(sys.argv) > 2 else 3025
imaps_port = int(sys.argv[3]) if len(sys.argv) > 3 else 3993

now = time.time()


def mail(name, sender, subject, hours):
    message = EmailMessage()
    message["Subject"] = subject
    message["From"] = f"{sender} <{name}@test.example>"
    message["To"] = address
    message["Date"] = email.utils.formatdate(now - 3600 * hours)
    message["Message-ID"] = f"<trash-{name}-{int(now)}@test.example>"
    message.set_content(f"Text: {subject}")
    return message


with smtplib.SMTP("127.0.0.1", smtp_port) as smtp:
    smtp.send_message(mail("lena", "Lena Sommer", "Treffen am Donnerstag", 1))
    smtp.send_message(mail("jonas", "Jonas Weber", "Angebot Dachrinne", 2))
    smtp.send_message(mail("mira", "Mira Kaya", "Fotos vom Wochenende", 3))

# GreenMail signs its certificate itself.
with imaplib.IMAP4_SSL("127.0.0.1", imaps_port, ssl_context=ssl._create_unverified_context()) as imap:
    imap.login(address, address)
    imap.create("Trash")
    for trashed in (
        mail("news", "Newsletter", "Nur heute: 20 Prozent", 26),
        mail("paket", "Paketdienst", "Ihre Sendung ist da", 27),
        mail("forum", "Forum", "Neue Antwort im Thema", 28),
    ):
        imap.append("Trash", None, None, trashed.as_bytes())
print("3 mails in the inbox and 3 in the trash for", address)
