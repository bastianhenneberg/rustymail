#!/usr/bin/env bash
# Läuft in einem frischen archlinux:base, aufgerufen von bauen.sh.
# Installiert /pakete/rustymail-[0-9]*.pkg.tar.zst und prüft, dass die App läuft
# nichts von der KI mitkommt und die Wabe beiliegt, ohne eingerichtet zu sein.
# Exit 0 nur, wenn alles stimmt.
set -euo pipefail

pacman -Syu --noconfirm >/dev/null
# Was polkit und Gruppen angeht, VOR der Installation festhalten: Das
# Basis-Image bringt über systemd schon /usr/share/polkit-1 mit.
stand() { { find /etc/polkit-1 /usr/share/polkit-1 2>/dev/null || true; } | sort; cut -d: -f1 /etc/group | sort; }
stand >/stand-vorher.txt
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
erwarte 2 rustymail konto-passwort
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
for d in /usr/bin/podman /usr/bin/runsc /usr/bin/nanohive /usr/bin/pkexec; do
  if [ -e "$d" ]; then echo "DA: $d"; fehler=1; else echo "fehlt: $d"; fi
done
if getent group nanohive-app >/dev/null; then echo "DA: Gruppe nanohive-app"; fehler=1
else echo "fehlt: Gruppe nanohive-app"; fi
echo "== polkit-Dateien und Gruppen: vorher/nachher pacman -U"
stand >/stand-nachher.txt
# Nur coreutils: archlinux:base hat kein diff.
neu=$(comm -13 /stand-vorher.txt /stand-nachher.txt)
weg=$(comm -23 /stand-vorher.txt /stand-nachher.txt)
[ -n "$neu" ] && printf 'neu: %s\n' $neu
[ -n "$weg" ] && printf 'weg: %s\n' $weg
if [ -z "$neu$weg" ]; then
  echo "unverändert ($(wc -l </stand-nachher.txt) Einträge): keine polkit-Regel, keine neue Gruppe"
else
  echo "DA: pacman -U hat polkit-Dateien oder Gruppen angelegt"; fehler=1
fi
echo "== Die Wabe liegt bei, mehr nicht"
beilage=/usr/lib/rustymail/wabe
(cd "$beilage" && sha256sum -c wabe.sha256) || { echo "FALSCH: Prüfsumme der Wabe"; fehler=1; }
[ -x "$beilage/install.sh" ] || { echo "FEHLT: install.sh, ausführbar"; fehler=1; }
"$beilage/wabe" version --json || { echo "FEHLT: Die Wabe startet nicht"; fehler=1; }
if command -v wabe >/dev/null; then echo "DA: wabe im PATH"; fehler=1; else echo "fehlt: wabe im PATH"; fi
echo "== Dateien des Pakets außerhalb von bin/applications/icons/licenses und der Wabe"
pacman -Qlq rustymail | grep -Ev '^/usr/(bin|share/applications|share/icons|share/licenses/rustymail)(/|$)|^/usr/(share/|share/licenses/)?$' \
  | grep -Evx '/usr/lib/(rustymail/(wabe/(wabe|wabe\.sha256|install\.sh)?)?)?' \
  && { echo "DA: unerwartete Dateien"; fehler=1; } || echo "keine"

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
