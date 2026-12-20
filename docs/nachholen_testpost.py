#!/usr/bin/env python3
"""Testpost für den iOS-Rundgang `nachholen` (#11675) im GreenMail-Container.

    docs/nachholen_testpost.py [konto …]      Vorgabe: ios-nachholen@localhost

Je Konto 650 Mails im Posteingang, jede ein eigenes Gespräch, „Nummer 650“ die
neueste. Der erste Abgleich holt davon 200, bis „Nummer 451“. Jede
fünfzigste hat einen Anhang. Leert vorher nur
die genannten Konten. GreenMail legt ein Konto beim ersten Empfang an; Passwort
ist dann die Adresse.
"""

import imaplib
import smtplib
import sys

from sortierung_testpost import ABSENDER, JETZT, mail


def einliefern(konto):
    with smtplib.SMTP("127.0.0.1", 3025) as smtp:
        smtp.send_message(mail("Anlage <anlage@sortierung.example>", konto, "Konto anlegen", JETZT))
    imap = imaplib.IMAP4("127.0.0.1", 3143)
    imap.login(konto, konto)
    imap.select("INBOX")
    imap.store("1:*", "+FLAGS", r"(\Deleted)")
    imap.expunge()
    for nr in range(1, 651):
        zeit = JETZT - (651 - nr) * 5 * 3600
        m = mail(ABSENDER[nr % len(ABSENDER)], konto, f"Nummer {nr:03}", zeit)
        if nr % 50 == 0:
            m.add_attachment(b"%PDF-1.4\n", maintype="application", subtype="pdf", filename=f"Beleg {nr}.pdf")
        flaggen = "" if nr % 9 == 0 else r"\Seen"
        ok, antwort = imap.append("INBOX", f"({flaggen})", imaplib.Time2Internaldate(zeit), m.as_bytes())
        assert ok == "OK", antwort
    print(konto, imap.select("INBOX")[1][0].decode())
    imap.logout()


if __name__ == "__main__":
    for konto in sys.argv[1:] or ["ios-nachholen@localhost"]:
        einliefern(konto)
