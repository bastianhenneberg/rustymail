#!/bin/sh
# Baut den Rust-Kern für Android, erzeugt seine Kotlin-Bindings, lässt die
# Prüfungen der App laufen und baut die APKs. Argumente: Gradle-Aufgaben
# statt der vorgegebenen.
#
#   ./build.sh                       alle Prüfungen, Debug- und Release-APK
#   ./build.sh assembleDebug         nur das
#   ./build.sh --testserver …        Testbau gegen GreenMail (selbst signiert),
#                                    eigene App-Kennung, nie ein Release
#
# Braucht rustup mit den Android-Zielen, cargo-ndk, das Android-SDK samt NDK
# und ein JDK 21. TOOLS zeigt dorthin, wo sie liegen, wenn nicht im PATH —
# getrennt vom Rust des Systems, das den Desktop baut.
set -eu
hier=$(cd "$(dirname "$0")" && pwd)
wurzel=$(cd "$hier/../.." && pwd)
TOOLS=${TOOLS:-$HOME/.local/share/android-tools}
if [ -d "$TOOLS/cargo" ]; then
    export RUSTUP_HOME="$TOOLS/rustup" CARGO_HOME="$TOOLS/cargo"
    PATH="$TOOLS/cargo/bin:$PATH"
fi
[ -d "$TOOLS/jdk21" ] && export JAVA_HOME="$TOOLS/jdk21"
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}

merkmale=""
testserver=false
if [ "${1:-}" = "--testserver" ]; then
    shift
    # Wie der Desktop mit `--features test-support`: Zertifikate werden nicht
    # geprüft. Nur für GreenMail auf dem eigenen Rechner.
    merkmale="--features test-support"
    testserver=true
fi

gen="$hier/core/build/generated"
# Ein eigenes Zielverzeichnis: Diese Werkzeugkette ist nicht die, die den
# Desktop baut, und ein gemeinsames liesse jede die Arbeit der anderen
# wegwerfen.
export CARGO_TARGET_DIR="$wurzel/target/android"
cd "$wurzel"
# Nie eine .so aus einem früheren Lauf: Bindings und Bibliothek müssen aus
# demselben Stand stammen, sonst scheitert das Laden an den Prüfsummen.
rm -rf "$gen"
# Ohne Symbole: Die Bindings kommen aus dem Debug-Bau unten, das APK braucht sie nicht.
# shellcheck disable=SC2086
CARGO_PROFILE_RELEASE_STRIP=symbols \
    cargo ndk -t arm64-v8a -t x86_64 -o "$gen/jniLibs" build --release -p mail-ffi $merkmale
# Die Bindings liest UniFFI aus einem Debug-Bau für diesen Rechner: Ein
# Release ohne Symbole hat die Metadaten nicht mehr.
# shellcheck disable=SC2086
cargo build -q -p mail-ffi --lib $merkmale
cargo run -q -p mail-ffi --bin uniffi-bindgen -- generate \
    --library "$CARGO_TARGET_DIR/debug/libmail_ffi.so" \
    --language kotlin --out-dir "$gen/uniffi" --no-format

cd "$hier"
# Ohne Argumente: jede Prüfung, dann das Debug- und das geschrumpfte Release-APK.
if [ $# -eq 0 ]; then
    if [ "$testserver" = true ]; then
        set -- assembleDebug
    else
        set -- ktlintCheck detektMain detektTest lintRelease testDebugUnitTest \
            assembleDebug assembleRelease
    fi
fi
./gradlew --quiet -Ptestserver="$testserver" "$@"
ls -la app/build/outputs/apk/*/*.apk
