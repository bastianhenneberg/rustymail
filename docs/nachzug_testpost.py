#!/usr/bin/env python3
"""Testpost für den iOS-Rundgang `nachzug` (#11653) im GreenMail-Container.

    docs/nachzug_testpost.py [konto …]      Vorgabe: ios-nachzug@localhost

Je Konto: ein Gespräch aus acht Mails mit eigenen Antworten in „Sent“,
zitiertem Verlauf und wiederholter Signatur, eine GitHub-artige HTML-Mail,
eine mit fester Breite und gesperrtem Bild, Entwürfe mit und ohne Empfänger.
Leert vorher nur die genannten Konten. GreenMail legt ein Konto beim ersten
Empfang an; Passwort ist dann die Adresse.
"""

import email.utils
import imaplib
import smtplib
import sys
import time
from email.message import EmailMessage

JETZT = time.time()
TAG = 86400

JANA = "Jana Albrecht <jana.albrecht@gartenbau.example>"
KAI = "Kai Brandt <kai.brandt@gartenbau.example>"
SIGNATUR = {
    JANA: "Jana Albrecht<br>Projektleitung<br>Gartenbau Albrecht GmbH<br>Tel. 0123 456-10",
    KAI: "Kai Brandt<br>Bauleitung<br>Gartenbau Albrecht GmbH<br>Tel. 0123 456-22",
}

GITHUB = """<!DOCTYPE html><html><head><meta charset="utf-8"><style>
body{font-family:-apple-system,"Segoe UI",Helvetica,Arial,sans-serif;font-size:14px;line-height:1.5;color:#24292e;margin:0;background:#fff}
</style></head><body>
<table align="center" width="100%"><tr><td align="center"><table width="720" align="center" style="max-width:768px"><tr><td align="center" style="padding:16px">
<h2 style="font-size:24px;font-weight:400;margin:16px 0">[gartenbau/wetterdienst] Lauf fehlgeschlagen: Prüfung - main</h2>
<table width="100%" style="border:1px solid #e1e4e8;border-radius:6px"><tr><td align="center" style="padding:24px">
<h3 style="font-size:20px;font-weight:600;margin:0 0 16px">Prüfung: ein Auftrag ist gescheitert</h3>
<table><tr><td style="background:#1f883d;border-radius:6px;padding:12px 24px"><a href="https://github.example/lauf/1" style="color:#fff;text-decoration:none">Lauf ansehen</a></td></tr></table>
</td></tr></table>
<table width="100%" style="margin-top:16px;border:1px solid #e1e4e8;border-radius:6px">
<tr><td width="40" style="padding:12px;color:#cf222e;font-size:20px">&#10007;</td><td style="padding:12px 0"><b>Prüfung / Tests</b><br><span style="color:#586069">Gescheitert nach 3 Minuten und 12 Sekunden</span></td></tr>
<tr><td width="40" style="padding:12px;color:#1a7f37;font-size:20px">&#10003;</td><td style="padding:12px 0"><b>Prüfung / Format</b><br><span style="color:#586069">Bestanden in 41 Sekunden</span></td></tr></table>
<pre style="text-align:left;background:#f6f8fa;padding:16px">error[E0308]: mismatched types in wetterdienst/src/vorhersage/niederschlag.rs line 128 column 17 expected u32</pre>
<p style="color:#6a737d;font-size:12px">Du bekommst diese Mail, weil du das Projekt beobachtest.</p>
</td></tr></table></td></tr></table></body></html>"""

NEWSLETTER = """<html><body style="margin:0;background:#eef3ea"><table width="640" align="center" cellpadding="24" style="background:#fff">
<tr><td style="background:#2e5d34;color:#fff;font-size:26px">Stauden im Winter</td></tr>
<tr><td><img src="https://bilder.example/stauden.jpg" width="592" height="180" alt="Stauden"><p style="font-size:16px">Was jetzt zurückgeschnitten wird und was stehen bleibt.</p></td></tr>
</table></body></html>"""


def mail(von, an, betreff, vor_tagen, html=None, text="", kennung=None, auf=None, kette=()):
    m = EmailMessage()
    m["From"] = von
    if an:
        m["To"] = an
    m["Subject"] = betreff
    m["Date"] = email.utils.formatdate(JETZT - vor_tagen * TAG)
    m["Message-ID"] = kennung or email.utils.make_msgid(domain="nachzug.example")
    if auf:
        m["In-Reply-To"] = auf
        m["References"] = " ".join(kette)
    m.set_content(text or "Siehe HTML.")
    if html:
        m.add_alternative(html, subtype="html")
    return m


def gespraech(ich):
    """(Ordner, Mail, gelesen): acht Mails, die beiden letzten antworten auf die sechste."""
    teile = [
        (JANA, None, "Guten Tag, anbei unser Angebot für die Terrasse am Nordhang. Die Platten kommen aus dem Steinbruch bei Solnhofen und wären ab Februar lieferbar."),
        (ich, 0, "Danke für das Angebot. Können wir die Stufen zum Garten gleich mitmachen lassen? Dann müsste der Bagger nur einmal anfahren."),
        (JANA, 1, "Das geht gern. Für die Stufen rechnen wir mit zwei zusätzlichen Arbeitstagen, das Material nehmen wir aus derselben Lieferung."),
        (KAI, 2, "Ich habe mir den Hang gestern angesehen. Der Untergrund ist fester als gedacht, eine Stützmauer brauchen wir nicht."),
        (JANA, 3, "Dann fällt die Position für die Mauer weg und das Angebot wird rund achtzehnhundert Euro günstiger."),
        (ich, 4, "Sehr gut, so machen wir es. Passt Ihnen ein Beginn in der zweiten Februarwoche?"),
        (KAI, 5, "Von mir aus passt die zweite Februarwoche, sofern der Boden nicht gefroren ist."),
        (JANA, 5, "Die zweite Februarwoche ist eingetragen. Die Auftragsbestätigung schicke ich Ihnen am Montag."),
    ]
    fertig, zitate, kennungen = [], [], []
    for nr, (von, auf, text) in enumerate(teile):
        tage = 9 - nr
        kennung = f"<terrasse-{nr}-{int(JETZT)}@nachzug.example>"
        zitat = ""
        if auf is not None:
            wer = email.utils.parseaddr(teile[auf][0])
            wann = time.strftime("%d.%m.%Y um %H:%M", time.localtime(JETZT - (9 - auf) * TAG))
            zitat = (f'<div class="gmail_quote"><div class="gmail_attr">Am {wann} schrieb {wer[0]} &lt;{wer[1]}&gt;:<br></div>'
                     f'<blockquote class="gmail_quote" style="margin:0 0 0 .8ex;border-left:1px solid #ccc;padding-left:1ex">{zitate[auf]}</blockquote></div>')
        eigen = f"<p>{text}</p>"
        if von in SIGNATUR:
            eigen += f"<p>Mit freundlichen Grüßen</p><p>{SIGNATUR[von]}</p>"
        zitate.append(eigen + zitat)
        m = mail(von, JANA if von == ich else ich, ("" if auf is None else "Re: ") + "Terrasse am Nordhang", tage,
                 html=f"<html><body>{eigen}{zitat}</body></html>", text=text, kennung=kennung,
                 auf=None if auf is None else kennungen[auf], kette=list(kennungen))
        kennungen.append(kennung)
        fertig.append(("Sent" if von == ich else "INBOX", m, nr < 7))
    return fertig


def einliefern(konto):
    with smtplib.SMTP("127.0.0.1", 3025) as smtp:
        smtp.send_message(mail("Anlage <anlage@nachzug.example>", konto, "Konto anlegen", 30))
    imap = imaplib.IMAP4("127.0.0.1", 3143)
    imap.login(konto, konto)
    for ordner in ("INBOX", "Sent", "Drafts"):
        if ordner != "INBOX":
            imap.create(ordner)
        imap.select(ordner)
        imap.store("1:*", "+FLAGS", r"(\Deleted)")
        imap.expunge()
    ich = f"Bastian Test <{konto}>"
    post = gespraech(ich) + [
        ("INBOX", mail("GitHub <notifications@github.example>", ich, "[gartenbau/wetterdienst] Lauf fehlgeschlagen: Prüfung - main", 0.1, GITHUB, "Lauf fehlgeschlagen"), False),
        ("INBOX", mail("Staudengärtnerei Moor <post@stauden.example>", ich, "Stauden im Winter", 1.2, NEWSLETTER, "Stauden im Winter"), True),
        ("INBOX", mail("Lena Sommer <lena@sommer.example>", ich, "Fotos vom Sommerfest", 0.5, text="Hallo, die Fotos sind fertig. Soll ich sie dir schicken?"), False),
        ("INBOX", mail("buchhaltung@stadtwerke.example", ich, "Ihre Abrechnung 2026", 3.5, text="Guten Tag, Ihre Jahresabrechnung liegt im Kundenbereich."), True),
        ("INBOX", mail("Öztürk, Çınar <cinar@ozturk.example>".replace("Öztürk, Çınar", "Çınar Öztürk"), ich, "Schlüsselübergabe", 5, text="Passt Freitag um zehn?"), True),
        ("Sent", mail(ich, "Lena Sommer <lena@sommer.example>", "Einladung zum Sommerfest", 12, text="Kommst du auch?"), True),
        ("Sent", mail(ich, f"Max Moor <max@moor.example>, {KAI}", "Termin im Januar", 14, text="Passt euch der zwölfte Januar?"), True),
        ("Drafts", mail(ich, "Eva Klein <eva@klein.example>", "Rückfrage zur Rechnung", 0.3, text="Hallo Eva, eine Frage zur"), True),
        ("Drafts", mail(ich, None, "Noch ohne Empfänger", 0.4, text="Notiz"), True),
    ]
    for ordner, m, gelesen in post:
        flaggen = " ".join([r"\Seen"] * gelesen + [r"\Draft"] * (ordner == "Drafts"))
        datum = imaplib.Time2Internaldate(email.utils.parsedate_to_datetime(m["Date"]).timestamp())
        ok, antwort = imap.append(ordner, f"({flaggen})", datum, m.as_bytes())
        assert ok == "OK", antwort
    for ordner in ("INBOX", "Sent", "Drafts"):
        print(konto, ordner, imap.select(ordner)[1][0].decode())
    imap.logout()


if __name__ == "__main__":
    for konto in sys.argv[1:] or ["ios-nachzug@localhost"]:
        einliefern(konto)
