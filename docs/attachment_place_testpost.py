#!/usr/bin/env python3
"""A conversation whose mails each carry two attachments (#12060).

    docs/attachment_place_testpost.py [account …]    default: anhangort@localhost

For the setting "attachments above or below the mail" on iOS and Android. One
HTML mail (shown in the original) and an answer in plain text, both unread, so
both open at once. Everything is invented. Empties the inbox of the named
accounts on the GreenMail of this machine first; the password is the address.
"""

import email.utils
import imaplib
import smtplib
import sys
import time
from email.message import EmailMessage
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from parity_testpost import pdf  # noqa: E402

SUBJECT = "Unterlagen Gartenhaus"
HTML = """<html><body style="font-family:sans-serif">
<p>Guten Tag,</p><p>anbei die Unterlagen zum Gartenhaus: das Angebot und der Lageplan.</p>
<p>Viele Grüße<br>Jana Albrecht</p></body></html>"""


def mail(account, sender, hours_ago, text, html, files, answers=None):
    m = EmailMessage()
    m["From"], m["To"] = sender, f"Test <{account}>"
    m["Subject"] = SUBJECT if answers is None else f"Re: {SUBJECT}"
    m["Date"] = email.utils.formatdate(time.time() - hours_ago * 3600, localtime=True)
    m["Message-ID"] = email.utils.make_msgid(domain="beispiel.example")
    if answers is not None:
        m["In-Reply-To"] = m["References"] = answers["Message-ID"]
    m.set_content(text)
    if html:
        m.add_alternative(html, subtype="html")
    for name in files:
        m.add_attachment(pdf(name), maintype="application", subtype="pdf", filename=f"{name}.pdf")
    return m


def deliver(account):
    first = mail(account, "Jana Albrecht <jana@beispiel.example>", 3, "Anbei die Unterlagen.", HTML,
                 ["Angebot", "Lageplan"])
    second = mail(account, "Max Berg <max@beispiel.example>", 1,
                  "Hallo zusammen, hier noch Statik und Zeitplan.", None, ["Statik", "Zeitplan"], first)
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
    for name in sys.argv[1:] or ["anhangort@localhost"]:
        deliver(name)
