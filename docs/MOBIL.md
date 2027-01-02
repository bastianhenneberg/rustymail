# iOS und Android anbinden

Der Kern ist fertig und die FFI-Grenze erzeugt saubere Bindings. Was fehlt,
sind die beiden Oberflächen — und die Werkzeugketten, um sie zu bauen.

Dieses Dokument ist die Anleitung dafür, nicht eine Absichtserklärung: Jeder
Punkt darin ist entweder gemessen oder stammt aus einem Fehler, der schon
einmal Zeit gekostet hat.

## Was heute schon steht

```sh
cargo build -p mail-ffi
cargo run -p mail-ffi --bin uniffi-bindgen -- generate \
    --library target/debug/libmail_ffi.so --language kotlin --out-dir bindings/kotlin/generated
```

Erzeugt rund 5.000 Zeilen Kotlin. Was Android daraus bekommt:

| | |
|---|---|
| `KernInterface` | 17 Methoden, alle `suspend` — Konten, Ordner, Gespräche, Antworten, Flaggen, Archivieren, Warteschlange |
| `EreignisHoerer` | Rückruf-Schnittstelle: Änderungen kommen gepusht, nicht gepollt |
| `Tresor` | von der Plattform zu implementieren — auf Android der Keystore |
| `sealed class Block` | das Dokumentmodell des Mailtexts, fertig zum `when` in Compose |
| `sealed class Fehler` | als `kotlin.Exception`, mit den Fällen, die die Oberfläche unterscheiden muss |

Für Swift dasselbe mit `--language swift` gegen `libmail_ffi.a`.

## Was auf diesem Rechner fehlt

Stand 12.11.2026 gemessen:

| | |
|---|---|
| Android-NDK | fehlt (`ANDROID_HOME` zeigt auf ein nicht vorhandenes Verzeichnis) |
| `cargo-ndk` | fehlt |
| `kotlinc`, `gradle`, `adb` | fehlen |
| `rustup` | verwaltet dieses Rust **nicht** — es ist das Paket von Arch |

Der letzte Punkt ist der unangenehmste: `rustup target add aarch64-linux-android`
geht damit nicht. Entweder kommt rustup dazu (und dann muss klar sein, welches
`cargo` im PATH gewinnt), oder die Mobil-Builds laufen woanders.

## Android, wenn die Kette steht

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk --locked
cargo ndk -t arm64-v8a -o app/src/main/jniLibs build --release -p mail-ffi
```

Vier Dinge, die sonst reissen — alle aus dem Wiki-Artikel
„Nativen Code in ein Expo-Modul einbinden":

1. **Gradle findet `cargo` nicht über den PATH der JVM.** Ein `environment 'PATH', …`
   an der Exec-Task genügt nicht; es gehört der absolute Pfad hin.
2. **`crate-type` nicht breiter deklarieren als nötig.** `mail-ffi` steht auf
   `["staticlib", "cdylib"]` — cargo baut jede deklarierte Form, und
   `cargo-ndk` kopiert jede `.so` nach `jniLibs`, auch eine nie geladene.
3. **`rustls_platform_verifier::android::init_with_env()`** muss beim App-Start
   einmal aufgerufen werden, bevor irgendetwas ins Netz geht — sonst findet der
   Zertifikatsprüfer die JVM nicht, und zwar erst auf dem Gerät.
   Dazu eine Proguard-Regel: `-keep class org.rustls.platformverifier.** { *; }`
4. **`catch_unwind` an der FFI-Grenze.** Eine Panik über JNI hinaus bringt die
   Laufzeitumgebung um; auf dem Gerät sieht das aus wie ein Absturz ohne Ursache.
   Der Kern gibt deshalb Fehler zurück und hat kein `todo!()`.

### Release signieren

`apps/android/build.sh` baut das Release signiert, wenn es den Upload-Schlüssel
findet: `~/.local/share/rustymail-signing/signing.properties` (oder der Pfad in
`RUSTYMAIL_SIGNING`) mit `storeFile`, `storePassword`, `keyAlias`, `keyPassword`;
ein relativer `storeFile` liegt neben der Datei. Fehlt sie, entsteht
`app-release-unsigned.apk` wie bisher. Schlüssel und Passwort gehören nie ins
Repo — das Passwort steht im AI Brain (Projekt rustymail). Ohne diesen Schlüssel
lässt sich eine installierte App nicht mehr aktualisieren.

Sicherung: Der Keystore liegt base64-kodiert als Secret „Android Upload-Keystore
(p12, base64)“ im AI Brain (Projekt rustymail), das Passwort als Credential
„Android Upload-Schlüssel (Release-Signierung)“. Zurückholen: Secret mit
`get-secret-tool` holen, in eine Datei schreiben, ohne den Wert in eine
Befehlszeile zu geben, mit `base64 -d` nach
`~/.local/share/rustymail-signing/rustymail-upload.p12` dekodieren (Ordner 700,
Datei 600) und `signing.properties` wie oben neu anlegen. Prüfen:
`keytool -list -v` muss den SHA-256 zeigen, den `apksigner verify --print-certs`
für das installierte APK meldet.

Fassung: `versionCode` ist `git rev-list --count HEAD` (ohne git 1). `versionName`
ist die Nummer, die `release.sh` mitgibt (`-PrustymailVersion`), sonst der kurze
Commit. Veröffentlichen: README, „Android: neue Versionen“.

### Neue Version in der App installieren

`aktualisierung/` (#11647): `Installation` führt durch laden (`ApkLaden`), prüfen
(`Paket`) und übergeben (`Uebergabe`, eine `PackageInstaller`-Session). Gemessen
mit dem signierten R8-Release in Emulatoren mit Android 10, 11 und 16:

- **Android 11 beendet die App, wenn sie das Recht bekommt.** Nach „Zurück“ lädt
  sie trotzdem von selbst weiter: Das Ergebnis der Einstellung wartet, bis der
  Hinweis wieder da ist. Es gibt dafür keinen eigenen Merker.
- **Android 10 liefert die Zertifikate einer APK-Datei nur mit `GET_SIGNATURES`.**
  Ohne das alte Merkmal lehnte die App dort jedes Update ab.
- **Nach dem Ja endet die App** mitten in der Installation und öffnet sich nicht
  von selbst. Die geladene Datei muss deshalb weg sein, bevor Android fragt.
- **Wer beim Laden die App wechselt**, dem nimmt Android 16 nach Sekunden das
  Netz: Es kommt eine Meldung, ein neuer Tipp lädt von vorn. Ist alles geladen,
  wartet die Frage, bis die App wieder vorn ist.
- GitHub leitet `github.com` auf `release-assets.githubusercontent.com` um. Zieht
  GitHub um, muss der neue Rechner in `ApkLaden.RECHNER` stehen, **bevor** das
  alte Ziel verschwindet. Sonst bleibt nur der Weg über den Browser.

- **Play Protect sperrt 0.1.3 und 0.1.4** („Schädliche App blockiert“, #11661), 0.1.2
  nicht, und zwar unabhängig vom Installationsweg. Vorbei geht es über „Weitere
  Details“ → „Trotzdem installieren“. Neue Fassungen vor dem Release in einem
  Emulator mit Google-Play-Image prüfen, ohne Konto, und nach einer Stunde noch
  einmal: Google ändert sein Urteil.

### Tresor: Der Keystore scheitert auch vorübergehend

Der Keystore hat wenige Plätze für laufende Vorgänge. Sind sie belegt, verdrängt
er einen, und ein einwandfreies Geheimnis ist einmal nicht lesbar:
`IllegalBlockSizeException`, dahinter `KeyStoreException: Invalid operation
handle` (gemessen im Emulator: Android 11 ab 16, Android 16 ab 32 gleichzeitigen
Vorgängen). Bis #1942 gab der Tresor dann sofort auf, und das Konto blieb
leer, bis jemand es wechselte.

- `DateiTresor` fragt den Keystore nacheinander und nach einem Fehler bis zu
  fünfmal erneut, zusammen gut anderthalb Sekunden. Bei falschem Schlüssel
  (`AEADBadTagException`) nicht: Da hilft nur ein neues Passwort.
- Jeder gescheiterte Versuch steht samt Ursache im Logcat, Marke `RustyMail`.
- Dauert es länger, lädt sich das gezeigte Konto nach, sobald der Hintergrund
  es erreicht (`leeresNachladen`).

### Anhänge über oder unter der Mail

Einstellungen → Anhänge (Android) bzw. Einstellungen → Lesen → Anhänge (iOS):
„Über der Mail“ (Vorgabe) oder „Unter der Mail“ (#12060). Es gilt je Gerät, für
jede Nachricht eines Gesprächs und sofort. Beide Apps schreiben `above` oder
`below` in die Datei `attachment_place` neben `darstellung`; ein unbekanntes
Wort zählt als `above`. Der Kern weiß davon nichts, der Desktop hat die Wahl nicht.

### Bereich eines Kontos

Jedes Konto ist „Privat“ (Vorgabe) oder „Geschäftlich“ (#12062). Gefragt wird
beim Einrichten, vor beiden Wegen (Passwort und Browser), änderbar ist es in den
Einstellungen des Kontos mit „Speichern“. Desktop, iOS und Android tun dasselbe.

- Der Kern hält den Bereich in `accounts.area` (`private` oder `business`) und
  liefert ihn als `AccountInfo.area` und `AccountSettings.area`. Geschrieben wird
  er nur mit `set_account_area`, nicht mit `edit_account`.
- Ein unbekanntes Wort zählt als privat und bleibt stehen. Die Apps schreiben
  deshalb nur, was jemand geändert hat.
- Eine Anmeldung im Browser setzt den Bereich nur bei einem neuen Konto, nie bei
  einem, das schon da war.
- An den Mails ändert der Bereich nichts. Er ist für „Aufgabe aus dieser Mail“
  gedacht; welcher Raum der Wabe dazugehört, legt erst diese Funktion fest.

### Bereichsumschalter: Alle · Privat · Geschäftlich

Oben in der Konten- und Ordnerliste, auf beiden gleich und wie am Desktop (#12120): unter
Android fest oben in der Schublade (`AreaSwitch.kt`), auf dem iPhone unter dem Titel von
„Postfächer“ (`AreaSwitch.swift`). Nur Konten und Ordner rollen darunter.

- Zu sehen sind nur die Konten des gewählten Bereichs. Ist das offene Konto nicht dabei,
  öffnet sich der Eingang des ersten, das dabei ist; Schublade und Blatt bleiben offen.
- Ohne Konto im Bereich: „Kein Konto in diesem Bereich.“, eine leere Liste, kein Schreiben
  und kein Suchen.
- Gemerkt wird die Wahl je Gerät als ein Wort (`all`, `private`, `business`) in der Datei
  `area` neben `darstellung`. Ohne lesbares Wort gilt „Alle“.
- Der Kern weiß nichts davon. Abgeglichen werden alle Konten, und unter Android meldet sich
  neue Mail von allen. Ein Tipp auf die Mitteilung eines ausgeblendeten Kontos öffnet dessen
  Mail oder Eingang; der Umschalter bleibt, wie er steht. Das Konto steht markiert in der
  Liste, solange es offen ist, und verschwindet mit der nächsten Wahl. Auf dem iPhone gibt
  es noch keine Mitteilungen (#12344), und damit auch diesen Fall nicht.

### Wischen in der Mailliste

Wie `swipeActions` auf iOS (#12053, `postfach/SwipeRow.kt`): Kurz wischen öffnet
zwei Knöpfe und lässt sie offen, weit wischen (halbe Zeile) führt den äußeren
sofort aus. Nach rechts: Archivieren, gelesen/ungelesen. Nach links: Löschen,
Markieren. Material 3 hat dafür nichts Fertiges, `SwipeToDismissBox` kennt nur
„weg oder nicht“.

- Nur der Weg führt aus, nie die Geschwindigkeit: Ein schneller Wisch öffnet.
- Eine Zeile zur Zeit ist offen; Tippen oder Rollen schließt sie.
- Entwürfe haben nur „Verwerfen“, nach links. Verwerfen ist endgültig, deshalb
  fragen beide Apps vorher, auch beim weiten Wischen (#12070). Auf iOS ist der
  Knopf nicht `.destructive`: Sonst nimmt die Liste die Zeile schon vor der
  Antwort weg.

Lange drücken öffnet das Menü der Zeile (#12058, `postfach/RowMenu.kt`), mit
den Einträgen und der Reihenfolge des `contextMenu` auf iOS: Antworten, Allen
antworten, Weiterleiten; gelesen/ungelesen, Markieren; Schlummern, Verschieben
nach, Archivieren, Als Spam (nicht im Spam-Ordner selbst), Löschen. Löschen
geht wie beim Wischen in den Papierkorb, mit Rückgängig. Ein Tipp auf den
Absenderkreis beginnt die Auswahl; darin wählen Kreis und Zeile. Entwürfe haben
kein Menü, nur die Auswahl. Wer einen Eintrag ändert, ändert ihn auf beiden
Seiten.

„Als Spam“ steht auf beiden auch im Menü „Mehr“ des geöffneten Gesprächs, ebenso
nicht im Spam-Ordner (#12070).

### Lesen: HTML sofort im Original

Das Gespräch zeigt eine HTML-Mail seit #11621 sofort so, wie der Absender sie
gemeint hat; „Schlichte Ansicht“ am Kopf der Nachricht wechselt zum flachen
Dokument (`Koerperansicht`). Vorher war es umgekehrt, das Original lag auf
einem eigenen Bildschirm. Was die Abschottung schützt, ist geblieben: kein
Skript, kein eigener Netzzugang, fremde Bilder erst nach „Bilder laden“ — je
Nachricht und nur, solange das Gespräch offen ist (`Mailbilder`).

- **Ein Blatt je Nachricht, so hoch wie die Mail** (`Originalblatt`). Die
  Höhe misst die WebView selbst, weil ihre `layoutParams` `WRAP_CONTENT` sind.
  Senkrecht rollt nur das Gespräch; das Blatt darf nur quer.
- **`clipToBounds` am Blatt ist Pflicht**: Die WebView malt sonst über ihre
  Grenzen und verdeckt den Kopf der Nachricht. Kein Unit-Test sieht das.
- **`viewport` ohne `initial-scale`**: Nur dann passt die WebView eine Mail
  mit fester Breite ein. Mit `initial-scale=1` schnitt sie sie rechts ab.
- Stirbt der Zeichenprozess (Android darf ihn jederzeit beenden), kommt ein
  neues Blatt, beim dritten Mal die schlichte Ansicht.
- **Ein Blatt ausserhalb des Bildes wird nicht gezeichnet** (`nurImBild` in
  `Mailblatt.kt`). Ohne das stürzte die App beim Wechsel zur Schreibmaske ab,
  wenn das Blatt ganz unter dem Rand lag (SIGSEGV in `GLFunctorDrawable`,
  Emulator mit Android 16). Kein Unit-Test sieht das.

Seit #11646 ist das Gespräch ein Stapel wie auf dem Desktop (`Stapel.kt`):
offen sind die neueste und alle ungelesenen Nachrichten, Bekanntes ist eine
Zeile, ältere gelesene stehen als „N weitere Nachrichten“. Was an Verlauf und
wiederholter Signatur wegfällt, entscheidet allein der Kern (`faden.rs`); die
App zeigt dessen Fassung und im `ViewPanel`, was fehlt. Solange das
Gespräch offen ist, zieht es nach (`Lesestand`). „Gesendet“ holt der
`Gesendetabruf` einmal je Konto nach dem ersten Abgleich und nach jeder
Rückkehr aus der Schreibmaske.

## iOS: `apps/ios`

SwiftUI, iOS 18, Swift 6 mit strikter Nebenläufigkeit, Warnungen als Fehler.
Gebaut wird nur auf einem Mac mit Xcode: zum Prüfen für den Simulator
(`aarch64-apple-ios-sim`), für echte Geräte als unsigniertes Paket
(`build.sh ipa`, `aarch64-apple-ios`). Signiert wird es erst beim Installieren,
mit der Apple-ID dessen, der es installiert: [ios-installieren.md](ios-installieren.md).

```sh
apps/ios/build.sh                       # Kern, Bindings, xcodebuild build + Unit-Tests
apps/ios/build.sh freigabe              # UI-Test: Bau ohne test-support lehnt GreenMail ab
apps/ios/build.sh ipa                   # Geräte-App ohne Signatur: apps/ios/build/RustyMail.ipa
apps/ios/build.sh --testserver kern rundgang
                                        # Testbau (test-support) klickt die App gegen GreenMail
                                        # durch; Bilder nach apps/ios/build/bilder/
apps/ios/build.sh --testserver nachzug  # Kreise, Stapel, Original, Farbschema; vorher
                                        # docs/nachzug_testpost.py laufen lassen
apps/ios/build.sh --testserver sortierung  # Filtern und sortieren; vorher
                                        # docs/sortierung_testpost.py laufen lassen
apps/ios/build.sh --testserver parity     # Zeitleiste, Zahl, Reihenfolge, Bilder, Anhänge,
                                        # Auswahl, Mailschrift, Assistent (schickt nichts);
                                        # vorher docs/parity_testpost.py
apps/ios/build.sh --testserver selection  # Tipp auf den Kreis, langes Drücken; vorher
                                        # docs/empty_trash_testpost.py laufen lassen
apps/ios/build.sh --testserver rowactions  # Entwurf wischen, Löschen im Menü, Spam-Ordner; vorher
                                        # docs/row_actions_testpost.py laufen lassen
apps/ios/build.sh --testserver attachmentplace  # Anhänge über oder unter der Mail; vorher
                                        # docs/attachment_place_testpost.py laufen lassen
apps/ios/build.sh --testserver area       # Bereich beim Einrichten und in den Einstellungen;
                                        # irgendein GreenMail-Benutzer mit einer Mail
apps/ios/build.sh --testserver areaswitch  # Umschalter über den Konten; zwei GreenMail-Benutzer
                                        # mit je einer Mail: <adresse> und work-<adresse>
apps/ios/build.sh --testserver reopen     # Mails mit freigegebenen Bildern mehrmals öffnen; vorher
                                        # docs/reopen_testpost.py deliver, und auf dem Mac
                                        # docs/reopen_testpost.py serve
apps/ios/build.sh --testserver nachholen   # Ältere Mails nachholen; vorher
                                        # docs/nachholen_testpost.py, und auf dem Mac
                                        # docs/nachholen_vermittler.py vor GreenMail
apps/ios/build.sh --testserver listposition # Mehrere löschen, die Liste bleibt stehen; vorher
                                        # docs/list_position_testpost.py (GreenMail auf 14993/14465)
apps/ios/build.sh --testserver accountsync # „Jetzt abgleichen“ am Konto; auf
                                        # 5993/5792 docs/account_sync_proxy.py vor GreenMail,
                                        # dessen SMTPS auf 5465
```

`rundgang` und `freigabe` brauchen GreenMail auf `localhost:3993/3465` (vom
Linux-Rechner per `ssh -R` durchgereicht) und das Passwort des Benutzers
`original` in `RUSTYMAIL_TEST_PASSWORT`; `build.sh` reicht es als
`TEST_RUNNER_…` an die Tests, nie über die Befehlszeile.

**Aufbau.**

- `Kern/` ist ein lokales Swift-Paket: `MailFFI.xcframework` (die
  `libmail_ffi.a` samt Kopf und `module.modulemap`) und die erzeugte
  `mail_core.swift`. Beides erzeugt `build.sh kern` bei jedem Lauf neu aus
  derselben Bibliothek — eingecheckt wird nichts davon, sonst passen
  Prüfsummen und Bibliothek irgendwann nicht mehr zusammen. Die Bindings
  laufen im Swift-5-Modus: Der UniFFI-Code ist nicht für Swift 6 geschrieben.
- Das Xcode-Projekt ist von Hand geschrieben und klein, weil es mit
  synchronisierten Ordnern (`PBXFileSystemSynchronizedRootGroup`) arbeitet:
  Jede Swift-Datei unter `RustyMail/` gehört ohne Eintrag zur App. Kein
  XcodeGen, kein Tuist — beides wäre eine Abhängigkeit mehr auf dem Mac, und
  eine neue Datei ändert das Projekt ohnehin nicht.
- `IPHONEOS_DEPLOYMENT_TARGET=18.0` setzt `build.sh` auch für Cargo. Ohne
  baut `cc` die C-Teile (ring, SQLite) für das neueste SDK, und der Linker
  warnt bei jeder dieser Dateien.

**Regeln, die die App einhält.**

- Kein Kernaufruf auf dem Hauptthread (#1858): `Kern.neu` läuft in einer
  abgelösten Aufgabe, jede Methode über `HintergrundKern` mit `@concurrent`.
  Die Modelle sind `@MainActor`, rufen aber nur `await`.
- Bildschirme sprechen mit `KernDienst`, nicht mit `Kern`: Die Unit-Tests
  setzen eine Attrappe ein und brauchen keinen Rust-Kern (`RustyMailTests`,
  Swift Testing).
- Eine HTML-Mail steht sofort im Original im Gespräch (`Originalblatt`,
  `Mailblatt`), randlos und so hoch wie die Mail; gerollt wird das Gespräch.
  „Schlichte Ansicht“ schaltet je Nachricht auf `Block` um. Das Blatt ist eine
  `WKWebView` mit denselben Sperren wie unter Android: kein JavaScript, eine Regelliste (`WKContentRuleList`), die jede
  Adresse außer den eigenen Schemata sperrt, eine CSP im Dokument.
  Inline-Bilder (`cid:` → `rm-cid:`) und — erst nach „Bilder laden“ — fremde
  Bilder (`rm-fremd:`) beantwortet ein `WKURLSchemeHandler` über den Kern,
  nur `image/*`, nie an `.invalid`. Ein angetippter Verweis fragt vorher.
  Anders als Android passt WebKit eine Mail mit fester Breite bei
  `width=device-width` nicht ein, auch ohne `initial-scale`: Sie liefe rechts
  über. `Blattwache` setzt deshalb ihre eigene Breite in den `viewport`, sobald
  das letzte Bild da oder aufgegeben ist — am stehenden Dokument, nicht durch
  neues Laden: Sonst verschwände die Mail und alle Bilder würden ein zweites
  Mal geholt (#2028). Dunkel wird eine Mail nur mit eigenen dunklen Farben
  (`prefers-color-scheme`, `light-dark()`); `color-scheme` allein genügt nicht. Stirbt
  der Zeichenprozess dreimal an einer Mail, erscheint sie schlicht.
- Ein Gespräch ist ein Stapel wie unter Android (`Stapel.swift`): Neueste und
  ungelesene offen, Bekanntes eine Zeile, viel Bekanntes ein Bündel. Was
  wegfallen darf (`Faltung`), rechnet der Kern, das `ViewPanel` sagt, was
  fehlt. Solange es offen ist, zieht es nach (`GespraechModell.hoeren`).
  „Gesendet“ holt der `Gesendetabruf` einmal je Konto nach dem ersten Abgleich
  und nach jeder Rückkehr aus der Schreibmaske.
- Filter und Sortierung der Mailliste rechnet und merkt der Kern
  (`gespraechsliste`, `sortierungSetzen`); das Gerät sortiert nichts um. Weicht
  die Liste von „Alle, neueste zuerst“ ab, lesen auch geänderte Zeilen neu,
  statt sich nach der Zeit einzureihen. Jede Wahl von Ordner, Filter oder
  Sortierung zählt den `listenstand` hoch, eine Antwort auf eine frühere
  verfällt (`PostfachModell`).
- Ältere Mails holt die Liste wie unter Android nach (#11675): am Ende von
  allein, gefiltert oder anders sortiert nur über den Knopf in der
  `Filterleiste`. Was dasteht, sagen `listenende` und `nachholhinweis`
  (`Nachschub.swift`). Auslöser ist die Zeile nach der letzten Mail
  (`Listenabschluss`) mit `.task(id:)` über Länge, Marke und Stand: Nur beim
  Erscheinen zu fragen genügt nicht, weil sie beim schnellen Wischen in Sicht
  bleiben kann, während eine Seite kommt.
- Das offene Gespräch ist seit #11776 eine Zeitleiste wie auf dem Desktop
  (`Timeline.swift`, `TimelineRail.swift`): Tageszeilen, eine Linie durch die
  Kreise, eigene Nachrichten leicht getönt. Es öffnet an der ersten
  ungelesenen (sonst der neuesten) über `ScrollPosition`, einmal je Öffnen.
  „Älteste zuerst“/„Neueste zuerst“, der Ort der Anhänge und die Mailschrift
  gelten je Gerät und liegen als Dateien neben `darstellung`
  (`conversation_order`, `attachment_place`, `mailschrift`, `ReadingPreferences`). Den Kreis je Nachricht liefert `sender_avatar`, den
  Spam-Ordner für „Als Spam“ `folder_for_role` — in Swift nachgebaut wird
  beides nicht.
- Der Assistent (`Assistent/`): Einstellungen → Assistent wählt die Quelle
  (Aus, Claude mit API-Schlüssel, Ollama unter einer Adresse im Netz; Claude
  per Abo gibt es nur am Rechner) und je Konto die Einwilligung mit dem Satz,
  wohin der Mailtext geht. Der Schlüssel geht in den Tresor des Kerns, also
  den Schlüsselbund, und kommt nicht zurück. Im Gespräch fasst
  „Zusammenfassen“ nur auf Knopfdruck zusammen; die Karte heisst „Vorschlag …
  · bitte prüfen“ und lebt nur im Arbeitsspeicher des Kerns. Die
  Einstellungsaufrufe des Kerns sind synchron (SQLite, Schlüsselbund):
  `HintergrundKern` legt auch sie mit `@concurrent` vom Hauptthread.
- Bilder: „Immer von … laden“ merkt den Absender im Kern
  (`bilderfreigabe_setzen`); Einstellungen → „Bilder automatisch laden“ nimmt
  die Freigabe zurück. Anhänge öffnet Quick Look, „Teilen“ holt die Datei
  erst beim Antippen; die Kopie liegt mit `completeFileProtection` im
  temporären Ordner. Beim Schreiben hängt die Büroklammer Dateien an den
  Entwurf (`entwurf_anhaengen`).
- Das App-Symbol ist der Umschlag von Android (`Assets.xcassets/AppIcon`, dazu
  dunkel und getönt). Gezeichnet ist es in `apps/ios/icon/AppIcon.svg`; nach
  einer Änderung schreibt `apps/ios/icon/render.sh` die PNGs neu (braucht
  `rsvg-convert` und ImageMagick) und man checkt sie mit ein.
- „Auswählen“ in der Liste wählt mehrere Gespräche für Archivieren,
  Verschieben, Löschen, Schlummern, gelesen und markieren (`SelectionBar`).
  Ein Tipp auf den Absenderkreis beginnt damit und wählt gleich diese Mail; ist
  die letzte abgewählt, endet die Auswahl (`RowSelection`, wie Android). Sie
  läuft ohne den `EditMode` von iOS: Der setzte einen zweiten Haken davor.
- Farben mit Bedeutung stehen in `Farben.swift` und kommen über die Umgebung
  (`\.farben`). Ein neuer Bildschirm nimmt sie von dort, nie `.orange` oder
  `Color.accentColor` direkt — die folgen dem Farbschema nicht.
- Passwörter liegen im Schlüsselbund
  (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`), die Daten unter
  „Application Support“, von der Sicherung ausgenommen.
- Der Testbau heißt „RustyMail-Test“ und hat eine eigene Kennung
  (`de.rustymail.app.testserver`): Er prüft keine Zertifikate und darf nie für
  die echte App gehalten werden.

**Gemessen** (15.12.2026, Xcode 27.2, Simulator iOS 27.2): Der Bau ohne
`test-support` lehnt GreenMail ab mit `invalid peer certificate:
Other(… „GreenMail selfsigned Test Certificate“ wird nicht vertraut: -67843)`.
Auf Desktop und Android heißt derselbe Grund `UnknownIssuer`; unter iOS prüft
der Plattform-Prüfer über das Security-Framework und meldet
`errSecNotTrusted`.

**Nicht in dieser Runde:** Benachrichtigungen (siehe unten), Anmeldung über
Google/Microsoft (der Knopf zeigt, was der Kern sagt). Nur auf dem Desktop
bleiben Tastenkürzel und Ziehen und Ablegen.

## Was die Oberflächen selbst mitbringen müssen

Der Kern lässt bewusst offen, was plattformeigen ist:

| | iOS | Android |
|---|---|---|
| `Tresor` | Keychain | Keystore |
| Datenverzeichnis | von der Plattform zugewiesen — der Kern sucht sich keines aus | dito |
| Datumsformat | `DateFormatter`, lokalisiert | `DateTimeFormatter` |
| Mailtext | `WKWebView` hinter der `Abschottung`, schlicht SwiftUI über `Block` | WebView hinter der `Wand`, schlicht Compose über `Block` |
| Benachrichtigungen | APNs — **braucht einen serverseitigen Watcher**, offen (#9866) | Push über UnifiedPush bei JMAP (siehe unten); bei IMAP nur, solange der Prozess lebt |

Der letzte Punkt ist kein Detail: iOS erlaubt keine dauerhafte
IMAP-Verbindung im Hintergrund. Ohne einen Dienst, der IDLE hält und per APNs
weckt, gibt es keine Benachrichtigungen — nur Nachsehen beim Öffnen.

Android: Seit #11431 meldet die App neue Post, solange ihr
Prozess im Hintergrund noch läuft (`Postmelder`, `Wache`). Ab Android 15 sperrt
das System einer App im Hintergrund aber nach wenigen Sekunden das Netz und
friert sie nach etwa einer Minute ein (gemessen 15.12.2026 auf API 36:
`dumpsys netpolicy` zeigt `blocked=APP_BACKGROUND`, danach `freezing` im
Logcat). Was danach ankommt, weckt die App bei JMAP-Konten per Push. Bei IMAP
sieht man es erst beim Öffnen.

### Zurück aus dem Hintergrund (Bug #2020)

Android kappt der App rund 5 s nach dem Verlassen das Netz. Die Wache verliert
dabei ihre Verbindung und beginnt sofort die nächste, deren erstes Paket ins
Leere geht. Danach wiederholt der Kernel es nur nach eigenem Plan (1, 3, 7, 15,
31, 63 s nach dem Beginn): Nach 45 s im Hintergrund kam neue Post erst 31 und
34 s nach dem Zurückholen (gemessen 25.12.2026, Emulator mit Android 16).

- `Watch::nudge` lässt wartende Verbindungen neu beginnen, am wartenden Takt
  vorbei (`mail-proto`, `connecting.rs`). Das gilt nur für Anmelden und Lesen
  per JMAP; was am Server etwas ändert, wird nie doppelt geschickt.
- Eine Verbindung aufzubauen darf höchstens 30 s dauern.
- `NetworkReturn` (Android und iOS) stößt die Wache an, wenn das Netz
  wiederkommt, während die App vorn ist.
- **Beim Nachstellen über das Icon zurückholen**, also mit
  `am start -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -f 0x10200000 -n …`.
  Ein bloßes `am start -n …` öffnet eine zweite Activity, die von selbst
  abgleicht, und verdeckt den Fehler.

### Push auf Android (#9866)

Neue Post meldet sich auch bei geschlossener App, ohne Google-Konto und ohne
eigenen Dienst:

```
Mailserver ──(Web Push, verschlüsselt)──▶ Push-Server, z. B. ntfy
                                              │
Handy: Verteiler-App (ntfy) ◀─────────────────┘
          └─▶ PushReceiver ─▶ PushJobs ─▶ Core::push_received ─▶ Abgleich ─▶ Meldung
```

- **Kern** (`crates/mail-core/src/push.rs`): meldet das Handy per JMAP
  `PushSubscription` an (RFC 8620 §7.2, nur `EmailDelivery`), bestätigt,
  verlängert, meldet ab und gleicht nach einem Klingeln den Eingang ab.
- **App** (`apps/android/…/push/`): `Pushes.refresh()` stellt den Sollzustand
  her und läuft beim Öffnen, bei jeder Änderung und einmal am Tag. Netzarbeit
  liegt in `PushJobs` (JobScheduler), weil Android 15 einer App im Hintergrund
  das Netz sperrt, einem laufenden Auftrag aber nicht.
- **Verschlüsselung** macht der UnifiedPush-Connector (Tink). Der Push-Server
  sieht, wann etwas ankommt, aber weder Absender noch Inhalt. Auch der
  entschlüsselte Inhalt sagt nur „es gibt Neues“.
- **Abgemeldet** wird beim Ausschalten, vor dem Entfernen des Kontos und wenn
  der Verteiler verschwindet. Wird die App deinstalliert, läuft die Anmeldung
  beim Server aus (Stalwart: 7 Tage).

Grenzen (gemessen mit Stalwart 1.2.4 und 0.16.13, 24.12.2026):

- Der Push-Server braucht `https` und eine öffentliche Adresse. Stalwart lehnt
  private Adressen und das Tailnet (100.64.0.0/10) ab.
- Stalwart schickt je Konto höchstens eine Bestätigung pro Minute und
  verschluckt die nächste manchmal. Bleibt sie aus, meldet sich die App nach
  2, 4, 8 … Minuten neu an, auch geschlossen.
- Stalwart vor 0.16.14 will die Schlüssel mit `=` am Ende und schickt den
  Inhalt als base64. Beides ist berücksichtigt; auf dem Gerät geprüft ist 1.2.4.
- Der Verteiler muss im Hintergrund laufen dürfen. ntfy ohne Ausnahme von der
  Akku-Optimierung bekommt nach einem Neustart keine Verbindung (API 36:
  `Background started FGS: Disallowed`); ntfy fragt danach, wenn man es
  öffnet. Kommt zweimal keine Bestätigung an, sagen die Einstellungen das.
- „Beenden erzwingen“ in den Android-Einstellungen hält auch Push auf, bis
  die App wieder geöffnet wird.

**Nachstellen im Emulator:** Stalwart und ntfy brauchen TLS und müssen
einander über eine Adresse erreichen, die Stalwart nicht für privat hält. Die
Test-CA gehört nur in den Conscrypt-Speicher des Emulators
(`/apex/com.android.conscrypt/cacerts`): Liegt sie auch in
`/system/etc/security/cacerts`, gilt sie als öffentlich, und die Prüfung
scheitert ohne Sperrdaten mit `Revoked`.
