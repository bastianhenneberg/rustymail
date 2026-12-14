#!/usr/bin/env python3
"""Ein nachgeahmter Anmeldedienst, um die Browser-Anmeldung ohne
Registrierung durchzuspielen. Das Postfach dahinter ist GreenMail.

    python3 docs/oauth_testanbieter.py 4790 <benutzer> <passwort>

    RUSTYMAIL_TEST_OAUTH=http://127.0.0.1:4790 \\
    RUSTYMAIL_TEST_OAUTH_BENUTZER=<benutzer> \\
      cargo run -p rustymail-desktop --features test-support

„Mit Google anmelden" landet dann hier. GreenMail nimmt als XOAUTH2-Token das
Passwort des Nutzers, also gibt der Dienst genau das als Zugriffstoken aus.

Liegt unter dem Pfad aus RUSTYMAIL_TEST_WIDERRUFEN eine Datei, scheitert jede
Erneuerung mit `invalid_grant`. Nur die Standardbibliothek.
"""

import base64
import hashlib
import html
import json
import os
import secrets
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, urlencode, urlparse

PORT, BENUTZER, PASSWORT = int(sys.argv[1]), sys.argv[2], sys.argv[3]
WIDERRUFEN = os.environ.get("RUSTYMAIL_TEST_WIDERRUFEN", "")
# Kurz setzen, um das Erneuern zu sehen.
GILT = int(os.environ.get("RUSTYMAIL_TEST_GILT", "3600"))
codes = {}


def b64(daten):
    return base64.urlsafe_b64encode(daten).rstrip(b"=").decode()


class Dienst(BaseHTTPRequestHandler):
    def antworten(self, status, typ, koerper, **kopf):
        koerper = koerper.encode()
        self.send_response(status)
        self.send_header("content-type", typ)
        self.send_header("content-length", str(len(koerper)))
        for name, wert in kopf.items():
            self.send_header(name, wert)
        self.end_headers()
        self.wfile.write(koerper)

    def do_GET(self):
        ziel = urlparse(self.path)
        frage = {name: werte[0] for name, werte in parse_qs(ziel.query).items()}
        if ziel.path == "/anmelden":
            # Die Seite mit den zwei Knöpfen; ein echter Anbieter fragt hier
            # nach Passwort und Zustimmung.
            ja = html.escape("/ja?" + ziel.query)
            nein = html.escape(
                frage["redirect_uri"]
                + "/?"
                + urlencode({"error": "access_denied", "state": frage["state"]})
            )
            self.antworten(
                200,
                "text/html; charset=utf-8",
                f'<h1>Testanbieter</h1><a href="{ja}">Zustimmen</a> '
                f'<a href="{nein}">Ablehnen</a>',
            )
        elif ziel.path == "/ja":
            code = secrets.token_urlsafe(16)
            codes[code] = frage
            zurueck = urlencode({"code": code, "state": frage["state"]})
            self.antworten(302, "text/plain", "", Location=f"{frage['redirect_uri']}/?{zurueck}")
        else:
            self.antworten(404, "text/plain", "")

    def do_POST(self):
        laenge = int(self.headers["content-length"])
        felder = {n: w[0] for n, w in parse_qs(self.rfile.read(laenge).decode()).items()}
        antwort = {"access_token": PASSWORT, "expires_in": GILT}
        if felder["grant_type"] == "authorization_code":
            begonnen = codes.pop(felder["code"], None)
            geprueft = b64(hashlib.sha256(felder["code_verifier"].encode()).digest())
            if (
                not begonnen
                or geprueft != begonnen["code_challenge"]
                or felder["redirect_uri"] != begonnen["redirect_uri"]
            ):
                return self.json(400, {"error": "invalid_grant"})
            angaben = {"aud": felder["client_id"], "email": f"{BENUTZER}@localhost"}
            antwort["id_token"] = f"e30.{b64(json.dumps(angaben).encode())}.x"
            antwort["refresh_token"] = secrets.token_urlsafe(16)
            antwort["scope"] = begonnen["scope"]
        elif WIDERRUFEN and os.path.exists(WIDERRUFEN):
            return self.json(400, {"error": "invalid_grant"})
        self.json(200, antwort)

    def json(self, status, inhalt):
        self.antworten(status, "application/json", json.dumps(inhalt))


HTTPServer(("127.0.0.1", PORT), Dienst).serve_forever()
