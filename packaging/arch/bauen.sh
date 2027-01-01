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
# - Die Wabe liegt dem Paket bei (/usr/lib/rustymail/wabe): das Programm der
#   Fassung, die Cargo.toml pinnt, gebaut mit dem Bauskript der Wabe selbst.
#   Das liefert aus demselben Commit überall dieselben Bytes; so haben alle
#   Pakete, die sie beilegen, dieselbe. Es braucht docker. Ohne docker, oder um
#   woanders zu bauen (`bau release <wabe-baum> wabe`), das fertige Archiv
#   nennen: RUSTYMAIL_WABE_ARCHIV=…/wabe-<commit>.tar.zst (daneben .sha256).
# - Ablage: packaging/arch/bau/<commit>/ (nicht im Repo). Nichts landet in
#   /tmp; TMPDIR zeigt im Container auf die Ablage.
#   Mit RUSTYMAIL_ABLAGE=<ordner> lässt sie sich verlegen.
#
# Braucht auf dem Rechner git und podman (und docker, siehe oben), kein sudo.
# cargo läuft mit 4 Aufträgen; RUSTYMAIL_JOBS ändert das.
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

# --- 0. Die Wabe zum Beilegen ------------------------------------------------
# Woher und welche: eine Stelle, die Cargo.toml des gebauten Commits.
wabe_zeile=$(git -C "$repo" show "$commit:Cargo.toml" | grep '^wabe-core = ')
wabe_quelle=$(sed -n 's/.*git = "\([^"]*\)".*/\1/p' <<<"$wabe_zeile")
wabe_commit=$(sed -n 's/.*rev = "\([0-9a-f]\{40\}\)".*/\1/p' <<<"$wabe_zeile")
[ -n "$wabe_quelle" ] && [ -n "$wabe_commit" ] || {
  echo "FEHLER: Cargo.toml pinnt wabe-core nicht auf einen Commit." >&2; exit 1; }
wabe_baum=$ablage/tmp/wabe
git init -q "$wabe_baum"
git -C "$wabe_baum" fetch -q --depth 1 "$wabe_quelle" "$wabe_commit"
git -C "$wabe_baum" checkout -q FETCH_HEAD
wabe_archiv=${RUSTYMAIL_WABE_ARCHIV:-}
if [ -z "$wabe_archiv" ]; then
  wabe_cache=$ablage_basis/wabe-cache
  mkdir -p "$wabe_cache/cargo"
  printf '[build]\njobs = %s\n' "${RUSTYMAIL_JOBS:-4}" >"$wabe_cache/cargo/config.toml"
  RELEASE_CACHE=$wabe_cache "$wabe_baum/deploy/build-release.sh" wabe
  wabe_archiv=$wabe_baum/dist/wabe-${wabe_commit:0:12}.tar.zst
fi
[ "$(basename "$wabe_archiv")" = "wabe-${wabe_commit:0:12}.tar.zst" ] || {
  echo "FEHLER: $wabe_archiv ist nicht aus ${wabe_commit:0:12}, das Cargo.toml pinnt." >&2; exit 1; }
(cd "$(dirname "$wabe_archiv")" && sha256sum --quiet -c "$(basename "$wabe_archiv").sha256")
beilage=$ablage/tmp/beilage/wabe
mkdir -p "$beilage"
tar -C "$beilage" --strip-components=1 -xf "$wabe_archiv" "wabe-${wabe_commit:0:12}/wabe"
(cd "$beilage" && sha256sum wabe >wabe.sha256)
cp "$wabe_baum/packaging/install.sh" "$beilage/install.sh"
tar -C "$ablage/tmp/beilage" -cf "$ablage/arbeit/wabe-beilage.tar" wabe
echo "Wabe $wabe_commit: $(cat "$beilage/wabe.sha256")" | tee "$ablage/protokoll/wabe.txt"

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
  -e CARGO_BUILD_JOBS="${RUSTYMAIL_JOBS:-4}" \
  -v "$skripte:/skripte:ro" -v "$ablage:/ablage" -v "$cargo_home:/cargo-home" \
  "$bild_bau" bash /skripte/im-container-bauen.sh

paket=$(ls "$ablage"/pakete/rustymail-[0-9]*.pkg.tar.zst)

# Das fertige (gestrippte) Binary im Paket noch einmal: kein test-support.
mkdir -p "$ablage/tmp/inhalt"
tar -C "$ablage/tmp/inhalt" -xf "$paket" usr/bin/rustymail
if grep -aq AcceptAnyVerifier "$ablage/tmp/inhalt/usr/bin/rustymail"; then
  echo "FEHLER: Das Paket enthält einen Testbau (test-support)." >&2
  exit 1
fi
echo "Paket ohne test-support: AcceptAnyVerifier kommt im Binary nicht vor." \
  | tee "$ablage/protokoll/test-support.txt"

# Die Beilage im Paket ist Byte für Byte die gebaute (makepkg strippt sonst mit).
tar -C "$ablage/tmp/inhalt" -xf "$paket" usr/lib/rustymail/wabe
cmp "$beilage/wabe" "$ablage/tmp/inhalt/usr/lib/rustymail/wabe/wabe"
echo "Die beigelegte Wabe ist unverändert."

# --- 2. Prüfen in einem frischen Container ----------------------------------
podman run --rm -v "$skripte:/skripte:ro" -v "$ablage/pakete:/pakete:ro" \
  "$bild_pruef" bash /skripte/im-container-pruefen.sh 2>&1 \
  | tee "$ablage/protokoll/pruefen.log"

echo "== Fertig: $paket"
