#!/usr/bin/env python3
"""Test mail for "answered" in the list (#11834), into the GreenMail container.

    docs/answered_testpost.py [account …]      default: beantwortet-liste@localhost

Conversations with and without a reply, side by side: the flag set by another
program, an own reply in "Sent" without the flag, answered and asked again,
only forwarded, unread, with a count, an attachment and a star. All senders and
contents are invented. Empties only the named accounts first; GreenMail creates
an account with the first mail, the password is then the address.
"""

import email.utils
import imaplib
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import nachzug_testpost as base  # noqa: E402
from parity_testpost import pdf  # noqa: E402

# Subject, sender, days ago, flags, text — and what the list has to show.
SINGLE = [
    ("Fotos vom Sommerfest", "Lena Sommer <lena@sommer.example>", 0.1, r"", "open, unread"),
    ("Termin am Donnerstag", "Theo Kranich <theo@kranich.example>", 0.2, r"\Seen \Answered", "answered"),
    ("Angebot für neue Fenster im Obergeschoss und im Treppenhaus",
     "Ingenieurbüro Weidenbrück und Partner <buero@weidenbrueck.example>", 0.4, r"\Seen \Answered \Flagged", "answered"),
    ("Ihre Abrechnung 2026", "Stadtwerke <rechnung@stadtwerke.example>", 0.6, r"\Seen", "open"),
    ("Schlüsselübergabe", "Çınar Öztürk <cinar@ozturk.example>", 1.1, r"\Seen $Forwarded", "open, only forwarded"),
    ("Rückfrage zum Pflanzplan", "Ida Brunner <ida@brunner.example>", 1.3, r"\Answered", "answered, unread"),
]


def deliver(account):
    base.einliefern(account)
    me = f"Bastian Test <{account}>"
    imap = imaplib.IMAP4("127.0.0.1", 3143)
    imap.login(account, account)
    for folder in ("INBOX", "Sent", "Drafts"):
        imap.select(folder)
        imap.store("1:*", "+FLAGS", r"(\Deleted)")
        imap.expunge()

    def put(folder, message, flags):
        date = imaplib.Time2Internaldate(email.utils.parsedate_to_datetime(message["Date"]).timestamp())
        ok, answer = imap.append(folder, f"({flags})", date, message.as_bytes())
        assert ok == "OK", answer

    for subject, sender, days, flags, _ in SINGLE:
        message = base.mail(sender, me, subject, days, text="Guten Tag, eine erfundene Nachricht.")
        if subject.startswith("Angebot"):
            message.add_attachment(pdf("Angebot"), maintype="application", subtype="pdf", filename="Angebot.pdf")
        put("INBOX", message, flags)

    def thread(subject, sender, steps):
        ids = []
        for folder, days in steps:
            own = folder == "Sent"
            message = base.mail(me if own else sender, sender if own else me,
                                ("Re: " if ids else "") + subject, days,
                                text="Danke, so machen wir es." if own else "Guten Tag, passt das so?",
                                auf=ids[-1] if ids else None, kette=ids)
            ids.append(message["Message-ID"])
            put(folder, message, r"\Seen")

    # Answered elsewhere, and that program did not set the flag.
    thread("Terrasse am Nordhang", "Jana Albrecht <jana@gartenbau.example>",
           [("INBOX", 4), ("Sent", 3.5), ("INBOX", 3), ("Sent", 0.8)])
    # Answered, and then came another question: open again.
    thread("Zaun am Hang", "Oskar Feld <oskar@feld.example>", [("INBOX", 5), ("Sent", 4), ("INBOX", 0.9)])
    for number in range(8):
        name = ["Mara Lindner", "Nele Sand", "Jonas Weide"][number % 3]
        message = base.mail(f"{name} <{name.split()[0].lower()}@beispiel.example>", me,
                            f"Anfrage {number + 1:02d}: {['Teichpumpe', 'Obstbäume', 'Kompost', 'Hecke'][number % 4]}",
                            6 + number, text="Guten Tag, eine erfundene Anfrage.")
        put("INBOX", message, r"\Seen \Answered" if number % 2 else r"\Seen")
    for folder in ("INBOX", "Sent"):
        print(account, folder, imap.select(folder)[1][0].decode())
    imap.logout()


if __name__ == "__main__":
    for account in sys.argv[1:] or ["beantwortet-liste@localhost"]:
        deliver(account)
