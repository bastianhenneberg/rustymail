#!/usr/bin/env python3
"""Testpost für den iOS-Rundgang `sortierung` (#11672) im GreenMail-Container.

    docs/sortierung_testpost.py [konto …]      Vorgabe: ios-sortierung@localhost

Je Konto 240 Mails im Posteingang, jede ein eigenes Gespräch, „Auftrag 240“ die
neueste. Das sind mehr, als der erste Abgleich holt (200): Das älteste auf dem
Gerät ist „Auftrag 41“. Dazu „Projekte“ mit drei gelesenen Mails für das leere
Ergebnis. Leert vorher nur die genannten Konten. GreenMail legt ein Konto beim
ersten Empfang an; Passwort ist dann die Adresse.
"""

import email.utils
import imaplib
import smtplib
import sys
import time
from email.message import EmailMessage

JETZT = time.time()
ABSENDER = [
    "Zoe Winter <zoe@winter.example>",
    "Paul Neumann <paul@neumann.example>",
    "Änne Brandt <aenne@brandt.example>",
    "Stadtwerke Moorbach <post@stadtwerke.example>",
    "Anna Albers <anna@albers.example>",
    "Özlem Kaya <oezlem@kaya.example>",
    "Deniz Ünal <deniz@uenal.example>",
]


def mail(von, an, betreff, zeit):
    m = EmailMessage()
    m["From"], m["To"], m["Subject"] = von, an, betreff
    m["Date"] = email.utils.formatdate(zeit)
    m["Message-ID"] = email.utils.make_msgid(domain="sortierung.example")
    m.set_content(f"Guten Tag,\n\nes geht um {betreff}.\n")
    return m


def einliefern(konto):
    with smtplib.SMTP("127.0.0.1", 3025) as smtp:
        smtp.send_message(mail("Anlage <anlage@sortierung.example>", konto, "Konto anlegen", JETZT))
    imap = imaplib.IMAP4("127.0.0.1", 3143)
    imap.login(konto, konto)
    for ordner in ("INBOX", "Projekte"):
        if ordner != "INBOX":
            imap.create(ordner)
        imap.select(ordner)
        imap.store("1:*", "+FLAGS", r"(\Deleted)")
        imap.expunge()
    post = [("INBOX", nr, nr % 9 != 0, nr % 31 == 0) for nr in range(1, 241)]
    post += [("Projekte", nr, True, False) for nr in range(301, 304)]
    for ordner, nr, gelesen, markiert in post:
        zeit = JETZT - (304 - nr) * 5 * 3600
        flaggen = " ".join([r"\Seen"] * gelesen + [r"\Flagged"] * markiert)
        m = mail(ABSENDER[nr % len(ABSENDER)], konto, f"Auftrag {nr}", zeit)
        ok, antwort = imap.append(ordner, f"({flaggen})", imaplib.Time2Internaldate(zeit), m.as_bytes())
        assert ok == "OK", antwort
    for ordner in ("INBOX", "Projekte"):
        print(konto, ordner, imap.select(ordner)[1][0].decode())
    imap.logout()


if __name__ == "__main__":
    for konto in sys.argv[1:] or ["ios-sortierung@localhost"]:
        einliefern(konto)
