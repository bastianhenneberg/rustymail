"""Helpers for append-against-server.sh: is an IMAP server ready, and the
setup of a fresh Stalwart through its own API.

Modelled on nanohive-mail tests/stalwart.py.

beginnen <port>: finishes the initial setup and prints the admin's
credentials.
gruss <port>: succeeds as soon as an IMAP server greets over TLS on the port —
for all three servers, not just Stalwart.
fuellen <port> <credentials> <directory> <user> <secret>: stores server.pem
and server.key from the directory and creates the user.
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
    # The certificate is one for this run only; this only checks whether the
    # server answers yet.
    kontext = ssl._create_unverified_context()
    with socket.create_connection(("127.0.0.1", int(port)), timeout=3) as roh:
        with kontext.wrap_socket(roh, server_hostname="localhost") as verbindung:
            verbindung.settimeout(3)
            if not verbindung.recv(200).startswith(b"* OK"):
                raise SystemExit(1)


{"beginnen": beginnen, "fuellen": fuellen, "gruss": gruss}[sys.argv[1]](*sys.argv[2:])
