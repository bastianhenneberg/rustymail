#!/usr/bin/env bash
# Läuft in archlinux:base-devel, aufgerufen von bauen.sh (als root, keep-id).
# Erwartet /ablage/arbeit/{PKGBUILD,rustymail-src.tar,wabe-beilage.tar},
# schreibt Pakete nach
# /ablage/pakete und Protokolle nach /ablage/protokoll.
set -euo pipefail

# Was root hier schreibt (Protokolle), soll danach dir gehören, nicht einer
# Unter-UID, die sich nur mit `podman unshare` löschen lässt.
trap 'chown -R "$BAU_UID:$BAU_GID" /ablage/protokoll' EXIT

pacman -Syu --noconfirm --needed namcap >/dev/null
# Die Abhängigkeiten liest das PKGBUILD selbst, nichts doppelt pflegen.
mapfile -t pakete < <(
  cd /ablage/arbeit
  # shellcheck disable=SC1091
  . ./PKGBUILD
  printf '%s\n' "${depends[@]}" "${makedepends[@]}"
)
pacman -S --noconfirm --needed "${pakete[@]}" >/dev/null
pacman -Q rust namcap | tee /ablage/protokoll/werkzeuge.txt

benutzer=$(getent passwd "$BAU_UID" | cut -d: -f1)
cd /ablage/arbeit
set +e
runuser -u "$benutzer" -- env \
  HOME=/ablage/tmp TMPDIR=/ablage/tmp CARGO_HOME=/cargo-home \
  CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}" \
  PKGDEST=/ablage/pakete SRCDEST=/ablage/arbeit \
  makepkg --noconfirm --cleanbuild 2>&1 | tee /ablage/protokoll/makepkg.log
rc=${PIPESTATUS[0]}
set -e
echo "makepkg-exit=$rc" | tee -a /ablage/protokoll/makepkg.log
[ "$rc" -eq 0 ] || exit "$rc"

paket=$(ls /ablage/pakete/rustymail-[0-9]*.pkg.tar.zst)
{
  echo "== namcap PKGBUILD"
  namcap PKGBUILD
  echo "== namcap -i $(basename "$paket")"
  namcap -i "$paket"
} 2>&1 | tee /ablage/protokoll/namcap.log
pacman -Qlp "$paket" | tee /ablage/protokoll/dateiliste.txt
pacman -Qip "$paket" | tee /ablage/protokoll/paketinfo.txt
