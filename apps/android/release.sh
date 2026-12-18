#!/bin/sh
# Baut das Release VERSION (MAJOR.MINOR.PATCH) der Android-App, prüft es und
# zeigt, was veröffentlicht würde. Erst --veroeffentlichen legt das Release
# samt Tag android-vVERSION bei GitHub an; installierte Apps bieten es dann an.
#
#   ./release.sh 0.2.0                      Trockenlauf
#   ./release.sh 0.2.0 --veroeffentlichen   dasselbe, dann veröffentlichen
#
# Der Upload-Schlüssel liegt nur hier (docs/MOBIL.md, „Release signieren“),
# deshalb läuft das lokal und nicht in GitHub Actions.
set -eu
hier=$(cd "$(dirname "$0")" && pwd)
repo=bastianhenneberg/rustymail
# Das Zertifikat der installierten App. Ein anders signiertes APK nimmt
# Android nicht als Aktualisierung an.
zertifikat=a9ceb893832158891a649854790f8b1557ced22a0b771d88be02dfb3176b50d8

ende() {
    echo "release.sh: $*" >&2
    exit 1
}

version=""
veroeffentlichen=false
for argument in "$@"; do
    case $argument in
        --veroeffentlichen) veroeffentlichen=true ;;
        -*) ende "unbekannter Schalter $argument" ;;
        *)
            [ -z "$version" ] || ende "nur eine Version"
            version=$argument
            ;;
    esac
done
[ -n "$version" ] || ende "Aufruf: release.sh VERSION [--veroeffentlichen]"
# Dieselbe Form, die die App liest (Fassung.kt).
zahl='(0|[1-9][0-9]{0,8})'
printf '%s\n' "$version" | grep -Eqx "$zahl\.$zahl\.$zahl" || ende "„$version“ ist nicht MAJOR.MINOR.PATCH"

# --- Vor dem Bau: Passt der Stand zu einem neuen Release? ---
cd "$hier"
tag="android-v$version"
commit=$(git rev-parse HEAD)
[ -z "$(git status --porcelain)" ] || ende "Der Arbeitsbaum hat Änderungen, die in keinem Commit stehen"
[ "$(gh api "repos/$repo" --jq .permissions.push)" = true ] || ende "gh darf in $repo nicht schreiben"

# Maßgeblich sind die Tags bei GitHub, nicht die zufällig hier vorhandenen.
tags=$(git ls-remote --tags --refs "https://github.com/$repo.git" 'android-v*') || ende "GitHub nicht erreichbar"
letztes=$(printf '%s\n' "$tags" | sed -n 's|.*refs/tags/android-v||p' | sort -V | tail -1)
if [ -n "$letztes" ]; then
    [ "$letztes" != "$version" ] || ende "$tag gibt es schon"
    [ "$(printf '%s\n%s\n' "$letztes" "$version" | sort -V | tail -1)" = "$version" ] ||
        ende "$version ist älter als das letzte Release $letztes"
    git rev-parse -q --verify "refs/tags/android-v$letztes" >/dev/null ||
        ende "Tag android-v$letztes fehlt hier: git fetch --tags"
    # versionCode ist die Zahl der Commits. Nur auf einem Nachfahren ist er sicher höher.
    git merge-base --is-ancestor "android-v$letztes" HEAD || ende "HEAD enthält android-v$letztes nicht"
    [ "$(git rev-list --count "android-v$letztes..HEAD")" -gt 0 ] || ende "kein neuer Commit seit android-v$letztes"
fi

# --- Bauen, mit allen Prüfungen ---
# Gradle liest das als -PrustymailVersion (app/build.gradle.kts).
export ORG_GRADLE_PROJECT_rustymailVersion="$version"
"$hier/build.sh"
[ "$(git rev-parse HEAD)" = "$commit" ] && [ -z "$(git status --porcelain)" ] ||
    ende "Der Stand hat sich während des Baus geändert"

# --- Das APK selbst fragen, nicht dem Bau glauben ---
ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
TOOLS=${TOOLS:-$HOME/.local/share/android-tools}
[ -d "$TOOLS/jdk21" ] && export JAVA_HOME="$TOOLS/jdk21"
werkzeuge=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
gebaut="$hier/app/build/outputs/apk/release/app-release.apk"
[ -f "$gebaut" ] || ende "kein signiertes APK: Fehlt der Upload-Schlüssel?"
code=$(git rev-list --count HEAD)
kennung=$("$werkzeuge/aapt2" dump badging "$gebaut" | sed -n 1p)
case $kennung in
    "package: name='de.rustymail.app' versionCode='$code' versionName='$version' "*) ;;
    *) ende "Das APK ist nicht $version ($code): $kennung" ;;
esac
unterschrift=$("$werkzeuge/apksigner" verify --print-certs "$gebaut") || ende "Die Signatur ist ungültig"
# „Signer #1 certificate …“ oder „V3 Signer: certificate …“, je nach build-tools.
gefunden=$(printf '%s\n' "$unterschrift" | sed -n -E 's/^.*Signer.* certificate SHA-256 digest: //p' | sort -u)
[ "$gefunden" = "$zertifikat" ] || ende "Falsches Zertifikat: ${gefunden:-keines}"

ablage="$hier/app/build/release"
rm -rf "$ablage"
mkdir -p "$ablage"
# Der Name ist fest: Die App baut daraus die Adresse (Fassung.kt).
apk="$ablage/rustymail-android.apk"
cp "$gebaut" "$apk"
notizen="$ablage/notizen.md"
{
    if [ -n "$letztes" ]; then
        echo "Änderungen seit $letztes:"
        echo
        # Nur, was in die Android-App eingeht; reine Desktop- und iOS-Commits nicht.
        git log --no-merges --format='- %s (%h)' "android-v$letztes..HEAD" -- \
            "$hier" "$hier/../../bindings" "$hier/../../crates" "$hier/../../Cargo.lock"
    else
        echo "Erstes Release. Ab dieser Version meldet die App neue Versionen selbst."
    fi
    echo
    echo "Zertifikat (SHA-256): \`$zertifikat\`"
} >"$notizen"

echo
echo "Version:     $version (versionCode $code), bisher: ${letztes:-keine}"
echo "Commit:      $commit"
echo "Zertifikat:  $gefunden"
echo "APK:         $apk ($(stat -c %s "$apk") Bytes)"
echo "SHA-256:     $(sha256sum "$apk" | cut -d' ' -f1)"
echo "Tag:         $tag"
echo "Notizen:"
sed 's/^/    /' "$notizen"
echo

if gh api "repos/$repo/commits/$commit" --silent 2>/dev/null; then
    oben=true
else
    oben=false
    echo "Achtung: Der Commit ist noch nicht bei GitHub. Vor dem Veröffentlichen pushen."
fi
if [ "$veroeffentlichen" = false ]; then
    echo "Trockenlauf: nichts veröffentlicht. Mit --veroeffentlichen liefe:"
    echo "    gh release create $tag $apk --repo $repo --target $commit --title 'RustyMail $version für Android' --notes-file $notizen"
    exit 0
fi
[ "$oben" = true ] || ende "nicht veröffentlicht"

# gh lädt das APK in einen Entwurf und veröffentlicht erst dann; GitHub legt
# dabei das Tag an. So gibt es nie ein Tag ohne Release oder ein Release ohne APK.
gh release create "$tag" "$apk" --repo "$repo" --target "$commit" \
    --title "RustyMail $version für Android" --notes-file "$notizen"
# Die Adresse, die der Knopf in der App öffnet.
curl -fsSIL -o /dev/null "https://github.com/$repo/releases/download/$tag/rustymail-android.apk" ||
    ende "veröffentlicht, aber das APK ist unter seiner Adresse nicht abrufbar"
echo "Veröffentlicht: https://github.com/$repo/releases/tag/$tag"
