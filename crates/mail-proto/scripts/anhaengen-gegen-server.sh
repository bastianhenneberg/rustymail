#!/usr/bin/env bash
# Ablegen auf einer gehaltenen IMAP-Verbindung (Bug #1963) gegen GreenMail,
# Dovecot und Stalwart, jeder in einem eigenen Container, der nur für diesen
# Lauf lebt. Den gemeinsamen GreenMail fasst das Skript nicht an.
#
#   crates/mail-proto/scripts/anhaengen-gegen-server.sh [greenmail|dovecot|stalwart …]
#
# CONTAINER_ENGINE ist docker, wenn nichts anderes dasteht.
set -euo pipefail
cd "$(dirname "$0")"
skripte=$(pwd)
engine=${CONTAINER_ENGINE:-docker}
name=rustymail-anhaengen-$$
server=("$@")
[ ${#server[@]} -gt 0 ] || server=(greenmail dovecot stalwart)

cargo test --locked -q -p mail-proto --features test-support --test anhaengen_gegen_server --no-run

ort=$(mktemp -d)
ende() {
  for s in greenmail dovecot stalwart; do "$engine" rm -f "$name-$s" >/dev/null 2>&1 || true; done
  rm -rf "$ort"
}
trap ende EXIT

port() { "$engine" port "$1" "$2" | head -1 | sed 's/.*://'; }

warten() {
  for _ in $(seq 120); do
    if python3 -I "$skripte/server.py" gruss "$1" 2>/dev/null; then return 0; fi
    sleep 0.5
  done
  echo "$2 startet nicht" >&2
  "$engine" logs "$name-$2" 2>&1 | tail -20 >&2
  return 1
}

# Ein Schlüssel nur für diesen Lauf, wertlos danach. Geprüft wird das
# Zertifikat nicht (neu_ungeprueft); Dovecot und Stalwart brauchen nur eines.
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=localhost" \
  -addext "subjectAltName=DNS:localhost" \
  -keyout "$ort/server.key" -out "$ort/server.pem" 2>/dev/null
printf 'mail_max_userip_connections = 100\n' >"$ort/rustymail.conf"
chmod 755 "$ort"
chmod 644 "$ort"/*

# Ein roter Server hält die übrigen nicht auf: Erst alle prüfen, dann urteilen.
rot=()
pruefen() {
  echo "== $1"
  RUSTYMAIL_IMAPS=$2 RUSTYMAIL_BENUTZER=$3 RUSTYMAIL_GEHEIMNIS=$4 \
    cargo test --locked -q -p mail-proto --features test-support --test anhaengen_gegen_server -- \
    --ignored --test-threads=1 || rot+=("$1")
}

for s in "${server[@]}"; do
  case $s in
  greenmail)
    "$engine" run -d --name "$name-$s" --memory 1g -p 127.0.0.1::3993 \
      -e GREENMAIL_OPTS='-Dgreenmail.setup.test.all -Dgreenmail.users=anhaengen:geheim@localhost -Dgreenmail.hostname=0.0.0.0' \
      greenmail/standalone:latest >/dev/null
    imaps=$(port "$name-$s" 3993)
    warten "$imaps" "$s"
    pruefen "$s" "$imaps" anhaengen geheim
    ;;
  dovecot)
    "$engine" run -d --name "$name-$s" --memory 1g -p 127.0.0.1::31993 \
      -e 'USER_PASSWORD={PLAIN}geheim' \
      -v "$ort/server.pem:/etc/dovecot/ssl/tls.crt:ro" \
      -v "$ort/server.key:/etc/dovecot/ssl/tls.key:ro" \
      -v "$ort/rustymail.conf:/etc/dovecot/conf.d/rustymail.conf:ro" \
      dovecot/dovecot:latest >/dev/null
    imaps=$(port "$name-$s" 31993)
    warten "$imaps" "$s"
    pruefen "$s" "$imaps" anhaengen geheim
    ;;
  stalwart)
    "$engine" run -d --name "$name-$s" --memory 1g \
      -e STALWART_RECOVERY_ADMIN=admin:nur-fuer-tests-7f3a \
      -p 127.0.0.1::8080 -p 127.0.0.1::993 stalwartlabs/stalwart:latest >/dev/null
    verwalter=$(python3 -I "$skripte/server.py" beginnen "$(port "$name-$s" 8080)")
    "$engine" restart "$name-$s" >/dev/null
    # Stalwart verlangt mindestens acht Zeichen.
    python3 -I "$skripte/server.py" fuellen "$(port "$name-$s" 8080)" "$verwalter" "$ort" \
      anhaengen geheim-geheim
    "$engine" restart "$name-$s" >/dev/null
    imaps=$(port "$name-$s" 993)
    warten "$imaps" "$s"
    pruefen "$s" "$imaps" anhaengen@example.org geheim-geheim
    ;;
  *)
    echo "unbekannter Server: $s" >&2
    exit 2
    ;;
  esac
done

if [ ${#rot[@]} -gt 0 ]; then
  echo "ROT: ${rot[*]}" >&2
  exit 1
fi
echo "GRÜN: ${server[*]}"
