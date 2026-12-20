#!/usr/bin/env python3
"""Steht beim iOS-Rundgang `nachholen` (#11675) zwischen App und GreenMail.

    docs/nachholen_vermittler.py [--ziel localhost:3993] [--bilder ORDNER]

Läuft auf dem Mac: IMAPS auf 4993 mit einem eben selbst ausgestellten
Zertifikat (nur der Testbau nimmt es), dahinter GreenMail. Der Rundgang stellt
über http://localhost:4792/<wort> ein, wie es den Suchen des Nachholens ergeht
(`UID SEARCH UID a:b`, so fragt nur das Nachholen):

    durch     unverändert weiter
    halten    zurückhalten, bis ein anderes Wort kommt
    nein      mit NO ablehnen
    weg       gar kein Server: alle Verbindungen zu, keine neue

`bild/<name>` legt mit `simctl io` ein Bild des Simulators nach --bilder.
"""

import argparse
import asyncio
import os
import re
import ssl
import subprocess
import tempfile

SUCHE = re.compile(rb"(\S+) UID SEARCH UID \d", re.IGNORECASE)


class Vermittler:
    def __init__(self, ziel, bilder):
        self.host, port = ziel.rsplit(":", 1)
        self.port = int(port)
        self.bilder = bilder
        self.art = "durch"
        self.geaendert = asyncio.Condition()
        self.offen = set()

    async def umstellen(self, art):
        async with self.geaendert:
            self.art = art
            self.geaendert.notify_all()
        if art == "weg":
            for schreiber in list(self.offen):
                schreiber.close()

    async def verbinden(self, app_liest, app_schreibt):
        if self.art == "weg":
            app_schreibt.close()
            return
        ungeprueft = ssl.create_default_context()
        ungeprueft.check_hostname = False
        ungeprueft.verify_mode = ssl.CERT_NONE
        paar = {app_schreibt}
        self.offen.add(app_schreibt)
        try:
            liest, schreibt = await asyncio.open_connection(self.host, self.port, ssl=ungeprueft, limit=2**24)
            paar.add(schreibt)
            self.offen.add(schreibt)
            wege = [
                asyncio.ensure_future(self.hin(app_liest, schreibt, app_schreibt)),
                asyncio.ensure_future(self.zurueck(liest, app_schreibt)),
            ]
            _, rest = await asyncio.wait(wege, return_when=asyncio.FIRST_COMPLETED)
            for weg in rest:
                weg.cancel()
            await asyncio.gather(*wege, return_exceptions=True)
        except OSError as fehler:
            print("Verbindung:", fehler, flush=True)
        finally:
            for schreiber in paar:
                self.offen.discard(schreiber)
                schreiber.close()

    async def hin(self, liest, schreibt, zur_app):
        while True:
            zeile = await liest.readline()
            if not zeile:
                return
            suche = SUCHE.match(zeile)
            if suche:
                print(self.art, zeile.decode().strip(), flush=True)
                async with self.geaendert:
                    await self.geaendert.wait_for(lambda: self.art != "halten")
                if self.art == "nein":
                    zur_app.write(suche.group(1) + b" NO Der Testserver mag gerade nicht\r\n")
                    await zur_app.drain()
                    continue
            schreibt.write(zeile)
            await schreibt.drain()

    async def zurueck(self, liest, schreibt):
        while True:
            stueck = await liest.read(65536)
            if not stueck:
                return
            schreibt.write(stueck)
            await schreibt.drain()

    async def steuern(self, liest, schreibt):
        wort = (await liest.readline()).split()[1].decode().strip("/")
        while (await liest.readline()).strip():
            pass
        ergebnis = "200 OK"
        if wort in ("durch", "halten", "nein", "weg"):
            await self.umstellen(wort)
        elif re.fullmatch(r"bild/[\w-]+", wort) and self.bilder:
            datei = os.path.join(self.bilder, wort[5:] + ".png")
            befehl = ["xcrun", "simctl", "io", "booted", "screenshot", datei]
            lauf = await asyncio.create_subprocess_exec(*befehl, stderr=asyncio.subprocess.DEVNULL)
            if await lauf.wait():
                ergebnis = "500 Kein Bild"
        else:
            ergebnis = "404 Unbekannt"
        print(wort, ergebnis, flush=True)
        kopf = f"HTTP/1.1 {ergebnis}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
        schreibt.write(kopf.encode())
        await schreibt.drain()
        schreibt.close()


def zertifikat():
    zusammen = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    with tempfile.TemporaryDirectory() as ordner:
        schluessel, schein = os.path.join(ordner, "k.pem"), os.path.join(ordner, "z.pem")
        # Mit Erweiterung: Sonst stellt das LibreSSL des Mac ein Zertifikat der
        # Version 1 aus, und rustls nimmt nur Version 3.
        vorgabe = os.path.join(ordner, "vorgabe.cnf")
        with open(vorgabe, "w") as datei:
            datei.write("[req]\ndistinguished_name=n\nx509_extensions=e\n[n]\n[e]\nsubjectAltName=DNS:localhost\n")
        befehl = "openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=localhost -config".split()
        subprocess.run(befehl + [vorgabe, "-keyout", schluessel, "-out", schein], check=True, stderr=subprocess.DEVNULL)
        zusammen.load_cert_chain(schein, schluessel)
    return zusammen


async def main():
    p = argparse.ArgumentParser()
    p.add_argument("--ziel", default="localhost:3993")
    p.add_argument("--port", type=int, default=4993)
    p.add_argument("--bilder")
    wahl = p.parse_args()
    if wahl.bilder:
        os.makedirs(wahl.bilder, exist_ok=True)
    v = Vermittler(wahl.ziel, wahl.bilder)
    await asyncio.start_server(v.verbinden, "localhost", wahl.port, ssl=zertifikat(), limit=2**24)
    await asyncio.start_server(v.steuern, "localhost", 4792)
    print("bereit", flush=True)
    await asyncio.Event().wait()


if __name__ == "__main__":
    asyncio.run(main())
