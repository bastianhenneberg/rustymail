#!/usr/bin/env python3
"""Mail for the row actions tour (#12070): inbox, drafts, spam, an empty trash.

    docs/row_actions_testpost.py <address> [smtp port] [imaps port]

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


def mail(name, sender, recipient, subject, hours):
    message = EmailMessage()
    message["Subject"] = subject
    message["From"] = sender
    message["To"] = recipient
    message["Date"] = email.utils.formatdate(now - 3600 * hours)
    message["Message-ID"] = f"<row-{name}-{int(now)}@test.example>"
    message.set_content(f"Text: {subject}")
    return message


with smtplib.SMTP("127.0.0.1", smtp_port) as smtp:
    smtp.send_message(mail("lena", "Lena Sommer <lena@test.example>", address, "Treffen am Donnerstag", 1))
    smtp.send_message(mail("jonas", "Jonas Weber <jonas@test.example>", address, "Angebot Dachrinne", 2))
    smtp.send_message(mail("mira", "Mira Kaya <mira@test.example>", address, "Fotos vom Wochenende", 3))

# GreenMail signs its certificate itself.
with imaplib.IMAP4_SSL("127.0.0.1", imaps_port, ssl_context=ssl._create_unverified_context()) as imap:
    imap.login(address, address)
    for folder in ("Drafts", "Junk", "Trash"):
        imap.create(folder)
    for draft in (
        mail("eva", address, "Eva Klein <eva@test.example>", "Rückfrage zur Rechnung", 4),
        mail("paul", address, "Paul Brandt <paul@test.example>", "Urlaub im Mai", 5),
    ):
        imap.append("Drafts", r"(\Draft \Seen)", None, draft.as_bytes())
    spam = mail("gewinn", "Gewinnspiel <gewinn@test.example>", address, "Sie haben gewonnen", 6)
    imap.append("Junk", None, None, spam.as_bytes())
print("3 mails in the inbox, 2 drafts and 1 spam mail for", address)
