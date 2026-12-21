#!/usr/bin/env bash
# Übernehmen von Gerät zu Gerät gegen einen echten Mailserver mit METADATA:
# ein eigener Dovecot, dessen Zertifikat nur dieser Lauf kennt. Dauert gut drei
# Minuten, weil ein Test die echte Wartezeit abwartet.
#
#   apps/kanal/scripts/gegen-dovecot.sh [<Teil eines Testnamens>]
#
# CONTAINER_ENGINE ist docker, wenn nichts anderes dasteht.
set -euo pipefail
cd "$(dirname "$0")/.."
engine=${CONTAINER_ENGINE:-docker}
name=rustymail-kanal-dovecot-$$

# Vor SSL_CERT_FILE, damit cargo noch holen kann, was fehlt.
cargo test --locked -q -p rustymail-kanal --test uebernahme_gegen_dovecot --no-run

ort=$(mktemp -d)
ende() {
  "$engine" rm -f "$name" >/dev/null 2>&1 || true
  rm -rf "$ort"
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
# Jeder Test hat sein eigenes Postfach und zwei Geräte: Die Vorgabe von zehn
# Verbindungen je Benutzer reicht, die je Adresse nicht unbedingt.
cat >"$ort/rustymail.conf" <<'CONF'
mail_max_userip_connections = 100
protocol imap {
  imap_metadata = yes
}
CONF
chmod 755 "$ort"
# Der Server im Container ist ein anderer Benutzer. Der Schlüssel ist wertlos.
chmod 644 "$ort"/*

"$engine" run -d --name "$name" --memory 1g -p 127.0.0.1::31993 -p 127.0.0.1::9090 \
  -e 'USER_PASSWORD={PLAIN}geheim' \
  -v "$ort/server.pem:/etc/dovecot/ssl/tls.crt:ro" \
  -v "$ort/server.key:/etc/dovecot/ssl/tls.key:ro" \
  -v "$ort/rustymail.conf:/etc/dovecot/conf.d/rustymail.conf:ro" \
  dovecot/dovecot:latest >/dev/null
DOVECOT_IMAPS=$("$engine" port "$name" 31993 | head -1 | sed 's/.*://')
export DOVECOT_IMAPS SSL_CERT_FILE=$ort/ca.pem

bereit=
for _ in $(seq 60); do
  if openssl s_client -connect "localhost:$DOVECOT_IMAPS" -CAfile "$ort/ca.pem" </dev/null 2>/dev/null |
    grep -q 'Verify return code: 0'; then bereit=ja; break; fi
  sleep 0.5
done
[ "$bereit" ] || { echo "Dovecot startet nicht" >&2; "$engine" logs "$name" 2>&1 | tail -20 >&2; exit 1; }

cargo test --locked -q -p rustymail-kanal --test uebernahme_gegen_dovecot -- \
  --ignored --nocapture ${1:+"$1"}

echo "IMAP-Befehle in diesem Lauf:"
zahlen=$("$engine" port "$name" 9090 | head -1)
curl -s --cacert "$ort/ca.pem" "https://localhost:${zahlen##*:}/metrics" |
  sed -n 's/^dovecot_imap_command_total{cmd_name="\([^"]*\)",tagged_reply_state="\([^"]*\)"} /  \1 \2 /p' | sort
