#!/usr/bin/env bash
# Lässt den gebauten Dienst gegen nanohives eigenen Prüfstand laufen
# (`nanohive channel test`), mit einem eigenen GreenMail, dessen Zertifikat nur
# dieser Lauf kennt. Fasst weder ein laufendes nanohive noch das gemeinsame
# `rustymail-greenmail` an.
#
#   apps/kanal/scripts/gegen-greenmail.sh [<nanohive>]
#
# CONTAINER_ENGINE ist docker, wenn nichts anderes dasteht.
set -euo pipefail

nanohive=$(command -v "${1:-nanohive}")
cd "$(dirname "$0")/.."
engine=${CONTAINER_ENGINE:-docker}
name=rustymail-kanal-test-$$

# Vor SSL_CERT_FILE, damit cargo noch holen kann, was fehlt.
RUSTYMAIL_KANAL=$(cargo build --locked -p rustymail-kanal --message-format=json 2>/dev/null |
  sed -n 's/.*"executable":"\([^"]*rustymail-kanal\)".*/\1/p' | tail -1)
[ -x "$RUSTYMAIL_KANAL" ] || { echo "rustymail-kanal ist nicht gebaut" >&2; exit 1; }
export RUSTYMAIL_KANAL
cargo test --locked -q -p rustymail-kanal --test gegen_greenmail --no-run

ort=$(mktemp -d)
ende() {
  local ausgang=$?
  "$engine" rm -f "$name" >/dev/null 2>&1 || true
  if [ "$ausgang" = 0 ]; then rm -rf "$ort"; else echo "Was dalag: $ort" >&2; fi
}
trap ende EXIT

openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=rustymail-kanal Test" \
  -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" \
  -keyout "$ort/ca.key" -out "$ort/ca.pem" 2>/dev/null
openssl req -newkey rsa:2048 -nodes -subj "/CN=localhost" \
  -keyout "$ort/server.key" -out "$ort/server.csr" 2>/dev/null
openssl x509 -req -in "$ort/server.csr" -CA "$ort/ca.pem" -CAkey "$ort/ca.key" -days 2 \
  -extfile <(printf 'subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\nauthorityKeyIdentifier=keyid\n') \
  -out "$ort/server.pem" 2>/dev/null
openssl pkcs12 -export -in "$ort/server.pem" -inkey "$ort/server.key" \
  -passout pass:changeit -out "$ort/greenmail.p12"
# Der Server im Container ist ein anderer Benutzer. Der Schlüssel ist wertlos.
chmod 755 "$ort"
chmod 644 "$ort/greenmail.p12"

"$engine" run -d --name "$name" --memory 1g -p 127.0.0.1::3025 -p 127.0.0.1::3993 \
  -v "$ort/greenmail.p12:/home/greenmail/greenmail.p12:ro" \
  -e "GREENMAIL_OPTS=-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 -Dgreenmail.auth.disabled -Dgreenmail.tls.keystore.file=/home/greenmail/greenmail.p12 -Dgreenmail.tls.keystore.password=changeit" \
  greenmail/standalone:2.1.2 >/dev/null
port() { "$engine" port "$name" "$1" | head -1 | sed 's/.*://'; }
GREENMAIL_SMTP=$(port 3025)
GREENMAIL_IMAPS=$(port 3993)
export GREENMAIL_SMTP GREENMAIL_IMAPS SSL_CERT_FILE=$ort/ca.pem

bereit=
for _ in $(seq 120); do
  if openssl s_client -connect "127.0.0.1:$GREENMAIL_IMAPS" -CAfile "$ort/ca.pem" </dev/null 2>/dev/null |
    grep -q 'Verify return code: 0'; then bereit=ja; break; fi
  sleep 0.5
done
[ "$bereit" ] || { echo "GreenMail startet nicht" >&2; exit 1; }

# Mehrere Mails mit Pause dazwischen, gegen das gespielte nanohive.
cargo test --locked -q -p rustymail-kanal --test gegen_greenmail -- --ignored --nocapture

"$nanohive" channel test channel.toml --source tests/kit/quelle --patience 60 \
  --directory "$ort/kit" -- "$PWD/tests/kit/adapter"
