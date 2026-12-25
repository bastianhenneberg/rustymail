#!/usr/bin/env python3
"""99 mails for the list position tour (#11980), "Mail 01" the newest.

    docs/list_position_testpost.py <address> [smtp port] [imaps port]

Also creates the trash folder: without one, a delete is refused and the rows
come back. GreenMail makes the user at the first mail, password = address.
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
with smtplib.SMTP("127.0.0.1", smtp_port) as smtp:
    for number in range(1, 100):
        mail = EmailMessage()
        mail["Subject"] = f"Mail {number:02d}"
        mail["From"] = f"Absender {number:02d} <a{number:02d}@test.example>"
        mail["To"] = address
        mail["Date"] = email.utils.formatdate(now - 60 * number)
        mail["Message-ID"] = f"<position-{number}-{int(now)}@test.example>"
        mail.set_content(f"Text {number}")
        smtp.send_message(mail)

# GreenMail signs its certificate itself.
with imaplib.IMAP4_SSL("127.0.0.1", imaps_port, ssl_context=ssl._create_unverified_context()) as imap:
    imap.login(address, address)
    imap.create("Trash")
print("99 mails for", address)
