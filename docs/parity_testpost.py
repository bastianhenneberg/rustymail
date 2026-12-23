#!/usr/bin/env python3
"""Testpost für den iOS-Rundgang `parity` (#11776) im GreenMail-Container.

    docs/parity_testpost.py [konto …]      Vorgabe: ios-abgleich@localhost

Dieselbe Post wie `nachzug_testpost.py` (das Gespräch über mehrere Tage mit
eigenen Antworten und einer ungelesenen, der Newsletter mit fremdem Bild),
dazu eine ungelesene Mail mit einem PDF-Anhang. Leert vorher nur die
genannten Konten; Passwort ist die Adresse.
"""

import email.utils
import imaplib
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import nachzug_testpost as nachzug  # noqa: E402


def pdf(zeile):
    """Eine Seite mit einer Zeile Text, gültig genug für Quick Look."""
    inhalt = f"BT /F1 24 Tf 72 720 Td ({zeile}) Tj ET".encode("latin-1")
    teile = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R "
        b"/Resources << /Font << /F1 5 0 R >> >> >>",
        b"<< /Length %d >>\nstream\n" % len(inhalt) + inhalt + b"\nendstream",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    aus = bytearray(b"%PDF-1.4\n")
    stellen = []
    for nr, teil in enumerate(teile, 1):
        stellen.append(len(aus))
        aus += b"%d 0 obj\n" % nr + teil + b"\nendobj\n"
    xref = len(aus)
    aus += b"xref\n0 %d\n0000000000 65535 f \n" % (len(teile) + 1)
    for stelle in stellen:
        aus += b"%010d 00000 n \n" % stelle
    aus += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(teile) + 1, xref)
    return bytes(aus)


def einliefern(konto):
    nachzug.einliefern(konto)
    ich = f"Bastian Test <{konto}>"
    m = nachzug.mail(nachzug.JANA, ich, "Pflanzplan Nordhang", 0.2,
                     text="Guten Tag, anbei der Pflanzplan für den Nordhang als PDF.")
    m.add_attachment(pdf("Pflanzplan Nordhang"), maintype="application", subtype="pdf",
                     filename="Pflanzplan Nordhang.pdf")
    imap = imaplib.IMAP4("127.0.0.1", 3143)
    imap.login(konto, konto)
    datum = imaplib.Time2Internaldate(email.utils.parsedate_to_datetime(m["Date"]).timestamp())
    ok, antwort = imap.append("INBOX", "()", datum, m.as_bytes())
    assert ok == "OK", antwort
    print(konto, "INBOX", imap.select("INBOX")[1][0].decode())
    imap.logout()


if __name__ == "__main__":
    for konto in sys.argv[1:] or ["ios-abgleich@localhost"]:
        einliefern(konto)
