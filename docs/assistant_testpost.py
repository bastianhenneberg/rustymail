#!/usr/bin/env python3
"""Test mail for tours of the assistant (#11774, A3) in the GreenMail container.

    docs/assistant_testpost.py [account …]          default: assistent-a3@localhost
    docs/assistant_testpost.py --count [account …]  only counts, per folder

An offer with a question to answer, a newsletter that fits no folder, and the
folders Kunden / Albrecht and Rechnungen. All senders and contents are made
up. Empties only the named accounts first; the password is the address.
"""

import email.utils
import imaplib
import re
import smtplib
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from nachzug_testpost import JANA, mail  # noqa: E402

FOLDERS = ("INBOX", "Sent", "Drafts", "Trash", "Kunden", "Kunden.Albrecht", "Rechnungen")
OFFER = (
    "Guten Tag, das Gartenhaus können wir für 4.200 Euro liefern, Aufbau inbegriffen.\n\n"
    "Wann möchten Sie es sich bei uns ansehen? Nennen Sie mir gern einen Tag und eine Uhrzeit.\n\n"
    "Mit freundlichen Grüßen\nJana Albrecht"
)


def login(account):
    imap = imaplib.IMAP4("127.0.0.1", 3143)
    imap.login(account, account)
    return imap


def existing(imap):
    return [re.search(r'"?([^" ]+)"?$', line.decode()).group(1) for line in imap.list()[1] if line]


def deliver(account):
    with smtplib.SMTP("127.0.0.1", 3025) as smtp:
        smtp.send_message(mail("Anlage <anlage@nachzug.example>", account, "Konto anlegen", 30))
    imap = login(account)
    for folder in FOLDERS[1:]:
        imap.create(folder)
    for folder in existing(imap):
        if imap.select(folder)[0] == "OK":
            imap.store("1:*", "+FLAGS", r"(\Deleted)")
            imap.expunge()
    me = f"Kim Beispiel <{account}>"
    first = "<gartenhaus-1@nachzug.example>"
    second = "<gartenhaus-2@nachzug.example>"
    post = [
        ("INBOX", mail(JANA, me, "Angebot Gartenhaus", 2, text="Guten Tag, danke für Ihre Anfrage. Das Angebot folgt morgen.", kennung=first), True),
        ("Sent", mail(me, JANA, "Re: Angebot Gartenhaus", 1.5, text="Hallo Frau Albrecht, gern, ich warte darauf.\n\nViele Grüße\nKim", kennung=second, auf=first, kette=[first]), True),
        ("INBOX", mail(JANA, me, "Re: Angebot Gartenhaus", 0.1, text=OFFER, auf=second, kette=[first, second]), False),
        ("INBOX", mail("Staudengärtnerei Moor <post@stauden.example>", me, "Stauden im Winter", 0.5, text="Was jetzt zurückgeschnitten wird und was stehen bleibt."), True),
    ]
    for folder, message, seen in post:
        date = imaplib.Time2Internaldate(email.utils.parsedate_to_datetime(message["Date"]).timestamp())
        ok, answer = imap.append(folder, r"(\Seen)" if seen else "()", date, message.as_bytes())
        assert ok == "OK", answer
    imap.logout()
    count(account)


def count(account):
    imap = login(account)
    for folder in existing(imap):
        ok, number = imap.select(folder, readonly=True)
        if ok == "OK" and number[0] != b"0":
            subjects = [
                email.message_from_bytes(part[1])["Subject"]
                for part in imap.fetch("1:*", "(BODY.PEEK[HEADER.FIELDS (SUBJECT)])")[1]
                if isinstance(part, tuple)
            ]
            print(account, folder, number[0].decode(), [str(email.header.make_header(email.header.decode_header(s or ""))) for s in subjects])
    imap.logout()


if __name__ == "__main__":
    import email.header

    names = [a for a in sys.argv[1:] if a != "--count"] or ["assistent-a3@localhost"]
    for name in names:
        (count if "--count" in sys.argv else deliver)(name)
