#!/usr/bin/env python3
"""A conversation of two unread mails, the first from a very long address (#2057).

    docs/sender_address_testpost.py [account …]    default: absender@localhost

Everything is invented. Empties the inbox of the named accounts on the GreenMail
of this machine first; the password is the address.
"""

import email.utils
import imaplib
import smtplib
import sys
import time
from email.message import EmailMessage

SUBJECT = "Abschlag Januar"
LONG = "rechnungen.und.mahnungen.kundenservice@abrechnung.stadtwerke-musterhausen.example"


def mail(account, sender, hours_ago, text, answers=None):
    m = EmailMessage()
    m["From"], m["To"] = sender, f"Test <{account}>"
    m["Subject"] = SUBJECT if answers is None else f"Re: {SUBJECT}"
    m["Date"] = email.utils.formatdate(time.time() - hours_ago * 3600, localtime=True)
    m["Message-ID"] = email.utils.make_msgid(domain="beispiel.example")
    if answers is not None:
        m["In-Reply-To"] = m["References"] = answers["Message-ID"]
    m.set_content(text)
    return m


def deliver(account):
    first = mail(account, f"Stadtwerke Musterhausen <{LONG}>", 3,
                 "Guten Tag,\n\nder Abschlag für Januar beträgt 84 Euro.\n\nIhre Stadtwerke")
    second = mail(account, "Jana Albrecht <jana@beispiel.example>", 1,
                  "Hallo,\n\nden Abschlag habe ich eingetragen.\n\nJana", first)
    # Only SMTP makes GreenMail create the account.
    with smtplib.SMTP("127.0.0.1", 3025) as smtp:
        smtp.sendmail("probe@beispiel.example", [account], b"Subject: account\r\n\r\n")
    imap = imaplib.IMAP4("127.0.0.1", 3143)
    imap.login(account, account)
    imap.select("INBOX")
    imap.store("1:*", "+FLAGS", "\\Deleted")
    imap.expunge()
    for m in (first, second):
        date = imaplib.Time2Internaldate(email.utils.parsedate_to_datetime(m["Date"]).timestamp())
        ok, answer = imap.append("INBOX", "()", date, m.as_bytes())
        assert ok == "OK", answer
    print(account, "INBOX", imap.select("INBOX")[1][0].decode())
    imap.logout()


if __name__ == "__main__":
    for name in sys.argv[1:] or ["absender@localhost"]:
        deliver(name)
