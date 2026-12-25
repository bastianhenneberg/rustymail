#!/usr/bin/env python3
"""An Ollama that is none, for tours of the assistant (#11774, A3).

    docs/assistant_fake_ollama.py [port]      default: 11999, on 127.0.0.1

Answers every action with a fixed text, so pictures do not depend on a model:
a reply with a spelling mistake and two gaps, the same with two dates once it is
revised, its correction, a shorter wording, a folder for customers and none for the rest. The model
„kaputt:401“ refuses every request with status 401. Writes one line per
request to stdout: action and size, never the text.
"""

import json
import re
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

REPLY = [
    "Hallo Frau Albrecht,",
    "vielen Dank für das Angebot. Der Preis past gut, ich komme am [Datum] um [Uhrzeit] vorbei.",
    "Viele Grüße",
]
REVISED = [
    REPLY[0],
    "vielen Dank für das Angebot. Der Preis past gut, passt Ihnen [Termin 1] oder [Termin 2]?",
    REPLY[2],
]
SUMMARY = (
    "Jana Albrecht bietet das Gartenhaus für 4.200 Euro an, Aufbau inbegriffen. "
    "Sie wartet auf einen Termin für die Besichtigung."
)
NO_FOLDER = "(keiner passt)"


def lines(user):
    """The own text: the JSON list between the markers."""
    return json.loads(re.search(r"<<<TEXT-[^>]*>>>\s*(\[.*\])\s*<<<ENDE-TEXT", user, re.S).group(1))


def answer(body):
    system, user = body["messages"][0]["content"], body["messages"][1]["content"]
    ((field, shape),) = body["format"]["properties"].items()
    if "enum" in shape:
        fits = [name for name in shape["enum"] if "Albrecht" in name and "Gartenhaus" in user]
        return field, (fits or [NO_FOLDER])[0]
    if "genau ein Eintrag je Zeile" in shape["description"]:
        if "Rechtschreibung" in system:
            return field, [line.replace("past gut", "passt gut") for line in lines(user)]
        return field, [
            line.replace("vielen Dank für das Angebot. Der Preis pas", "danke, der Preis pas").replace(
                "ich komme am", "bis"
            ).replace(" vorbei", "")
            for line in lines(user)
        ]
    if shape["type"] == "array":
        return field, REVISED if "<<<ENTWURF-" in user else REPLY
    return field, SUMMARY


class Fake(BaseHTTPRequestHandler):
    def do_GET(self):
        self.reply(200, {"models": [{"name": "beispiel:1b"}, {"name": "kaputt:401"}]})

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if body["model"] == "kaputt:401":
            print("refused with 401", flush=True)
            self.reply(401, {"error": "unauthorized"})
            return
        field, value = answer(body)
        print(f"{field}: {len(body['messages'][1]['content'])} characters in", flush=True)
        # Long enough to see that something is running.
        time.sleep(5 if field == "antwort" else 2)
        content = json.dumps({field: value}, ensure_ascii=False)
        self.reply(200, {"message": {"role": "assistant", "content": content}, "done_reason": "stop"})

    def reply(self, status, value):
        data = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 11999
    ThreadingHTTPServer(("127.0.0.1", port), Fake).serve_forever()
