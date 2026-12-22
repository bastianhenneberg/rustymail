#!/usr/bin/env bash
# Läuft in einem frischen archlinux:base, aufgerufen von bauen.sh.
# Installiert /pakete/rustymail-[0-9]*.pkg.tar.zst und prüft, dass die App läuft
# und nichts von der KI mitkommt. Exit 0 nur, wenn alles stimmt.
set -euo pipefail

pacman -Syu --noconfirm >/dev/null
echo "== pacman -U"
pacman -U --noconfirm /pakete/rustymail-[0-9]*.pkg.tar.zst 2>&1 | tail -n 3
set +e

fehler=0
# Ein Unterbefehl, der ohne Display läuft, mit dem erwarteten Exit-Code.
erwarte() {
  local soll=$1; shift
  echo "\$ $*"
  "$@"
  local ist=$?
  echo "exit=$ist (erwartet $soll)"
  [ "$ist" -eq "$soll" ] || fehler=1
}
echo "== Unterbefehle ohne Display"
erwarte 2 rustymail konto-einrichten
erwarte 2 rustymail nanohive-trennen zu-viel
erwarte 1 rustymail konto-einrichten /gibt/es/nicht.toml
echo "== ldd /usr/bin/rustymail"
ldd /usr/bin/rustymail
ldd /usr/bin/rustymail | grep -q 'not found' && { echo "FEHLT: Bibliothek"; fehler=1; }

echo "== pacman -Qi rustymail"
pacman -Qi rustymail

echo "== Was NICHT da sein darf"
for p in podman runsc gvisor polkit nanohive nanohive-mail rustymail-ki crun netavark passt; do
  if pacman -Qq "$p" >/dev/null 2>&1; then echo "DA: Paket $p"; fehler=1
  else echo "fehlt: Paket $p"; fi
done
for d in /usr/bin/podman /usr/bin/runsc /usr/bin/nanohive /usr/bin/pkexec \
         /etc/polkit-1 /usr/share/polkit-1; do
  if [ -e "$d" ]; then echo "DA: $d"; fehler=1; else echo "fehlt: $d"; fi
done
if getent group nanohive-app >/dev/null; then echo "DA: Gruppe nanohive-app"; fehler=1
else echo "fehlt: Gruppe nanohive-app"; fi

# pactree kommt aus pacman-contrib. Erst nach den Prüfungen oben
# installiert, damit es sie nicht verfälscht.
pacman -S --noconfirm --needed pacman-contrib >/dev/null
echo "== pactree -u rustymail (alle Abhängigkeiten, flach)"
pactree -u rustymail | sort >/pactree.txt
cat /pactree.txt
if grep -Exq 'podman|runsc|gvisor|polkit|nanohive.*|crun|netavark|passt' /pactree.txt; then
  echo "DA: verbotene Abhängigkeit im Baum"; fehler=1
else
  echo "Im Abhängigkeitsbaum: kein podman, runsc, polkit, nanohive."
fi
echo "== pactree -r rustymail (wer hängt an rustymail)"
pactree -r rustymail

echo "pruef-exit=$fehler"
exit "$fehler"
