"""Hilfen für anhaengen-gegen-server.sh: Ist ein IMAP-Server bereit, und die
Einrichtung eines frischen Stalwart über seine eigene Schnittstelle.

Nach dem Vorbild von nanohive-mail tests/stalwart.py.

beginnen <port>: beendet die Ersteinrichtung und gibt die Anmeldung des
Verwalters aus.
gruss <port>: gelingt, sobald auf dem Port ein IMAP-Server über TLS grüßt —
für alle drei Server, nicht nur Stalwart.
fuellen <port> <anmeldung> <verzeichnis> <benutzer> <geheimnis>: hinterlegt
server.pem und server.key aus dem Verzeichnis und legt den Benutzer an.
"""

import base64
import json
import socket
import ssl
import pathlib
import sys
import time
import urllib.request

VERWALTER = "admin:nur-fuer-tests-7f3a"


def rufen(port, anmeldung, methode, argumente):
    koerper = {
        "using": ["urn:ietf:params:jmap:core", "urn:stalwart:jmap"],
        "methodCalls": [[methode, argumente, "a"]],
    }
    kopf = {
        "Content-Type": "application/json",
        "Authorization": "Basic " + base64.b64encode(anmeldung.encode()).decode(),
    }
    url = f"http://127.0.0.1:{port}/jmap/"
    for _ in range(120):
        try:
            anfrage = urllib.request.Request(url, json.dumps(koerper).encode(), kopf)
            with urllib.request.urlopen(anfrage, timeout=10) as antwort:
                gesagt = json.load(antwort)["methodResponses"][0][1]
            break
        except OSError:
            time.sleep(0.5)
    else:
        raise SystemExit("Stalwart antwortet nicht")
    for falsch in ("notCreated", "notUpdated", "type"):
        if gesagt.get(falsch):
            raise SystemExit(f"Stalwart lehnt {methode} ab: {gesagt}")
    return gesagt


def beginnen(port):
    einrichtung = {
        "defaultHostname": "mx.example.org",
        "defaultDomain": "example.org",
        "requestTlsCertificate": False,
        "generateDkimKeys": False,
    }
    gesagt = rufen(port, VERWALTER, "x:Bootstrap/set", {"update": {"singleton": einrichtung}})
    verwalter = gesagt["updated"]["singleton"]
    print(f"{verwalter['username']}:{verwalter['secret']}")


def fuellen(port, anmeldung, verzeichnis, benutzer, geheimnis):
    lesen = lambda name: (pathlib.Path(verzeichnis) / name).read_text()
    zertifikat = {
        "certificate": {"@type": "Text", "value": lesen("server.pem")},
        "privateKey": {"@type": "Text", "secret": lesen("server.key")},
    }
    rufen(port, anmeldung, "x:Certificate/set", {"create": {"z": zertifikat}})
    domain = rufen(port, anmeldung, "x:Domain/get", {"ids": None})["list"][0]["id"]
    konto = {
        "@type": "User",
        "name": benutzer,
        "domainId": domain,
        "credentials": {"0": {"@type": "Password", "secret": geheimnis}},
    }
    rufen(port, anmeldung, "x:Account/set", {"create": {"k": konto}})


def gruss(port):
    # Das Zertifikat ist eines nur für diesen Lauf; geprüft wird hier nur, ob
    # der Server schon antwortet.
    kontext = ssl._create_unverified_context()
    with socket.create_connection(("127.0.0.1", int(port)), timeout=3) as roh:
        with kontext.wrap_socket(roh, server_hostname="localhost") as verbindung:
            verbindung.settimeout(3)
            if not verbindung.recv(200).startswith(b"* OK"):
                raise SystemExit(1)


{"beginnen": beginnen, "fuellen": fuellen, "gruss": gruss}[sys.argv[1]](*sys.argv[2:])
