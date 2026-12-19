#!/bin/bash
# Baut RustyMail.app und ein .dmg zum Weitergeben — auf einem Mac, aus der
# Wurzel des Repos:
#
#     apps/desktop/macos/paket.sh
#
# Ergebnis unter target/macos/: RustyMail.app und RustyMail-<Fassung>.dmg.
#
# Braucht nur Rust (rustup) und die Command Line Tools von Apple, kein Xcode:
# Die Metal-Shader übersetzt GPUI auf dem Mac beim Start (siehe
# apps/desktop/Cargo.toml, `runtime_shaders`).
#
# Signiert wird AD HOC (`codesign -s -`). Das kostet nichts und genügt, damit
# die App auf Apple Silicon überhaupt startet. Gatekeeper kennt den Absender
# damit aber nicht: Wer das .dmg aus dem Netz lädt, muss die App einmal über
# Systemeinstellungen → Datenschutz & Sicherheit → „Trotzdem öffnen“
# freigeben (docs/mac-installieren.md). Ohne diesen Schritt ginge es nur mit
# einer „Developer ID Application“ und Notarisierung — das braucht ein
# bezahltes Apple-Entwicklerkonto.
#
# Schalter (Umgebung):
#   UNIVERSAL=1  auch für Intel-Macs (x86_64) bauen und beides zusammenlegen.
#                Braucht `rustup target add x86_64-apple-darwin`.
#   PRUEFBAU=1   mit `--features test-support` (glaubt selbst signierten
#                Zertifikaten — nur für den Testserver). Eigener Name und
#                eigene Kennung, damit er nie mit dem echten Paket verwechselt
#                wird und seine Zugangsdaten getrennt im Schlüsselbund liegen.
set -euo pipefail

cd "$(dirname "$0")/../../.."
wurzel=$(pwd)

if [[ "$(uname -s)" != Darwin ]]; then
    echo "paket.sh läuft nur auf macOS." >&2
    exit 1
fi

# Ab macOS 11 (Big Sur): die erste Fassung für Apple Silicon. Ausdrücklich
# gesetzt, damit nicht die Fassung des Bau-Rechners in das Programm gerät.
export MACOSX_DEPLOYMENT_TARGET=11.0

fassung=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
merkmale=()
name=RustyMail
kennung=de.rustymail.desktop
if [[ "${PRUEFBAU:-0}" == 1 ]]; then
    merkmale=(--features test-support)
    name="RustyMail Pruefbau"
    kennung=de.rustymail.desktop.pruefbau
fi

ziele=(aarch64-apple-darwin)
if [[ "${UNIVERSAL:-0}" == 1 ]]; then
    ziele+=(x86_64-apple-darwin)
fi

programme=()
for ziel in "${ziele[@]}"; do
    cargo build --release -p rustymail-desktop --target "$ziel" ${merkmale[@]+"${merkmale[@]}"}
    programme+=("target/$ziel/release/rustymail")
done

ausgabe="$wurzel/target/macos"
app="$ausgabe/$name.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

if [[ ${#programme[@]} -gt 1 ]]; then
    lipo -create -output "$app/Contents/MacOS/rustymail" "${programme[@]}"
else
    cp "${programme[0]}" "$app/Contents/MacOS/rustymail"
fi

sed -e "s/@NAME@/$name/g" \
    -e "s/@KENNUNG@/$kennung/g" \
    -e "s/@FASSUNG@/$fassung/g" \
    -e "s/@MINDEST@/$MACOSX_DEPLOYMENT_TARGET/g" \
    apps/desktop/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" >/dev/null

# Ad hoc, ohne Zeitstempel (der bräuchte Apples Server und eine Identität).
codesign --force --sign - --timestamp=none --identifier "$kennung" "$app"
codesign --verify --strict "$app"

# Das .dmg: die App und ein Verweis auf /Programme zum Hineinziehen.
dmg="$ausgabe/$(echo "$name" | tr ' ' '-')-$fassung.dmg"
buehne=$(mktemp -d)
trap 'rm -rf "$buehne"' EXIT
cp -R "$app" "$buehne/"
ln -s /Applications "$buehne/Programme"
rm -f "$dmg"
hdiutil create -quiet -volname "$name" -srcfolder "$buehne" -ov -format UDZO "$dmg"

echo "App:  $app"
echo "DMG:  $dmg ($(du -h "$dmg" | cut -f1))"
echo "Arch: $(lipo -archs "$app/Contents/MacOS/rustymail")"
