#!/bin/sh
# Baut den Rust-Kern für den iOS-Simulator, erzeugt seine Swift-Bindings, baut
# die App und lässt ihre Prüfungen laufen. Für echte Geräte baut `ipa` ein
# unsigniertes Paket. Nur auf einem Mac mit Xcode.
#
#   ./build.sh                     Kern, App bauen, Unit-Tests
#   ./build.sh kern                nur Kern und Bindings
#   ./build.sh bauen testen        einzelne Schritte, in dieser Reihenfolge
#   ./build.sh --testserver …      Testbau gegen GreenMail (selbst signiert):
#                                  Kern mit `test-support`, eigene App-Kennung,
#                                  nur Debug. Dazu der Schritt `rundgang`: die
#                                  UI-Tests klicken die App gegen GreenMail
#                                  durch und legen die Bilder nach build/bilder.
#   ./build.sh freigabe            UI-Test ohne `test-support`: GreenMail muss
#                                  mit „UnknownIssuer“ abgelehnt werden.
#   ./build.sh --testserver editor Der Editor-Rundgang (#11456); welche Tests,
#                                  sagt RUSTYMAIL_UITEST (Vorgabe: alle des
#                                  Editors, z. B. EditorRundgang/test3Schmal).
#   ./build.sh --testserver gesendet  Eine eben an sich selbst gesendete Mail
#                                  öffnet sich beim ersten Tipp (#1875).
#   ./build.sh --testserver nachzug   Kreise, Gesprächsstapel, Original und
#                                  Farbschema (#11653). Die Post dazu liefert
#                                  docs/nachzug_testpost.py ein.
#   ./build.sh --testserver sortierung  Filtern und sortieren (#11672). Die Post
#                                  dazu liefert docs/sortierung_testpost.py ein.
#   ./build.sh --testserver nachholen   Ältere Mails nachholen (#11675). Die Post
#                                  dazu liefert docs/nachholen_testpost.py ein,
#                                  auf 4993 steht docs/nachholen_vermittler.py.
#   ./build.sh --testserver parity     Was #11776 nachzieht: Zeitleiste, Zahl,
#                                  Reihenfolge, Bilderfreigabe, Anhänge,
#                                  Auswahl, Mailschrift, Signatur-Art. Die Post
#                                  dazu liefert docs/parity_testpost.py ein.
#   ./build.sh --testserver sprache    Dieselben Bildschirme auf Deutsch oder
#                                  Englisch (RUSTYMAIL_SPRACHE, #11774). Die Post
#                                  liefert docs/parity_testpost.py ios-sprache@localhost.
#   ./build.sh --testserver assistent  The assistant (#11774, A3), German or English.
#                                  Needs docs/assistant_testpost.py ios-assistent@localhost ios-assistent-en@localhost
#                                  and docs/assistant_fake_ollama.py on this Mac.
#   ./build.sh --testserver accountsync  "Jetzt abgleichen" at the account (#11907),
#                                  with docs/account_sync_proxy.py before GreenMail.
#   ./build.sh --testserver listposition  Deleting several leaves the list where it is
#                                  (#11980). The mail comes from
#                                  docs/list_position_testpost.py ios-scrollen@localhost,
#                                  GreenMail is on 14993 (IMAPS) and 14465 (SMTPS).
#   ./build.sh --testserver emptytrash  "Papierkorb leeren" (#12027). The mail
#                                  comes from docs/empty_trash_testpost.py,
#                                  GreenMail is on 18993 (IMAPS) and 18465 (SMTPS).
#   ./build.sh --testserver selection  A tap on the circle chooses (#12058). The mail
#                                  comes from docs/empty_trash_testpost.py <address>,
#                                  RUSTYMAIL_TEST_PASSWORT is that address;
#                                  GreenMail is on 19993 (IMAPS) and 19465 (SMTPS).
#   ./build.sh --testserver reopen  A mail with approved images, opened again and again
#                                  (#2028). The mail comes from docs/reopen_testpost.py,
#                                  whose image server runs on this Mac (19028).
#   ./build.sh --testserver attachmentplace  Attachments above or below the mail
#                                  (#12060). The mail comes from
#                                  docs/attachment_place_testpost.py <address>,
#                                  RUSTYMAIL_TEST_PASSWORT is that address.
#   ./build.sh --testserver rowactions  Swiping a draft asks first, "Löschen" in the
#                                  menu, no "Als Spam" in the spam folder (#12070).
#                                  The mail comes from docs/row_actions_testpost.py
#                                  <address>, RUSTYMAIL_TEST_PASSWORT is that address;
#                                  GreenMail is on 20993 (IMAPS) and 20465 (SMTPS).
#   ./build.sh --testserver area   Private or business while setting up an account
#                                  and in its settings (#12062). Any GreenMail user
#                                  with a mail, RUSTYMAIL_TEST_PASSWORT is the address;
#                                  21993 (IMAPS) and 21465 (SMTPS).
#   ./build.sh --testserver areaswitch  "Alle · Privat · Geschäftlich" above the
#                                  accounts (#12120). Two GreenMail users with a mail
#                                  each: <address> (RUSTYMAIL_TEST_PASSWORT) and
#                                  work-<address>; 21993 (IMAPS) and 21465 (SMTPS).
#   ./build.sh --testserver senderaddress  A tap on the sender shows the address
#                                  (#2057). The mail comes from
#                                  docs/sender_address_testpost.py <address>,
#                                  RUSTYMAIL_TEST_PASSWORT is that address.
#   ./build.sh ipa                 Geräte-App (arm64, Release) ohne Signatur als
#                                  build/RustyMail.ipa. Wer sie installiert,
#                                  signiert mit der eigenen Apple-ID und
#                                  eigener Bundle-ID: docs/ios-installieren.md.
#   ./build.sh geraetekern         Nur der Kern fürs Gerät, um danach aus Xcode
#                                  auf das eigene iPhone zu bauen.
#
# Umgebung: DEVELOPER_DIR (Vorgabe /Applications/Xcode.app/Contents/Developer),
# RUSTYMAIL_SPRACHE (de oder en, Vorgabe de: Sprache der App in Tests und
# Rundgängen, unabhängig von der des Simulators; die Unit-Tests prüfen Deutsch),
# RUSTYMAIL_GERAET (Name des eigenen Simulators, Vorgabe „RustyMail iPhone“),
# für rundgang/freigabe RUSTYMAIL_TEST_PASSWORT (GreenMail-Benutzer).
#
# `ipa` und `geraetekern` lassen den Kern fürs Gerät in Kern/build liegen. Für
# den Simulator danach wieder mit `kern` beginnen.
set -eu
hier=$(cd "$(dirname "$0")" && pwd)
wurzel=$(cd "$hier/../.." && pwd)
export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}
PATH="$HOME/.cargo/bin:$PATH"

testserver=false
if [ "${1:-}" = "--testserver" ]; then
    shift
    testserver=true
fi
[ $# -eq 0 ] && set -- kern bauen testen

simulator=aarch64-apple-ios-sim
geraeteziel=aarch64-apple-ios
# Derselbe Mindeststand wie im Xcode-Projekt — sonst baut cc die C-Teile
# (ring, SQLite) für das neueste SDK, und der Linker warnt bei jeder Datei.
export IPHONEOS_DEPLOYMENT_TARGET=18.0
# Ein eigenes Zielverzeichnis je Fassung: Der Testbau hat andere Merkmale, und
# ein gemeinsames liesse jeden Wechsel den ganzen Kern neu übersetzen.
if [ "$testserver" = true ]; then
    merkmale="--features test-support"
    export CARGO_TARGET_DIR="$wurzel/target/ios-testserver"
    # Eigene Kennung und eigener Name: Der Testbau prüft keine Zertifikate
    # und darf nie für die echte App gehalten werden.
    xc_fassung="RM_KENNUNG_ZUSATZ=.testserver RM_ANZEIGENAME=RustyMail-Test"
else
    merkmale=""
    export CARGO_TARGET_DIR="$wurzel/target/ios"
    xc_fassung=""
fi

kern_dir="$hier/Kern"
abgeleitet="$hier/build/DerivedData"
ergebnisse="$hier/build/ergebnisse"
mkdir -p "$ergebnisse"

# $1 = Rust-Ziel, $2 = debug oder release.
kern() {
    ziel=$1
    cd "$wurzel"
    rustup target list --installed | grep -qx "$ziel" || rustup target add "$ziel"
    fassung=""
    [ "$2" = release ] && fassung="--release"
    # shellcheck disable=SC2086
    cargo build -q -p mail-ffi --lib --target "$ziel" $fassung $merkmale
    bibliothek="$CARGO_TARGET_DIR/$ziel/$2/libmail_ffi.a"
    # Nie Bindings aus einem früheren Lauf: Sie müssen zur Bibliothek passen,
    # sonst scheitert der erste Aufruf an den Prüfsummen.
    gen="$hier/build/uniffi"
    rm -rf "$gen" "$kern_dir/build"
    rm -f "$kern_dir"/Sources/RustyMailKern/*.swift
    # Der Bindgen läuft auf dem Mac selbst und liest die Metadaten aus dem .a.
    cargo run -q -p mail-ffi --bin uniffi-bindgen -- generate \
        --library "$bibliothek" --language swift --out-dir "$gen" --no-format
    mkdir -p "$gen/kopf"
    cp "$gen/mail_coreFFI.h" "$gen/kopf/"
    # Clang und XCFrameworks erwarten genau diesen Namen.
    cp "$gen/mail_coreFFI.modulemap" "$gen/kopf/module.modulemap"
    xcodebuild -create-xcframework -library "$bibliothek" -headers "$gen/kopf" \
        -output "$kern_dir/build/MailFFI.xcframework" >/dev/null
    cp "$gen/mail_core.swift" "$kern_dir/Sources/RustyMailKern/"
    echo "Kern: $(du -h "$bibliothek" | cut -f1) für $ziel, Bindings $(wc -l <"$gen/mail_core.swift") Zeilen"
}

# Ein eigener Simulator, damit niemandes Geräte angefasst werden.
geraet() {
    name=${RUSTYMAIL_GERAET:-RustyMail iPhone}
    udid=$(xcrun simctl list devices available -j | /usr/bin/python3 -c '
import json, sys
name = sys.argv[1]
for laufzeit, geraete in json.load(sys.stdin)["devices"].items():
    for g in geraete:
        if g["name"] == name:
            print(g["udid"]); sys.exit()
' "$name")
    if [ -z "$udid" ]; then
        laufzeit=$(xcrun simctl list runtimes -j | /usr/bin/python3 -c '
import json, sys
ios = [r for r in json.load(sys.stdin)["runtimes"] if r["platform"] == "iOS" and r["isAvailable"]]
print(sorted(ios, key=lambda r: [int(t) for t in r["version"].split(".")])[-1]["identifier"])')
        udid=$(xcrun simctl create "$name" com.apple.CoreSimulator.SimDeviceType.iPhone-17 "$laufzeit")
    fi
    echo "$udid"
}

xcb() {
    aktion=$1
    shift
    # shellcheck disable=SC2086
    xcodebuild -project "$hier/RustyMail.xcodeproj" -scheme RustyMail -configuration Debug \
        -destination "id=$(geraet)" -derivedDataPath "$abgeleitet" \
        $xc_fassung "$@" "$aktion"
}

# Tests laufen in einer festen Sprache, nicht in der des Simulators.
sprache=${RUSTYMAIL_SPRACHE:-de}
case "$sprache" in
de) region=DE ;;
en) region=GB ;;
*) echo "RUSTYMAIL_SPRACHE: de oder en, nicht $sprache" >&2; exit 2 ;;
esac
testsprache="-testLanguage $sprache -testRegion $region"

# Die App fürs Gerät, ohne Signatur: kein Team, kein Profil, keine Rechte. Das
# Signieren übernimmt das Werkzeug, mit dem sie installiert wird.
ipa() {
    geraetebau="$hier/build/DerivedDataGeraet"
    xcodebuild -project "$hier/RustyMail.xcodeproj" -scheme RustyMail -configuration Release \
        -destination generic/platform=iOS -derivedDataPath "$geraetebau" -quiet \
        CODE_SIGNING_ALLOWED=NO build
    app="$geraetebau/Build/Products/Release-iphoneos/RustyMail.app"
    # Ein Profil oder eine fremde Signatur darin bände das Paket an ein Team.
    if [ -e "$app/embedded.mobileprovision" ] || [ -e "$app/_CodeSignature" ]; then
        echo "ipa: $app ist signiert oder trägt ein Profil" >&2
        exit 1
    fi
    architektur=$(xcrun lipo -archs "$app/RustyMail")
    [ "$architektur" = arm64 ] || { echo "ipa: arm64 erwartet, ist $architektur" >&2; exit 1; }
    packen="$hier/build/ipa"
    rm -rf "$packen" "$hier/build/RustyMail.ipa"
    mkdir -p "$packen/Payload"
    cp -R "$app" "$packen/Payload/"
    (cd "$packen" && zip -qry "$hier/build/RustyMail.ipa" Payload)
    rm -rf "$packen"
    echo "Paket: $hier/build/RustyMail.ipa ($(du -h "$hier/build/RustyMail.ipa" | cut -f1), $architektur, unsigniert)"
    shasum -a 256 "$hier/build/RustyMail.ipa"
}

# Prüfungen: was durchlief und was nicht, aus dem Ergebnisbündel.
zusammenfassung() {
    xcrun xcresulttool get test-results summary --path "$1" | /usr/bin/python3 -c '
import json, sys
s = json.load(sys.stdin)
print("Tests: %s gesamt, %s bestanden, %s gescheitert, %s übersprungen" % (
    s["totalTestCount"], s["passedTests"], s["failedTests"], s["skippedTests"]))
for f in s.get("testFailures", []):
    print("  ✘ %s: %s" % (f.get("testName"), f.get("failureText")))'
}

for schritt in "$@"; do
    case "$schritt" in
    kern) kern "$simulator" debug ;;
    geraetekern | ipa)
        # Der Testbau prüft keine Zertifikate und gehört auf kein Telefon.
        if [ "$testserver" = true ]; then
            echo "$schritt nur OHNE --testserver" >&2
            exit 2
        fi
        kern "$geraeteziel" release
        [ "$schritt" = geraetekern ] || ipa
        ;;
    bauen)
        xcb build -quiet
        echo "Gebaut: $(ls -d "$abgeleitet"/Build/Products/Debug-iphonesimulator/*.app)"
        ;;
    testen)
        rm -rf "$ergebnisse/einheit.xcresult"
        # shellcheck disable=SC2086
        xcb test -quiet $testsprache -only-testing:RustyMailTests -resultBundlePath "$ergebnisse/einheit.xcresult" ||
            { zusammenfassung "$ergebnisse/einheit.xcresult"; exit 1; }
        zusammenfassung "$ergebnisse/einheit.xcresult"
        ;;
    rundgang | freigabe | editor | gesendet | nachzug | sortierung | nachholen | parity | sprache | assistent | accountsync | listposition | emptytrash | selection | reopen | attachmentplace | rowactions | area | areaswitch | senderaddress)
        if [ "$schritt" != freigabe ] && [ "$testserver" != true ]; then
            echo "$schritt nur mit --testserver" >&2
            exit 2
        fi
        if [ "$schritt" = freigabe ] && [ "$testserver" = true ]; then
            echo "freigabe nur OHNE --testserver" >&2
            exit 2
        fi
        case "$schritt" in
        rundgang) test_name=Rundgang ;;
        freigabe) test_name=Freigabe ;;
        gesendet) test_name=GesendetRundgang ;;
        nachzug) test_name=${RUSTYMAIL_UITEST:-NachzugRundgang} ;;
        sortierung) test_name=${RUSTYMAIL_UITEST:-SortierRundgang} ;;
        nachholen) test_name=${RUSTYMAIL_UITEST:-NachholRundgang} ;;
        parity) test_name=${RUSTYMAIL_UITEST:-ParityTour} ;;
        sprache) test_name=LanguageTour ;;
        assistent) test_name=AssistantTour ;;
        accountsync) test_name=AccountSyncTour ;;
        listposition) test_name=ListPositionTour ;;
        emptytrash) test_name=EmptyTrashTour ;;
        selection) test_name=SelectionTour ;;
        attachmentplace) test_name=AttachmentPlaceTour ;;
        rowactions) test_name=RowActionsTour ;;
        area) test_name=AreaTour ;;
        areaswitch) test_name=AreaSwitchTour ;;
        senderaddress) test_name=SenderAddressTour ;;
        reopen) test_name=${RUSTYMAIL_UITEST:-ReopenTour} ;;
        *) test_name=${RUSTYMAIL_UITEST:-EditorRundgang} ;;
        esac
        buendel="$ergebnisse/$schritt.xcresult"
        rm -rf "$buendel"
        # TEST_RUNNER_-Variablen reicht xcodebuild ohne Vorsilbe an die Tests.
        export TEST_RUNNER_RUSTYMAIL_TEST_PASSWORT="${RUSTYMAIL_TEST_PASSWORT:?fehlt}"
        export TEST_RUNNER_RUSTYMAIL_SPRACHE="$sprache"
        status=0
        # shellcheck disable=SC2086
        xcb test -quiet $testsprache -only-testing:"RustyMailUITests/$test_name" -resultBundlePath "$buendel" || status=$?
        zusammenfassung "$buendel"
        bilder="$hier/build/bilder/$schritt"
        rm -rf "$bilder"
        mkdir -p "$bilder"
        xcrun xcresulttool export attachments --path "$buendel" --output-path "$bilder" >/dev/null
        # Die Dateien heissen nach UUIDs; das Verzeichnis nennt die Namen aus dem Test.
        /usr/bin/python3 - "$bilder" <<'PY'
import json, os, sys
ordner = sys.argv[1]
for test in json.load(open(os.path.join(ordner, "manifest.json"))):
    for anhang in test.get("attachments", []):
        name = anhang.get("suggestedHumanReadableName", anhang["exportedFileName"])
        name = name.split("_0_")[0] if "_0_" in name else name
        datei = os.path.join(ordner, anhang["exportedFileName"])
        # Nur die Bilder, die der Test selbst benennt — nicht die automatischen
        # Aufnahmen, die Xcode bei jedem Fehlschlag dazulegt.
        if not (name[:2].isdigit() or name.startswith("freigabe")):
            # Behalten, aber abseits: Sie zeigen, wo ein Lauf scheiterte.
            os.makedirs(os.path.join(ordner, "fehlschlag"), exist_ok=True)
            os.rename(datei, os.path.join(ordner, "fehlschlag", anhang["exportedFileName"]))
            continue
        # Die Endung steht an der exportierten Datei, nicht am Namen.
        endung = os.path.splitext(anhang["exportedFileName"])[1] or ".png"
        os.rename(datei, os.path.join(ordner, name if name.endswith((".png", ".txt")) else name + endung))
PY
        ls "$bilder"
        [ $status -eq 0 ] || exit $status
        ;;
    *)
        echo "Unbekannter Schritt: $schritt" >&2
        exit 2
        ;;
    esac
done
