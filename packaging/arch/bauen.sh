#!/usr/bin/env bash
# Baut das Arch-Paket `rustymail` (ohne KI) aus einem Commit und prüft es (#11733).
#
#   packaging/arch/bauen.sh [commit]        # Vorgabe: HEAD
#
# - Quelle ist `git archive <commit>`, nicht der Arbeitsbaum: Ungespeichertes
#   und ein lokales target/ kommen nicht ins Paket. Auch das PKGBUILD stammt
#   aus dem Commit.
# - Gebaut wird in einem frischen rootless-Podman-Container
#   `archlinux:base-devel` (makepkg, namcap). Geprüft wird in einem zweiten,
#   frischen `archlinux:base`: `pacman -U`, Unterbefehle ohne Display, und
#   dass weder podman, runsc, polkit noch nanohive mitkommen.
# - Ablage: packaging/arch/bau/<commit>/ (nicht im Repo). Nichts landet in
#   /tmp; TMPDIR zeigt im Container auf die Ablage.
#   Mit RUSTYMAIL_ABLAGE=<ordner> lässt sie sich verlegen.
#
# Braucht auf dem Rechner nur git und podman, kein sudo.
set -euo pipefail

skripte=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$skripte" rev-parse --show-toplevel)
commit=$(git -C "$repo" rev-parse --verify "${1:-HEAD}^{commit}")
kurz=${commit:0:12}
ablage_basis=${RUSTYMAIL_ABLAGE:-$repo/packaging/arch/bau}
ablage=$ablage_basis/$kurz
bild_bau=docker.io/library/archlinux:base-devel
bild_pruef=docker.io/library/archlinux:base

# Nur Downloads (crates), keine Bauergebnisse: Ein zweiter Lauf lädt nicht
# alles neu, baut aber trotzdem von vorn.
cargo_home=$ablage_basis/cargo-home

rm -rf "$ablage"
mkdir -p "$ablage"/{arbeit,pakete,protokoll,tmp} "$cargo_home"

git -C "$repo" archive --format=tar --prefix=rustymail/ "$commit" \
  >"$ablage/arbeit/rustymail-src.tar"
git -C "$repo" show "$commit:packaging/arch/rustymail/PKGBUILD" \
  >"$ablage/arbeit/PKGBUILD"
echo "$commit" >"$ablage/COMMIT"

echo "== Commit $commit, Ablage $ablage"
for bild in "$bild_bau" "$bild_pruef"; do podman pull -q "$bild" >/dev/null; done
podman image inspect --format '{{.RepoDigests}}' "$bild_bau" "$bild_pruef" \
  | tee "$ablage/protokoll/bilder.txt"

# --- 1. Bauen ---------------------------------------------------------------
# keep-id: Die eigene UID ist im Container dieselbe, also gehören alle
# Dateien in der Ablage danach dir und lassen sich ohne `podman unshare`
# löschen. root im Container installiert nur die Pakete; makepkg läuft als
# du (makepkg verweigert root).
podman run --rm --userns=keep-id --user root \
  -e BAU_UID="$(id -u)" -e BAU_GID="$(id -g)" \
  -v "$skripte:/skripte:ro" -v "$ablage:/ablage" -v "$cargo_home:/cargo-home" \
  "$bild_bau" bash /skripte/im-container-bauen.sh

paket=$(ls "$ablage"/pakete/rustymail-[0-9]*.pkg.tar.zst)

# Das fertige (gestrippte) Binary im Paket noch einmal: kein test-support.
mkdir -p "$ablage/tmp/inhalt"
tar -C "$ablage/tmp/inhalt" -xf "$paket" usr/bin/rustymail
if grep -aq AlleszulasserPruefer "$ablage/tmp/inhalt/usr/bin/rustymail"; then
  echo "FEHLER: Das Paket enthält einen Testbau (test-support)." >&2
  exit 1
fi
echo "Paket ohne test-support: AlleszulasserPruefer kommt im Binary nicht vor." \
  | tee "$ablage/protokoll/test-support.txt"

# --- 2. Prüfen in einem frischen Container ----------------------------------
podman run --rm -v "$skripte:/skripte:ro" -v "$ablage/pakete:/pakete:ro" \
  "$bild_pruef" bash /skripte/im-container-pruefen.sh 2>&1 \
  | tee "$ablage/protokoll/pruefen.log"

echo "== Fertig: $paket"
