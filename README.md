# RustyMail

Ein eigener Mail-Client für Desktop und Mobile. GitHub: `bastianhenneberg/rustymail`. Rust-Kern, native
Oberflächen.

Diese App steht **für sich**. Sie hat nichts mit `peppermint/mailbox` zu tun:
Das Paket bleibt, wo es ist, und bedient die Online-Produkte weiter. Hier gibt
es keine Mitte, keine Zuweisung und keine Werkzeugleiste aus einem fremden
System. Auf Arbeitsplätzen läuft RustyMail allein, ohne lokales nanohive
(Bastian, 22.12.2026; Näheres in `CLAUDE.md`).

## Aufbau

```
crates/mail-core     Fassade: Befehle rein, Ansichten raus, Ereignisse hoch
crates/mail-proto    IMAP/SMTP und JMAP hinter EINEM Vertrag
                     (Kennungen sind Zeichenketten — JMAP hat keine UIDs)
crates/mail-store    SQLite: Schema, Wanderungen, FTS5-Suche
crates/mail-sync     Abgleich: UIDVALIDITY, CONDSTORE, Warteschlange
crates/mail-crypto   S/MIME und OpenPGP
crates/mail-provenance Absenderprüfung für nanohive-mail: Beweist eine Mail ihre Herkunft?
                     (ohne Abhängigkeiten; nicht die Regel der Bilderfreigabe)
crates/mail-fetcher  Neue Mails genau einmal weiterreichen, von genau einem Gerät, und Antworten
                     als Entwurf ablegen (für nanohive-mail; ohne Kern und ohne Datenbank)
crates/mail-texts    Alle Texte, die ein Mensch liest, deutsch und englisch, für alle drei Apps
                     (Abschnitt „Übersetzungen“)
crates/mail-tasks    Aufgaben aus der Wabe über ihren Socket: Verbindung, Listen, Zustände, ohne Oberfläche
                     (Desktop; Abschnitt „Aufgaben aus der Wabe“)
crates/mail-html     Originalansicht für HTML-Mails: Blitz (Stylo, Taffy, Parley),
                     CPU-Raster in Kacheln, ohne Netz (Desktop; Mobil entscheidet später)
bindings/mail-ffi    UniFFI-Hülle für iOS und Android (staticlib + cdylib)
apps/desktop         GPUI-Oberfläche mit gpui-kit (Binary: `rustymail`): Linux, macOS, Windows aus einem Binary
```

Der Desktop linkt `mail-core` direkt — eine FFI-Grenze gibt es nur zu Swift
und Kotlin.

Die Desktop-Oberfläche ist zugleich der **Pilot für GPUI** (Zed) mit
gpui-kit (Longbridge): Was sich hier bewährt oder nicht, entscheidet mit,
ob andere eigene Desktop-Werkzeuge folgen. Bis Dezember 2026 war es Iced;
der Kern war davon nie berührt, und der Wechsel betraf nur `apps/desktop`.
Drei Dinge, die man beim Arbeiten daran wissen muss:

- Der Kern ist tokio-Code, GPUI hat einen eigenen Ausführer. Kernaufrufe
  laufen deshalb auf einer tokio-Laufzeit im Hintergrund (`Postfach::im_kern`),
  die Oberfläche wartet nur auf das Ergebnis.
- GPUI wertet unter Linux die Stärke-Achse **variabler Schriften** nicht aus.
  Mit Adwaita Sans (Vorgabe unter GNOME/Omarchy) gäbe es keinen Fettdruck;
  die App wählt dort eine Schrift mit eigenem Fett-Schnitt.
- `gpui-kit` ist exakt festgeschrieben (`=0.13.0`). Vor 1.0 bricht jede
  Unterversion die API — ein Update ist eine bewusste Änderung, kein
  `cargo update`.

| Plattform | Oberfläche |
|---|---|
| Linux, macOS, Windows | GPUI + gpui-kit (selbst gezeichnet, keine WebView) |
| iOS | SwiftUI |
| Android | Compose |

## Bauen

```sh
cargo test                      # Kern und Speicher, braucht nichts weiter
cargo run -p rustymail-desktop  # Desktop-App
```

Der Kern baut **ohne NDK, ohne Xcode und ohne JVM**, und das soll so bleiben:
Es ist der Unterschied zwischen „ich kann die Logik prüfen" und „ich erfahre
nach 15 Minuten Cloud-Build, ob sie stimmt".

### Kein Test erreicht einen fremden Rechner

Jeder Testbau (`test-support`; `cargo test` schaltet es in allen Kisten ein,
die Verbindungen öffnen) spricht nur mit dem eigenen Rechner. Alles andere
lehnt er ab, bevor ein Name aufgelöst wird, und nennt den Host:
`test build: refused to connect to mail.example.org; …`. Der Wächter steht in
`crates/mail-proto/src/test_net.rs`; im Release-Bau gibt es ihn nicht (#11844).

Einen Testserver gibt man ausdrücklich frei: mit
`RUSTYMAIL_TEST_HOSTS=host1,host2` vor dem Start, auch bei einer App im
Testbau, oder im Test mit `mail_proto::test_net::allow_host`. Die ignorierten
Tests geben den Server frei, den man ihnen in ihrer eigenen Variable nennt. Im
Android-Testbau gilt auch `10.0.2.2`, der Rechner hinter dem Emulator.

Erfundene Adressen und Hosts enden auf `.example`, `.invalid`, `.test` oder
heißen `example.com`/`.org`/`.net` (RFC 2606). `beispiel.de` gehört jemandem.

### Gegen einen echten IMAP-Server testen

Die Protokollschicht wird gegen **GreenMail** im Container geprüft, nicht
gegen ein Produktiv-Postfach. Dort liegt Kundenpost, und ein Test, der
Flaggen setzt und verschiebt, hat darin nichts zu suchen:

```sh
docker run -d --name rustymail-greenmail -p 3025:3025 -p 3143:3143 -p 3993:3993 \
  -e GREENMAIL_OPTS='-Dgreenmail.setup.test.all -Dgreenmail.users=test:geheim@localhost -Dgreenmail.hostname=0.0.0.0' \
  greenmail/standalone:latest

# Testpost einliefern (SMTP, Klartext auf 3025) — siehe docs/testpost.py
cargo test -p mail-proto --features test-support -- --ignored
cargo test -p mail-core --test account_against_greenmail -- --ignored
```

Der LOGIN-Name ist **`test`**, nicht `test@localhost` — GreenMail legt den
Nutzer unter der Adresse an, nimmt aber nur den Teil davor als Anmeldenamen.

GreenMail stellt sich sein Zertifikat selbst aus. Damit das nicht zu einem
dauerhaften Loch führt, liegt der ungeprüfte TLS-Weg hinter dem Feature
`test-support` und in einem eigenen Modul (`crates/mail-proto/src/tls.rs`) —
in einem Release-Build existiert dieser Code nicht. Eine Flagge an einer
Funktion hätte gereicht, um ihn versehentlich zu setzen; ein Feature muss
jemand in eine `Cargo.toml` schreiben.

Der lückenlose Eingang (`mail_fetcher::inbox`) hat eigene Container, weil sein
Test GreenMail zurücksetzt. Aufruf im Kopf von
`crates/mail-core/tests/eingang_gegen_server.rs`.

### Gegen einen echten Server testen

Ein Container zeigt nicht alles. Gegen die eigene Maschine
(`mail.peppermint-digital.com`) laufen die Prüfungen, die GreenMail nicht
hergibt: ein echtes Zertifikat gegen den Vertrauensspeicher des Systems,
SPECIAL-USE-Merkmale (daran ist am 12.11.2026 ein stiller Fehler
aufgefallen), die Aufforderungsform von XOAUTH2, der STARTTLS-Aufstieg und
eine SMTP-Einlieferung, die wirklich zustellt.

Dafür gibt es ein **eigenes Testpostfach** — nie ein benutztes, denn die
Tests verschicken, verschieben und setzen Flaggen. Zugangsdaten in AI Brain
unter „rustymail-test@peppermint-digital.com".

```sh
RUSTYMAIL_TEST_HOST=mail.peppermint-digital.com \
RUSTYMAIL_TEST_USER=rustymail-test@peppermint-digital.com \
RUSTYMAIL_TEST_PASS=… \
  cargo test -p mail-core --test round_trip_against_stalwart -- --ignored --nocapture
# Derselbe Rundlauf über JMAP (Lesen, EmailSubmission, Email/import):
RUSTYMAIL_TEST_PROTOKOLL=jmap … cargo test -p mail-core --test round_trip_against_stalwart -- --ignored --nocapture

RUSTYMAIL_IMAP_HOST=… RUSTYMAIL_IMAP_USER=… \
  cargo test -p mail-proto --test xoauth2_against_stalwart -- --ignored
RUSTYMAIL_SMTP_HOST=… \
  cargo test -p mail-proto --test starttls_against_stalwart -- --ignored
```

### JMAP gegen Stalwart testen

GreenMail spricht kein JMAP. Für die zweite Erfüllung des Vertrags läuft ein
zweiter Container:

```sh
docker run -d --name rustymail-stalwart -p 18080:8080 \
  -v rustymail-stalwart-daten:/opt/stalwart stalwartlabs/stalwart:latest

# Das Startkennwort steht EINMALIG im Protokoll:
docker logs rustymail-stalwart | grep -A3 password

RUSTYMAIL_STALWART_PASSWORT=… \
  cargo test -p mail-proto --test jmap_against_stalwart -- --ignored
```

Testpost legt man dort über JMAP selbst ab (`Blob/upload` + `Email/import`) —
siehe `docs/jmap_testpost.py`. Über SMTP ginge es auch, verlangt aber eine
eingerichtete Domain.

### Bindings erzeugen

Die vollständige Anleitung für iOS und Android steht in [docs/MOBIL.md](docs/MOBIL.md).

```sh
cargo build -p mail-ffi --release
cargo run -p mail-ffi --bin uniffi-bindgen -- generate \
    --library target/release/libmail_ffi.so \
    --language kotlin --out-dir bindings/kotlin/generated
```

`uniffi-bindgen` liegt absichtlich **im Projekt** und wird nicht global
installiert: Eine Fassung, die nicht zur `uniffi`-Abhängigkeit passt, erzeugt
Bindings, die kompilieren und zur Laufzeit falsch liegen.

## Konto ohne Fenster einrichten (Desktop)

```sh
rustymail konto-einrichten <datei>   # Datei mit Rechten 600
```

Tut dasselbe wie „+ Konto hinzufügen“, braucht aber nur Datenverzeichnis und
Schlüsselbund, kein Display. Die Datei hat `schluessel=wert`-Zeilen: `adresse`,
`protokoll` (`imap`/`jmap`), `host` und `passwort` sind Pflicht;
`beschriftung`, `absendername`, `port`, `benutzer`, `verschluesselung`
(`tls`/`starttls`), `jmap_sitzung`, `smtp_host` und `smtp_port` gelten wie im
Formular. Geprüft wird zuerst: Scheitert die Anmeldung oder gibt es die Adresse
schon, ändert sich nichts. Das Passwort steht in keiner Ausgabe; die Datei
danach selbst löschen (`shred -u`). Eine laufende App zeigt das Konto erst nach
dem Neustart.

```sh
rustymail konto-passwort <datei>     # Datei mit Rechten 600
```

Erneuert nur das Passwort eines bestehenden Kontos, wie „Neues Passwort“ im
Formular. Die Datei hat genau zwei Zeilen, `adresse=` und `passwort=`. Auch
hier wird zuerst mit dem neuen Passwort angemeldet; klappt das nicht, bleibt
das alte im Schlüsselbund. Eine laufende App danach neu starten. Konten mit
Browser-Anmeldung haben kein Passwort und werden abgelehnt.

## Übersetzungen

RustyMail spricht Deutsch und Englisch. Jeder Text, den ein Mensch liest, steht
in `crates/mail-texts/texts/*.toml`, beide Sprachen nebeneinander. Daraus
entstehen die Rust-Funktionen, Androids `strings.xml` und für iOS
`Localizable.xcstrings` samt `T.swift`. Im Code steht kein fester Text.

**Einen Text anlegen.** Der Eintrag kommt in die Datei des Teils, der ihn zeigt:

| Datei | Für |
|---|---|
| `shared.toml` | mehr als eine App; `on` nennt sie: `["desktop", "android", "ios"]` |
| `desktop.toml`, `android.toml`, `ios.toml` | genau diese App |
| `core.toml` | den Kern (`mail-core`) |
| `details.toml` | die Gründe aus den tieferen Kisten (`mail-proto`, `mail-ai` …) |

```toml
[attach_file_unreadable]            # snake_case, englisch, über alle Dateien eindeutig
de = "„{name}“ ließ sich nicht lesen: {reason}"
en = "“{name}” could not be read: {reason}"
note = "Where it stands, for whoever translates."   # freiwillig

[thread_count]                      # Mehrzahl: `one` und `other` in beiden Sprachen
de.one = "{count:n} Gespräch"
de.other = "{count:n} Gespräche"
en.one = "{count:n} conversation"
en.other = "{count:n} conversations"
```

`{name}` ist Text, `{count:n}` eine Zahl. Ganze Sätze anlegen, keine Stücke zum
Zusammensetzen: Im Englischen steht das Verb woanders.

**Neu erzeugen** und die erzeugten Dateien mit einchecken, nie von Hand ändern:

```sh
TEXTS_WRITE=1 cargo test -p mail-texts   # schreibt
cargo test -p mail-texts                 # prüft
```

**Im Code:** Rust `mail_texts::attach_file_unreadable(name, reason)`, Android
`stringResource(R.string.…)` oder `pluralStringResource(R.plurals.…)`, iOS
`T.attachFileUnreadable(name, reason)`. Den Satz zu einem Fehler des Kerns liefert
`core_error_text`, auf allen Plattformen derselbe.

**Fertige Bausteine (Desktop).** gpui-component schreibt eigene Texte, etwa das
Kontextmenü im Eingabefeld, und kennt kein Deutsch. `component_texts.rs` reicht
ihm unsere über `rust-i18n` hinein (dessen vorgesehener Weg, ohne Fork). Benutzt
die App eine neue Komponente, kommt ihre Gruppe aus `NOT_USED` heraus; der Test
nennt dann die fehlenden Texte.

**Was darüber wacht:** `cargo test -p mail-texts` wird rot, wenn eine Sprache oder
ein Platzhalter fehlt, wenn Erzeugtes veraltet ist oder wenn irgendwo im Code ein
fester Nutzertext steht (`no_fixed_user_text`). Deutsch erkennt der Sucher auch
an den Wörtern der toml-Dateien; ein einzelnes kleingeschriebenes Wort hält er
für eine Kennung. Was bleiben muss, etwa ein gespeicherter Name, bekommt
`// i18n: keep — <Grund>` auf die Zeile.

### Welche Sprache gilt

Auf Android und iOS entscheidet die Systemsprache: die erste deutsche oder
englische in der Liste des Geräts, sonst Deutsch.

Die Desktop-App spricht Deutsch, solange niemand eine Sprache wählt (Bastian,
23.12.2026: „Deutsch (Empfohlen)“) — auch auf Rechnern mit `LANG=en_US`. In
Einstellungen → Darstellung gibt es „Automatisch (System)“, „Deutsch“ und
„English“; „Automatisch“ folgt der Sprachliste des Systems und ist eine Wahl,
nicht die Vorgabe. Die Wahl steht in der Datei `language` im Datenverzeichnis
(`auto`/`de`/`en`) und wirkt sofort. Fehlt die Datei, gilt
`language_choice::DEFAULT` (Deutsch). Die Kommandozeile (`konto-einrichten`,
`konto-passwort`) folgt derselben Wahl.

## Aufgaben aus der Wabe (Desktop)

Ganz links schaltet eine schmale Leiste das ganze Fenster zwischen Mail und Aufgaben um
(Strg+1, Strg+2). Darüber, was man sieht, entscheidet eine Wahl für beides: „Alle“, „Privat“
oder „Geschäftlich“. An den Hinweisen auf neue Mails ändert die Wahl nichts: Sie kommen von allen
Konten, auch von denen, die sie gerade ausblendet.

Die Aufgaben liegen in der **Wabe**, nicht bei RustyMail. `mail-tasks` spricht mit ihrem Socket;
die Fassung steht in `Cargo.toml` (öffentlicher Tag, mit Commit). Was eine Wabe kann, sagt sie
beim Hallo (`features`). RustyMail zeigt nur, was sie kann, und sagt sonst, was fehlt. Fehlt die
Wabe ganz, geht Mail unverändert weiter.

Ab Wabe 0.15.0 (`spaces_2`) gibt es zwei getrennte Bereiche, privat und geschäftlich, jeder mit
eigenen Listen und eigenem Schalter „Dringlichkeit“. RustyMail findet sie über ihren Zweck
(`purpose`), nie über den Namen. Eine Aufgabe ohne Liste kommt in die Grundliste des Bereichs; die
legt die Wabe selbst an. Aufgaben und Listen lassen sich ziehen: in der Liste, wenn sie von Hand
geordnet ist, und auf eine andere Liste desselben Bereichs. Den Platz rechnet die Wabe aus. Über
die Grenze der Bereiche geht nichts. Mit 0.14.0 gibt es nur die privaten Aufgaben, ohne Ziehen.

**Einrichten.** Das Arch-Paket legt die Wabe in `/usr/lib/rustymail/wabe` bei, nicht in den `PATH`.
Beim Start fragt RustyMail deren `install.sh --check` und richtet sie ohne Klick ein oder hebt sie:
für diesen Benutzer, ohne Root, nie abwärts. Der Knopf „Installieren“ oder „Aktualisieren“ steht nur
da, wenn das nicht geklappt hat. Gehört die Wabe der Paketverwaltung, läuft schon eine neuere oder
eine von anderswo (etwa aus `~/.cargo/bin`), bleibt sie unberührt, und RustyMail nutzt sie. Ein Bau
aus `cargo` hat keine Beilage und ruft nie einen Installer. Anmelden kann nur ein Mensch im
Terminal: `wabe login`.

**Nie gegen die echte Wabe testen.** Mit `test-support` nimmt RustyMail nur einen Socket und eine
Beilage unter dem Temp-Ordner. `cargo test` prüft gegen einen Ersatz. Gegen einen echten Dienst der
gepinnten Fassung, in eigenen Ordnern, prüft ein eigener Lauf, nach jeder Änderung an `mail-tasks`
oder am Pin:

```sh
cargo test -p mail-tasks --features real-wabe
```

Er steht für sich, weil die Kiste `wabe` die Stufe `trace` ausbaut. Im gemeinsamen Lauf wäre der Test
taub, der im Log nach Passwörtern sucht (`no_secret_in_log`). Für ein Fenster:

```sh
export TMPDIR=/var/tmp/probe XDG_RUNTIME_DIR=$TMPDIR/run XDG_DATA_HOME=$TMPDIR/data \
       XDG_STATE_HOME=$TMPDIR/state XDG_CONFIG_HOME=$TMPDIR/conf
wabe serve &                                  # die eigene, in diesen Ordnern
RUSTYMAIL_WABE_BUNDLE=$TMPDIR/beilage rustymail   # nur wer die Einrichtung prüft
```

Wer von einem Agenten gestartet wird, darf die Aufgaben nicht sehen; das gilt auch für RustyMail.

**Paket bauen.** `packaging/arch/bauen.sh` baut die Wabe aus dem gepinnten Commit mit deren eigenem
Bauskript, damit jedes Paket dieselben Bytes beilegt. Ist sie schon gebaut
(`bau release <wabe-baum> wabe`), nimmt das Skript das Archiv:
`RUSTYMAIL_WABE_ARCHIV=…/wabe-<commit>.tar.zst packaging/arch/bauen.sh`.

## Browser-Anmeldung (Google und Microsoft)

Gmail und Outlook/Microsoft 365 nehmen kein gewöhnliches Passwort. Die
Kontoeinrichtung bietet dafür „Mit Google anmelden" und „Mit Microsoft
anmelden": Browser auf, zustimmen, fertig — ohne App-Passwort und ohne
Serverangaben. Dahinter steckt OAuth 2.0 mit PKCE und Rückkehr auf den eigenen
Rechner (RFC 8252).

**Wo die Kennungen eingetragen werden:** in den drei Konstanten am Anfang von
`crates/mail-core/src/registrierung.rs`, und nur dort. Eine Umgebungsvariable
gleichen Namens **beim Bauen** geht vor:

| Konstante / Variable | Woher |
|---|---|
| `GOOGLE_KENNUNG` / `RUSTYMAIL_GOOGLE_KENNUNG` | Client-ID |
| `GOOGLE_GEHEIMNIS` / `RUSTYMAIL_GOOGLE_GEHEIMNIS` | „Client-Secret" der Desktop-App |
| `MICROSOFT_KENNUNG` / `RUSTYMAIL_MICROSOFT_KENNUNG` | Anwendungs-ID (Client) |

Geheim ist davon nichts: Die Werte stecken in jedem ausgelieferten Programm.
Fehlt eine Kennung, sagt der Knopf das, und alles andere geht weiter.

**Registrieren bei Google** (Google Cloud Console, „Google Auth Platform"):
Client vom Typ **Desktop-App**; Bereich `https://mail.google.com/`, dazu
`openid` und `email`. Eine Umleitungsadresse wird dort nicht eingetragen. Zwei
Dinge entscheiden, ob es bei fremden Leuten funktioniert: Solange die App auf
„Testing" steht, verfällt jede Anmeldung nach 7 Tagen, und es kommen höchstens
100 Nutzer hinein. Und `https://mail.google.com/` ist ein „restricted scope" —
für alle gibt ihn Google erst nach einer Prüfung frei, zu der eine jährliche
Sicherheitsprüfung (CASA) gehören kann.

**Registrieren bei Microsoft** (Entra → App-Registrierungen): Kontotypen
„beliebiges Organisationsverzeichnis **und persönliche Microsoft-Konten**";
Plattform „Mobile- und Desktopanwendungen" mit der Umleitung
`http://localhost` (ohne Port — den übergeht Microsoft beim Vergleich).
**Kein** Clientgeheimnis anlegen.
Berechtigungen: `IMAP.AccessAsUser.All`, `SMTP.Send`, `offline_access`,
`openid`, `email`, `profile`. Firmen können IMAP, SMTP AUTH oder fremde Apps
für ihre Leute sperren; dann hilft nur deren Verwaltung.

**Wo die Token liegen.** Im Tresor das Refresh-Token, das Zugriffstoken nur im
Speicher, in der Datenbank keines. Der Kern erneuert fünf Minuten vor Ablauf
und einmal, wenn der Server ein Token ablehnt. Sagt der Anbieter, der Zugriff
sei widerrufen, steht das Konto auf `Gesundheit::AnmeldungNoetig`, und die
Oberfläche zeigt „Neu anmelden".

**Auf allen Plattformen derselbe Weg.** Der Kern liefert die Anmelde-Adresse
(`Kern::anmeldung_beginnen`), lauscht mit `Rueckweg` kurz auf dem eigenen
Gerät und nimmt die Rückkehr-Adresse entgegen (`Kern::anmeldung_abschliessen`).
Auch Android und iOS kehren über `http://localhost:<port>` bzw.
`http://127.0.0.1:<port>` zurück — deshalb reicht bei Microsoft die eine
Umleitung `http://localhost` und bei Google der eine Client „Desktop-App".
Ein eigenes Adress-Schema gibt es auf den Handys nur, um die App danach
wieder nach vorn zu holen (Android: Custom Tab, iOS:
`ASWebAuthenticationSession`); den Code trägt es nicht. Eigene Android-/iOS-
Clients ginge es bei Google nur noch über deren SDK: Für Android hat Google
eigene Schemata und Loopback abgeschaltet, Desktop-Clients behalten Loopback
(https://developers.google.com/identity/protocols/oauth2/native-app).

Im Testbau der Handys (`test-support`) stellt eine Datei `testanbieter.json`
im Datenverzeichnis (Android) oder die Umgebungsvariable
`RUSTYMAIL_TESTANBIETER` mit demselben Inhalt (iOS-Oberflächentest) beide
Anbieter auf `docs/oauth_testanbieter.py` um:
`{"dienst": "http://10.0.2.2:4790", "imap": ["10.0.2.2", 3993], "smtp": ["10.0.2.2", 3465], "benutzer": "original"}`.

**Ohne Registrierung durchspielen:** `docs/oauth_testanbieter.py` ahmt den
Anbieter nach, das Postfach ist GreenMail. Nur mit `--features test-support`.
GreenMail nimmt als XOAUTH2-Token das Passwort des Nutzers:

```sh
cargo test -p mail-core --test oauth_against_greenmail -- --ignored --test-threads=1
```

## Eingang ab einer Stelle (für Dienste)

`mail_fetcher::inbox` liefert einem Dienst ohne Fenster jede neue Mail des
Eingangs, auch nach langer Pause. Neben `neue_post` gibt es das, weil jenes
beim ersten Abgleich schweigt und der Abgleich nur das neueste Fenster liest.
Die Apps benutzen es nicht, und es ist nicht über UniFFI exportiert; benutzt
wird es von nanohive-mail auf dem Server.

Der Dienst hält eine `InboxPosition` und speichert sie selbst; die Datenbank
der App bleibt unberührt. Sie trennt, bis wohin der Server befragt ist
(`cursor`), was davon noch aussteht (`pending`) und was erledigt ist
(`known`). Eine Runde ohne neue Post kostet rund 600 Byte, gleich wie voll
der Eingang ist (IMAP: ein `EXAMINE`; JMAP: ein `Email/changes`). Nummeriert
der Server neu (UIDVALIDITY), erkennt die Kiste erledigte Mails an ihren
Kopfzeilen wieder.

## Entwürfe und Signatur

Wer schreibt, verliert nichts. Die Schreibmaske sichert still: nach einer
Pause im Tippen (0,8 s, spätestens alle 5 s) auf dieses Gerät, nach 10 s Ruhe
und beim Schließen auch zum Server, in den Ordner mit der Rolle Entwürfe.
Schließen fragt nicht; was in der Maske stand, liegt danach dort. „Verwerfen"
ist ein eigener Knopf. Eine Antwort, in der niemand etwas geschrieben hat, wird
kein Entwurf. Ein Klick auf eine Zeile in „Entwürfe" öffnet die Maske wieder,
auch für Entwürfe von anderen Geräten und Programmen.

**Maßgeblich ist die Fassung auf dem Gerät** (Tabelle `drafts`). Sie
übernimmt beim ersten Sichern alles, was sie von der beantworteten Mail
braucht (Bezug, Kette, weitergeleitete Anhänge). Wer eine Woche später
weiterschreibt, hat das Original vielleicht längst archiviert. Gesendet wird
aus dieser Fassung (`Kern::entwurf_senden`); danach ist der Entwurf weg.

**Beim Server** ist jede Fassung eine neue Nachricht (IMAP `APPEND` mit
`\Draft`, JMAP `Email/set` mit `$draft`). Ersetzen heißt: erst die neue
ablegen, dann die alte endgültig löschen. Bricht es dazwischen ab, liegen kurz
zwei da, aber nie keine. Gelöscht wird nur, was nachweislich die eigene Kopie
ist: über UID und UIDVALIDITY (bei IMAP `UID EXPUNGE`, ohne UIDPLUS nur, wenn
nichts Fremdes zum Löschen vorgemerkt ist) oder über eine Message-Id, die
dieses Gerät für genau diese Fassung vergeben hat
(`entwurf.<id>.<einmalig>@rustymail`). Was liegen blieb, holt jeder Abgleich
nach. Hat der Server keinen Entwürfe-Ordner, legt der Kern „Drafts" an.

**Grenzen:** Adressen, die noch nicht fertig getippt sind, fehlen in der Kopie
beim Server; auf dem Gerät stehen sie.

## Papierkorb leeren (#12027)

Im Papierkorb steht über der Liste „Papierkorb leeren“ (Desktop, Android, iOS);
ist er leer, fehlt der Knopf. Zwei Aufrufe im Kern, dazwischen liegt die Rückfrage:

1. `Core::trash_contents` fragt den **Server**, was im Papierkorb liegt, auch
   Mails, die hier nie geladen wurden. Diese Zahl steht in der Rückfrage.
2. `Core::empty_trash` löscht **genau diese** Mails endgültig, in Paketen zu 200.
   Was danach ankommt, bleibt. Lokal geht eine Zeile erst, wenn der Server die
   Löschung bestätigt hat.

- Der Kern prüft selbst, dass der Ordner der Papierkorb ist.
- Nur mit Verbindung: Ohne Netz kommt ein Fehler, nichts wandert in die Warteschlange.
- Was hier schon aus dem Papierkorb geholt ist und beim Server noch wartet,
  bleibt. Wartet ein „Rückgängig“, wird gar nicht gelöscht.
- JMAP: Liegt eine Mail auch in einem anderen Ordner, verliert sie nur den Papierkorb.
- Unterordner des Papierkorbs bleiben, wie sie sind.

Test gegen echte Server: `crates/mail-core/tests/trash_against_servers.rs`, nur
gegen einen eigenen Wegwerf-Container.

## Abholen für Dienste: `mail-fetcher` (#11681, #11720)

Mail-Technik für einen Dienst ohne Fenster, als eigene Kiste, damit er sie
nehmen kann, ohne den Kern mitzubauen. Heute ist das nanohive-mail auf dem
Server: Es bindet `mail-fetcher`, `mail-provenance` und `mail-proto` per git-rev
ein, deren öffentliche Schnittstelle deshalb stabil bleibt. Gebaut wurde sie
für den Dienst `rustymail-kanal`, der mit der lokalen nanohive-Anbindung am
22.12.2026 entfernt wurde (#11755). Sie
hängt an `mail-proto`, nicht an `mail-core` oder SQLite, und kennt nanohive
nicht. `mail-core` benutzt sie, nicht umgekehrt. Über die FFI-Grenze geht nichts
davon.

**Die Kiste entscheidet, der Dienst speichert** (`rules.rs`). Vor jedem Versuch
fragt der Dienst `Rules::may_hand_over`. Sie prüft die Marke, hinterlegt den
Übergabestand und gibt eine `Permit` für genau diesen einen Versuch. Danach
meldet er, wie er ausging. Gespeichert wird über das Merkmal `Store`: Stelle,
offene Mails, was unterwegs ist. Ein Versuch muss nach `MAX_HANDOVER`
(85 Sekunden) enden, sonst stimmt die Wartezeit beim Übernehmen nicht.

**Ein- und ausschalten** (`switch.rs`). Marke setzen, übernehmen samt Vorgängern
und Wartezeit, und alles zurücknehmen, wenn das Speichern misslingt. Das Ergebnis
ist ein Typ; die Texte dazu schreibt der Dienst.

**Der Mailserver** (`mailbox.rs`). Jede Frage endet nach 90 Sekunden, ein großer
Lesevorgang nach 15 Minuten; nach jedem Fehler beginnt das Konto mit einer neuen
Verbindung. Aus Fehlertexten ist das Passwort entfernt.

**Antwort ablegen** (`draft.rs`). Eine freigegebene Antwort landet genau
einmal in „Entwürfe“ beim Server, mit Signatur und Bezug. Die Message-ID ist
`nanohive-<Aktions-Id>@rustymail`; daran findet `presence` sie nach einem Absturz
wieder. Reißt die Verbindung beim Ablegen und der Entwurf ist nicht zu finden,
ist das Ergebnis `Unclear`. Ein zweites Mal abgelegt wird nie. Gesendet wird hier
nichts. Die Kiste baut nur Text.

**Marke** (`claim.rs`). Sie sagt, welches Gerät ein Konto abholt, und liegt als
private Notiz am Konto (IMAP METADATA, RFC 5464, Eintrag
`/private/vendor/rustymail/abholer`). Im Postfach erscheint nichts, kein Ordner
und keine Nachricht. Das ist Bastians Entscheidung vom 20.12.2026.

- `Rules` fragt `claim::is_valid` **vor jeder Runde und unmittelbar vor jeder
  Übergabe**. Das Protokoll kennt kein „nur schreiben, wenn leer“: Schalten zwei
  Geräte gleichzeitig ein, gilt, wer zuletzt schrieb, und das andere merkt es
  erst bei dieser Frage.
- **Übergabestand** (`handover_state.rs`, #11714). Neben der Marke hinterlegt
  jedes Gerät unter `stand-<Kennung>`, was es schon weitergab: die UIDVALIDITY,
  die nächste UID, offene UID-Bereiche und die UIDs, bei denen es unklar ist.
  Sonst steht nichts darin. Die Marke selbst wird nach dem Setzen nie neu
  geschrieben; sonst könnte das alte Gerät die des neuen überschreiben. Wer
  übernimmt, nennt in seiner Marke die Vorgänger (`vorgaenger`, höchstens vier).
  Marken ohne das Feld bleiben lesbar.
- Kann der Server kein METADATA, gibt es keine Marke: Stand `Unknown`,
  `claim::is_valid` sagt ohne Kennung immer ja. Das gilt auch für jedes JMAP-Konto.
  Hat ein Gerät eine Kennung und der Server plötzlich kein METADATA mehr, ist
  das ein Fehler, kein Ja.
- Ein Fehler heißt nie „aus“ und nie „kann nicht“. Dann wird nichts
  weitergereicht.

Tests: in der Kiste selbst.

## Formatiert schreiben (#11452)

Der Text einer Mail ist ein **Schreibdokument** des Kerns
(`mail_core::schreibdokument`): Blöcke (Absatz, Überschrift 1–3, Listenpunkt
mit Ebene, Zitat, Bewahrt) aus Läufen (Text mit Fett, Kursiv, Unterstrichen,
Durchgestrichen, Verweis, Farbe, Größe — oder ein Bild per `cid:`), Ausrichtung
je Block. Aus ihm macht der Kern HTML (`als_html_koerper`), die Textfassung
(`als_text`: Listen „- “/„1. “, Verweise „Text <url>“, Zitate „> “) und
umgekehrt aus HTML ein Dokument (`aus_html`; eingefügtes HTML erst bereinigt:
`aus_html_einfuegen`). Die Oberflächen erzeugen kein HTML selbst.

Was das Modell nicht abbilden kann — Tabellen, Spalten-Layout —, wird nicht
zerlegt, sondern bleibt als Block **Bewahrt** mit seinem bereinigten HTML
erhalten: im Editor gestrichelt umrandet, nicht bearbeitbar, als Ganzes
löschbar. So geht eine Outlook-Signatur unverändert hinaus, und niemand
verliert still ihre Gestaltung.

**Versand:** formatiert `multipart/alternative` (Textfassung + HTML), Bilder im
Text und Signaturbilder in `multipart/related` mit `cid:`, Anhänge außen in
`multipart/mixed`. Antworten und Weiterleitungen zitieren das Original als
Dokument (eine Zitatebene tiefer, Bilder des Originals als „[alt]“); die
Signatur steht über dem Zitat. **Nur Text** je Mail (Schalter über dem Feld)
geht als reiner `text/plain`; wie neue Mails beginnen, stellt jedes Konto ein
(„Neue Mails schreiben: Formatiert / Nur Text“, `Kern::schreibweise_setzen`).

**Entwürfe** tragen das Dokument: Die HTML-Fassung liegt in `drafts.html`,
eingefügte Bilder als Dateien mit `content_id` (`Kern::entwurf_bilder_ablegen`,
vor dem Sichern). Wieder geöffnet — auch von IMAP oder JMAP — entsteht
dasselbe Dokument; die Signatur kommt nicht doppelt zurück. Ein Entwurf aus
einem anderen Programm wird zum Dokument, statt seine Formatierung zu
verlieren.

**Desktop:** eigener Editor (`apps/desktop/src/editor/`) auf den
Textknoten von gpui-kit. Leiste über dem Text; Strg+B/I/U, Strg+K (Verweis),
Strg+Z / Strg+Umschalt+Z, Tab / Umschalt+Tab in Listen, Umschalt+Enter für
einen Zeilenumbruch im Absatz. Einfügen: HTML bereinigt (unter Wayland per
`wl-paste --type text/html` im Hintergrund, höchstens 500 ms — fehlt das
Programm, kommt Text), sonst ein Bild, sonst Text; Strg+Umschalt+V fügt immer
Text ein. Die Zeit vom Tastendruck bis zum gezeichneten Bild steht im
Protokoll unter `rustymail::editor` (Ebene debug).

**Kopieren aus der Leseansicht** (Desktop, #11971, #11988): Linux bekommt HTML
und Text in die Zwischenablage, GPUI kann dort nur Text. `formatted_copy/offering.rs`
nimmt den ersten Weg, den es gibt: Waylands `ext-data-control-v1`, das ältere
`wlr-data-control`, sonst X11. Der X11-Weg gilt auch für GNOME: Mutter hat kein
data-control, reicht X11-Kopien aber an Wayland-Programme weiter. Wo nichts davon
geht (etwa Weston), kommt nur Text. Prüfen auf einem echten Desktop: der
ignorierte Test `offer_reaches_other_programs`.

**iOS** (#11456): eigener Editor (`apps/ios/RustyMail/Editor/`) auf einer
`UITextView` mit TextKit 2 — `TextEditor` mit `AttributedString` kann erst ab
iOS 26 formatieren und kennt weder Anhänge (Bilder, bewahrte Blöcke) noch eine
eigene Leiste oder eigenes Einfügen. Die Wahrheit im Text sind eigene
Attribute (Blockform je Absatz, fett, kursiv, Farbe, Verweis); Schrift und
Absatzstil werden daraus abgeleitet, Listenzeichen und Zitatstriche zeichnet
ein eigenes Layoutfragment. Die Bearbeitungsregeln aus `bearbeiten.rs` sind in
`Bearbeitung.swift` nachgebaut (sie sind nicht exportiert); die Link-Prüfung
kommt aus dem Kern (`verweis_vervollstaendigen`). Leiste über der Tastatur
(rollt waagerecht), ⌘B/I/U/K. Einfügen: HTML über den Kern bereinigt, sonst
ein Bild, sonst Text. Bewahrte Blöcke stehen als **Schnappschuss** im Text:
eine WebView ohne JavaScript, ohne Speicher und ohne Netz (CSP
`default-src 'none'`, nur `data:`-Bilder) zeichnet sie einmal hinter der
Oberfläche, das Bild davon zeichnet TextKit (`Bewahrt.swift`). Eine lebende
WebView als Anhang-Ansicht zeigte TextKit 2 nicht verlässlich an; Hell/Dunkel
macht den Schnappschuss neu.
Messung: Startargument `-rm-messen` zeigt unter dem Text Median, p90 und
Maximum vom Tastendruck bis zum Bild. Die Signatur in den Kontoeinstellungen
nutzt denselben Editor („HTML einfügen …“, „Aus Datei laden …“).

**Android** (#11455): eigener Editor (`apps/android/.../schreiben/editor/`)
auf Compose-Bordmitteln (`BasicTextField` mit `TextFieldState` und
`OutputTransformation`), ohne Zusatzbibliothek. Das Modell (`Formtext.kt`)
hält Auszeichnung je Zeichen und Blockform je Zeile; `Umwandlung.kt` bildet
es verlustfrei auf das `Schreibdokument` ab — HTML entsteht nur im Kern.
Leiste über der Tastatur (rollt waagerecht), Link-Prüfung aus dem Kern
(`verweis_vervollstaendigen`). Einfügen: HTML über den Kern bereinigt, sonst
Text; Kopieren aus dem Editor gibt schlichten Text. Bewahrte Blöcke stehen
als eigene, nicht editierbare Karte (WebView wie das Signaturblatt) zwischen
den Textstrecken. Der Text steht im selben Rahmen wie An und Betreff und
füllt den Platz bis zur Leiste; leer steht „Nachricht“ darin
(`Nachrichtenfeld.kt`, #11622). „Formatiert / Nur Text“ je Mail im Menü ⋮; hat der Text
Formatierung, wird vorher gefragt.

**Signatur** je Konto in den Kontoeinstellungen, Text oder HTML. Sie steht
unter neuen Mails und bei Antworten und Weiterleitungen über dem Zitat, mit
dem Trenner „-- " (RFC 3676), an dem andere Programme sie erkennen.

Die **formatierte Signatur** (mit Logo) entsteht im selben Editor wie Mails
(`Kern::signatur_dokument_setzen`). Kommt sie fertig von anderswo — Outlook,
ein Generator, der Webdesigner —, lässt sie sich mit „HTML einfügen …“
einsetzen oder aus einer Datei laden und steht danach bearbeitbar im Editor;
Tabellen darin bleiben bewahrt (siehe oben). Beim Übernehmen bereinigt der Kern sie mit
derselben Bereinigung wie beim Lesen (kein Skript, kein Formular, keine
`on…`-Attribute, kein externes CSS, keine `expression()` oder festen
Positionen); Inline-Stile bleiben, an ihnen hängt die Gestaltung. Bilder
werden eingebettet: das Bild-Werkzeug des Editors, `data:`-Bilder, und fremde
`http(s)`-Bilder auf Wunsch einmal mit „Bilder übernehmen“. Grenzen: PNG,
JPEG oder GIF, höchstens 1 MB und 2000 Pixel je Seite; breiter als 600 Pixel
wird es kleiner angezeigt. Beim Versand bekommt jedes Bild zusätzlich
`max-width:100%;height:auto`, damit es auf schmalen Bildschirmen nicht
hinausläuft. Die Bilder liegen als Blob in der Datenbank
(`signature_images`), wie die Dateien eines Entwurfs.

Eine Mail mit HTML-Signatur geht als `multipart/alternative`: `text/plain`
mit der Textfassung der Signatur und `text/html` — der eigene Text als
einfaches HTML, die Signatur, das Zitat als `<blockquote>` —, die Bilder in
`multipart/related` mit `cid:`, Anhänge außen in `multipart/mixed`. Die
Kopie bei „Entwürfe“ hat dieselbe Form; wieder geöffnet kommt der Text ohne
die Signatur zurück, sie wird nicht doppelt. Im Schreibfenster steht sie als
Vorschau unter dem Text und lässt sich je Mail abschalten. Die Schnellantwort
und `senden()` ohne Entwurf tragen sie immer.

```sh
cargo test -p mail-core --test drafts_against_greenmail -- --ignored --test-threads=1
cargo test -p mail-core --test signature_against_greenmail -- --ignored
```

## Regeln, die nicht verhandelbar sind

**An der FFI-Grenze.** Keine Panik nach draußen — eine Panik über `extern "C"`
ist undefiniertes Verhalten, über JNI bringt sie die Laufzeitumgebung um; auf
dem Gerät sieht beides aus wie ein Absturz ohne Ursache. Deshalb gibt der Kern
Fehler zurück und hat kein `todo!()`.

**Grobkörnig schneiden.** Befehle rein, fertige Ansichten raus, Änderungen als
Ereignis. Keine Feldzugriffe: Ein `betreff(id)` wird pro Zeile einmal gerufen,
und bei 200 Zeilen sind das 200 Grenzübertritte für einen Bildschirm.

**Zugangsdaten nie im Kern.** Passwörter und Token liegen im Tresor der
Plattform — iOS Keychain, Android Keystore, auf Linux der Secret Service. Der
Kern bekommt sie für die Dauer einer Verbindung über das `Tresor`-Merkmal.

**TLS über rustls + rustls-platform-verifier.** Nicht `native-tls`: das zieht
OpenSSL in jedes Kreuzkompilat für iOS und Android.

**OpenPGP mit der RustCrypto-Rückseite.** Nicht Nettle — das zieht GMP als
C-Bibliothek nach, und die muss dann für vier Mobilziele kreuzkompiliert
werden.

**Sync-Zustand von Anfang an.** `uidvalidity` je Ordner, `highestmodseq` für
die Flaggen, und eine Warteschlange für alles, was lokal passiert ist. Wer das
nachträglich einbaut, schreibt die Abgleich-Maschine neu.

**Kein Geheimnis im Protokoll, auf keiner Stufe.** async-imap schreibt auf
`trace` jede gesendete Zeile mit, auch LOGIN mit dem Passwort. Zwei Riegel:
Die Kiste `log` baut mit dem Merkmal `max_level_debug` (Cargo.toml des
Arbeitsbereichs; ohne es baut mail-proto nicht), und jede Hülle nimmt beim
Einrichten ihres Loggers `mail_core::protokoll_erlaubt` als festen Filter —
die Kisten, die mit dem Server sprechen, melden dann höchstens `debug`, gleich
was `RUST_LOG` sagt. Der Preis des ersten Riegels: Cargo vereinigt Merkmale,
also fällt `log::trace!` im ganzen Programm weg, auch bei GPUI, wgpu und
anderen. Unsere eigenen Meldungen gehen über `tracing` und behalten alle
Stufen. Nachweis: `cargo test -p mail-proto --features test-support --test
no_secret_in_log -- --nocapture` (zeigt auch, welche Kiste über welchen
Weg meldet).

**Kein Browser im Fenster.** Der Mailtext wird selbst gezeichnet. Eine WebView
brächte eine Skript-Laufzeit und einen eigenen Netzzugang in die Anzeige
fremder Post. Das gilt für den Desktop. Android und iOS zeigen HTML-Mails in
der WebView des Systems, der beides genommen ist (kein JavaScript, jede
Anfrage beantwortet die App, siehe [docs/MOBIL.md](docs/MOBIL.md)).

Die **Originalansicht** (seit Dezember 2026, `crates/mail-html`) zeichnet
HTML-Mails so, wie der Absender sie gemeint hat — mit Blitz, also ohne
Skript-Laufzeit und **ohne Netz**: Blitz' `NetProvider` antwortet nur aus
mitgegebenen Bytes (`cid:`-Bilder aus der Mail, fremde Bilder erst nach
„Bilder laden“ oder für freigegebene Absender). Sie bekommt nur das HTML, das der Kern bereinigt hat — beim
Lesen frisch aus der gespeicherten Rohfassung, damit ein besserer Bereiniger
auch alte Mails erreicht. Die schlichte Ansicht aus dem flachen Dokument
bleibt als Umschalter.

**Über der Mail steht so wenig wie möglich (#12048).** Bilder, gekürzte
Signatur, ausgeblendeter Verlauf und schlichte Ansicht liegen in allen drei
Apps in einem Feld, das der Knopf „Anzeige“ rechts im Kopf der Nachricht
aufklappt. Zugeklappt kostet es keine Zeile; in der Akzentfarbe steht der
Knopf, solange etwas gekürzt ist. Nur gesperrte Bilder behalten eine eigene
schmale Zeile mit „Bilder laden“; ein Klick auf die Zeile klappt dasselbe Feld
auf. Am Desktop trägt der Knopf seinen Namen, denn der Pfeil allein ist dort
leicht zu übersehen. Testpost dazu: `docs/reading_header_testpost.py`.

**Was ein Bild ist, sagen die ersten Bytes**, nicht der `Content-Type`
(`mail_proto::image::media_type`): Speicherdienste liefern Logos gern als
`binary/octet-stream` aus, und jeder Browser zeigt sie trotzdem.

**Fremde Bilder immer laden (#11657).** Ein fremdes Bild ist eine
Lesebestätigung, deshalb lädt es erst nach „Bilder laden“. „Immer von
<Absender> laden“ merkt sich die Adresse (klein geschrieben, nicht die Domain)
in `remote_content_permissions`, für alle Konten dieses Geräts. Zurück geht es an der Mail
oder in den Einstellungen. Ob eine Nachricht sofort laden darf, entscheidet
allein der Kern (`Kern::bilderstand`), denn eine Absenderadresse lässt sich
fälschen: Er liest `Authentication-Results` aus der gespeicherten Rohfassung.

| Oberster Kopf `Authentication-Results` | Freigegebener Absender |
|---|---|
| `dmarc=pass` oder `dkim=pass` für die Domain im „Von“ | lädt sofort |
| `fail`, `none` oder nur die Signatur einer fremden Domain | lädt nicht, „Absender nicht bestätigt“; „Bilder laden“ geht für diese Mail |
| fehlt ganz (der Server prüft nicht) | lädt sofort, die Adresse allein gilt |

Es zählt nur der oberste dieser Köpfe: Den setzt der eigene Server beim
Empfang, alles darunter kann der Absender selbst hineingeschrieben haben.
Grenze: Schreibt ein Server DKIM und DMARC in zwei getrennte Köpfe, sieht
RustyMail nur den oberen.

Massstab ist Chromium ohne Netz in derselben Breite (#11523). Wo Blitz anders
rechnet als ein Browser, gleicht `mail-html` vorab aus: HTML wird immer als
HTML zerlegt, auch mit XHTML-Doctype; Prozenthöhen ohne feste Kette gelten
als `auto`; Prozentbreiten von Zellen bleiben erhalten; eine Spalte wird nie
schmaler als ihr längstes Wort, und eine mit 100 % nimmt den Rest; Arial, Helvetica,
Times & Co. bekommen eine vorhandene Schrift derselben Gattung (nie Serif für
Sans); nicht geladene Bilder mit Grösse behalten ihren Kasten samt Rahmen.
Werkzeug zum Nachsehen: `cargo run -p mail-html --example abbild -- <datei>
<breite> <ziel.png>`.

Die Leseansicht ist aufgebaut wie in Outlook und Thunderbird: oben der Kopf
(Absender, Empfänger, Umschalter, Datum, Knöpfe, Anhänge), darunter die Mail
randlos bis an die Kanten der Spalte, auf ihrem eigenen Hintergrund.

**Hell und dunkel** (Einstellungen → Darstellung: Hell / Dunkel / Wie das
System) gilt sofort und für das Gerät, nicht das Konto; gespeichert als ein
Wort in `<Datenverzeichnis>/darstellung`, nicht in der Datenbank. Im Dunkeln
erscheint eine HTML-Mail nur dann dunkel, wenn sie selbst eine dunkle Fassung
mitbringt (`prefers-color-scheme: dark` oder `light-dark()`), wie auf iPhone und
Android; `color-scheme` allein kündigt sie nur an und genügt nicht (#2034). Alle
anderen bleiben hell, als helle Fläche unter dem dunklen Kopf: Ihre Farben umzudrehen macht
Schrift unlesbar, wo die Mail sie selbst gesetzt hat, und dreht Bilder und
Markenfarben mit.

**Seitenleiste** (Desktop, `sidebar_collapse.rs`): Jedes Konto klappt über den
Pfeil an seinem Kopf auf und zu, gleich welches gewählt ist. Ein Klick auf den
Titel klappt ebenso; beim Aufklappen zeigt er dazu den Posteingang des Kontos
(der Pfeil nicht), beim Zuklappen bleibt die Ansicht, wie sie ist. Zugeklappt steht am
Kopf, wie viele Mails im Eingang ungelesen sind. Der Zustand steht je Konto in
`<Datenverzeichnis>/seitenleiste`. Beim Start holt die App die Ordnerlisten aller
Konten. Danach hält je Konto ein eigener Wächter (`account_watch.rs`) den Eingang
und die Zahlen frisch, gleich welches gewählt ist, mit einer eigenen Verbindung
zum Server.

**Farbschema** (Einstellungen → Darstellung → Farbschema): „Standard“ (Vorgabe)
oder „Bienenstock“ mit Honig als Akzent, beide hell und dunkel. Die Wahl steht
in `<Datenverzeichnis>/farbschema`. In „Bienenstock“ heißt Honig: hier handeln,
hier bist du, das ist neu. Orange ist gemerkt oder Achtung, Rot ein Fehler,
Blau ein Verweis. Auf hellem Grund ist Honig nur Fläche; als Schrift steht dort
ein dunkles Gold.

Die Farben von „Bienenstock“ stehen nur in `farben/bienenstock.json`, im
Theme-Format von gpui-component. Der Desktop liest die Datei direkt
(`farbschema.rs`), die Werte für Android (`ui/Bienenstock.kt`) und iOS
(`Bienenstock.swift`) sind daraus erzeugt. Nach einer Änderung
neu erzeugen, sonst wird `cargo test` rot:
`FARBEN_SCHREIBEN=1 cargo test -p rustymail-desktop werte_passen`. Desktop und
Android prüfen ihre Textpaare auf Kontrast (WCAG AA).

Auf Android steht die Wahl unter Einstellungen → Farbschema, in der Datei
`farbschema` neben `darstellung`. „Standard“ sind dort ab Android 12 die Farben
des Hintergrundbilds, davor die eigenen. `ui/Thema.kt` ordnet die Farben von
„Bienenstock“ den Rollen von Material 3 zu; was Material nicht kennt (Hauptknopf,
Zähler, Verweis, Suchtreffer …), steht in `Zusatzfarben`.

Auf iOS gibt es dieselbe Wahl an derselben Stelle und in derselben Datei.
„Standard“ sind dort die Farben von iOS; `Farben.swift` sagt, welche Farbe
wofür steht.

**Absenderbild** (#11648): Vor jeder Zeile der Mailliste und der Suche steht ein
Kreis mit den Initialen des Absenders. Initialen und Farbe rechnet der Kern
(`mail-core/src/absenderbild.rs`), die Oberflächen zeichnen nur. Die Farbe
hängt allein an der Adresse und ist auf jedem Gerät dieselbe; die Palette gilt
in allen Farbschemata, ihre Reihenfolge darf sich nicht ändern. Im Gespräch
zählt der letzte fremde Absender, in „Gesendet“ und „Entwürfe“ der Empfänger.
Den legt der Abgleich mit ab (`messages.recipients`, Fassung 11); ältere Mails
trägt der Kern aus ihrer Rohfassung nach. Daneben stehen Namen, sonst Adressen,
nie man selbst: einer ganz, zwei als „Eva Klein, Max M.“, ab drei nur Vornamen,
in „Gesendet“ mit „An:“ davor (`mail-core/src/gegenueber.rs`). Es wird nichts
aus dem Netz geladen — ein Logo oder Foto verriete, von wem man Post bekommt.

**Neue Post kommt von selbst.** Ein Beobachter je Konto (`Kern::beobachten`,
`crates/mail-core/src/beobachter.rs`) hört auf die Klingel des Servers — IMAP
IDLE auf einer **eigenen** Verbindung (die gemerkte arbeitet Befehle
nacheinander ab), JMAP-Push über `eventSourceUrl` (Server-Sent Events, von
Hand über reqwest gelesen). Wo keine Klingel läutet, fragt er im Takt: 60 s
für den gezeigten Ordner, 5 min für die übrigen schon abgeglichenen. Der
gezeigte Eingang behält den Minutentakt auch mit Klingel, weil nicht jeder
Server im IDLE meldet, was ein anderes Gerät an Flaggen ändert (GreenMail
nicht). Nach Schlaf (Sprung der Wanduhr) und wenn das Fenster nach vorn
kommt, gleicht er sofort ab. Die Plattform startet und beendet die
`Beobachtung` — auf Mobil, bevor die App in den Hintergrund geht (Android:
außer Benachrichtigungen sind an und erlaubt, siehe unten). Die
Oberfläche liest die Liste nur neu, wenn `AbgleichFertig` eine Änderung
meldet (`geaendert`), und hält dabei Auswahl und Bildlauf.

**Eine stumme Verbindung fällt von selbst auf** (#12011). Steht die Leitung und
das Gegenüber schweigt, meldet TCP nichts. Deshalb gilt eine Frist auf
**Stille**, nicht auf die Gesamtdauer: 60 s ohne ein einziges Byte
(`crates/mail-proto/src/silence.rs`). Ein Anhang von 20 MB über eine langsame
Leitung läuft also durch. Was nur liest, wird danach einmal über eine neue
Verbindung wiederholt; Ablegen, Verschieben und Senden nie, denn vielleicht hat
der Server es schon getan. Im IDLE ist Stille normal (Stalwart und GreenMail
senden dort nichts, Dovecot alle 2 min), darum beendet die Klingel es alle 60 s
mit DONE und beginnt neu; JMAP-Push gilt nach 75 s ohne `ping` als tot. Hat ein
SMTP-Server die Mail ganz, darf er 10 min prüfen (RFC 5321): Wer früher aufgibt,
schickt sie doppelt. Nachmessen: `crates/mail-proto/examples/silent_peer.rs`.

**Archivieren legt nach Jahren ab** (#12026). Was ins Archiv geht, liegt danach in
„Archiv/<Jahr>“, auf allen Geräten gleich und ohne Einstellung am Server
(`crates/mail-core/src/year_folder.rs`). Es zählt das Datum jeder einzelnen Mail in
der Zeitzone des Geräts, nicht das des Gesprächs: Ein Gespräch über Silvester verteilt sich auf
zwei Ordner. Das gilt für den Knopf ebenso wie für Ziehen und „Ordner vorschlagen“, sobald
das Ziel der Archivordner selbst ist; wer einen Jahresordner wählt, bekommt genau den. Der
Auftrag in der Warteschlange trägt Archiv und Jahr. Den Ordner sucht der Kern
erst beim Abarbeiten und legt ihn an, wenn er fehlt. So geht es auch ohne Netz: Welcher
Ordner Archiv und Papierkorb ist, merkt sich das Gerät (`folders.role`). Ein neuer Ordner
kommt als `Event::FoldersChanged` in die Ordnerliste. Erlaubt der Server keine
Unterordner, geht die Mail wie früher ins Archiv selbst. Gmails „Alle Nachrichten“
bekommt keine Jahre. Prüfen: `crates/mail-core/tests/archive_by_year_against_servers.rs`.

**Ordnernamen mit Umlauten** (Bug #2021): IMAP schickt „Müller“ als `M&APw-ller` (modifiziertes
UTF-7). `mail-proto` dekodiert nur den Anzeigenamen (`Folder::name`) und kodiert ihn beim Anlegen.
`Folder::path` bleibt roh, denn damit wird der Server angesprochen, und so steht er auch im
Speicher. Was sich nicht dekodieren lässt, bleibt stehen, wie es kam. JMAP liefert lesbare Namen,
dort wird nichts dekodiert. Prüfen: `crates/mail-core/tests/folder_names_against_servers.rs`.

**„Verschieben nach“ zeigt denselben Baum wie die Ordnerliste** (#12045): Unterordner
direkt unter ihrem Elternordner, Geschwister nach Namen, Jahre also aufsteigend, immer
offen. Desktop und Android rücken ein; ein iOS-Menü kann das nicht und nennt den Weg
(„Archiv / 2024“). Der Ordner, in dem die Mail liegt, ist kein Ziel. Liegen welche unter ihm,
bleibt er auf Desktop und Android als graue Überschrift stehen. Die Eltern kommen immer
aus dem Kern (`FolderInfo::parent_id`).

**Jetzt abgleichen** (#11907). Wer nicht warten will, drückt den Knopf am Konto
(Desktop: Seitenleiste, dazu F5 und Strg+R für das Konto des offenen Ordners;
Android und iOS: Ordnerliste). `Core::sync_account`
(`crates/mail-core/src/account_sync.rs`) schickt erst die eigenen Aufträge, dann
liest es den Eingang und alle Ordner, die auch der Beobachter frisch hält; nie
geöffnete Ordner bekommen nur ihre Zahl. Ein Druck kostet einen scheiternden
Auftrag höchstens einen seiner Versuche. Ist der Server weg, bricht es sofort
ab, und der Grund steht am Konto, bis ein Abgleich wieder gelingt.

**Benachrichtigungen** (#11431). Der Kern meldet `Ereignis::NeuePost` nur für
wirklich neue, ungelesene Post im Eingang (`crates/mail-core/src/neue_post.rs`):
nicht beim ersten Abgleich eines Ordners nach dem Start (Altbestand, neues
Konto), nicht bei neuer UIDVALIDITY, nicht für Gelesenes, Entwürfe, hier selbst
in den Eingang Verschobenes oder was schon in einem anderen Ordner des Kontos
liegt; Flaggen von anderswo ändern nichts. Ob es klingelt, entscheidet die
Plattform: nur wenn das Fenster bzw. die App **nicht vorn** ist und der
Schalter in den Einstellungen an ist (Vorgabe: an; Desktop
`<Datenverzeichnis>/benachrichtigungen`, Android `filesDir/benachrichtigungen`).
Eine Nachricht zeigt Absender und Betreff, mehrere „N neue Nachrichten“; der
Druck darauf öffnet das Gespräch bzw. den Eingang.
- *Desktop:* von allen Konten (Bastian, 01.01.2027), auch von ausgeblendeten.
  GPUIs `show_system_notification` (Linux: freedesktop über D-Bus,
  notify-rust aus GPUI — keine eigene Abhängigkeit). GPUI ersetzt unter Linux
  keine Meldung gleicher Kennung; deshalb sammelt der Desktop 1,5 s, ein Schub
  wird eine Meldung. Den Fokus holt der Klick unter Wayland nur, wenn der
  Compositor es ohne Aktivierungsmarke erlaubt (sway nicht). macOS/Windows
  laufen über dieselbe GPUI-Schnittstelle, sind aber ungeprüft.
- *Android:* Kanal „Neue Post“, je Konto eine Meldung, die sich ersetzt;
  `POST_NOTIFICATIONS` fragt die App ab Android 13 einmal, wenn das Postfach
  zum ersten Mal steht. Die `Wache` beobachtet im Hintergrund weiter, solange
  der Prozess lebt — **ab Android 15 sperrt das System einer App im
  Hintergrund aber nach wenigen Sekunden das Netz** (`dumpsys netpolicy`:
  `blocked=APP_BACKGROUND`) und friert sie nach etwa einer Minute ein
  (gemessen 15.12.2026, API 36). Danach weckt bei JMAP-Konten **Push** über
  einen UnifiedPush-Verteiler wie ntfy die App, auch die geschlossene
  (#9866, [docs/MOBIL.md](docs/MOBIL.md)). Bei IMAP bleibt es beim Öffnen.

Dasselbe gilt für das **offene Gespräch** und die **offene Suche**: Eine neue
Nachricht hängt sich zugeklappt und ungelesen an, und gelesen ist sie erst,
wenn jemand sie aufklappt — Nachladen setzt nie eine Flagge
(`Kern::nachrichten_gelesen_setzen` nimmt deshalb einzelne Nachrichten).
„Antworten“ in der Leiste meint die letzte aufgeklappte Nachricht. Neue
Treffer reihen sich nach Datum ein, die schon gezeigten behalten ihre
Reihenfolge.

**Das Gespräch als Verlauf** (#11760). Oben steht die älteste Nachricht, unten die
neueste, so wie der Kern sie liefert (`Kern::gespraech`, samt den eigenen Antworten aus
„Gesendet“). Offen sind beim Öffnen die neueste und die ungelesenen; die Ansicht rollt
zur ersten ungelesenen, sonst zur neuesten. Am Desktop (`apps/desktop/src/verlauf.rs`)
läuft eine Linie durch die Absenderkreise, bei jedem neuen Tag steht eine Zeile („Heute“,
„Gestern“, „Montag, 21. Dezember“), die Nachrichten tragen nur die Uhrzeit; bei der
ersten offenen eines Tages steht sie neben dem Datum (#12048). Eigene sind
leicht getönt und haben einen Ring um den Kreis. Ältere gelesene in der Mitte fasst
„N ältere Nachrichten“ zusammen. Die Zahl an der Zeile der Mailliste
(`ThreadZeile::anzahl`) zählt dieselben Nachrichten wie die Ansicht, also mit den eigenen
Antworten aus „Gesendet“ und jede Kopie an sich selbst einmal
(`Speicher::gespraech_anzahl`). Bei einer einzelnen Nachricht steht keine Zahl.

**Filtern und sortieren** (#11664): `Kern::gespraechsliste` liefert die
Mailliste seitenweise, gefiltert (Alle, Ungelesen, Markiert, Mit
Anhang) und in der Sortierung, die sich der Kern **je Ordner** merkt (`013_sortierung.sql`:
neueste zuerst, älteste zuerst, Absender A–Z). Gefiltert und sortiert wird vor
dem `LIMIT`; die Blättermarke ist Wert **und** Gespräch, damit gleiche Zeiten
an der Seitengrenze nichts verschlucken. Der Filter wird nicht gemerkt und
endet beim Ordnerwechsel; die Suche läuft an beidem vorbei. Sortiert wird, was
auf dem Gerät liegt: Holt der erste Abgleich nicht alles, sagt
`ThreadSeite::aeltere_beim_server` das, und die Oberfläche weist darauf hin
(#11666). Ein weiterer Filter ist ein Fall in beiden `Listenfilter` und eine
Bedingung in `mail-store/src/liste.rs`. Messen:
`cargo test --release -p mail-core --lib ladezeit_bei -- --ignored --nocapture`.

**Anhänge erkennen** (#11665): Die Büroklammer steht in der Liste, ohne dass
jemand die Mail öffnet. `Kern::anhaenge_erkennen` fragt nach dem Einordnen den
Server nach dem Aufbau (IMAP `BODYSTRUCTURE`, JMAP `bodyStructure`), in Schüben
zu 200 und jede Mail einmal; `015_anhang.sql` merkt, wer noch offen ist. So
bekommt auch der Bestand seine Büroklammer, beim nächsten Abgleich seines
Ordners. Ein Fehler dabei ist keiner des Abgleichs. Sobald eine Mail geladen
ist, gilt ihr eigener Befund.

Was zählt, steht einmal in `mail_proto::anhang`, für Server und geladene Mail:
alles, was jemand mitgeschickt hat — auch eine weitergeleitete Mail und ein
Anhang mit Content-ID, wie Gmail ihn verschickt. Nicht: Bilder, die im Text
stehen (Signaturlogo), und kryptographische Signaturen (`smime.p7s`). JMAPs
`hasAttachment` bleibt ungenutzt, weil jeder Server es anders auslegt.

**Großer Block neuer Mails** (#11978): Was seit dem letzten Abgleich neu ist, kommt
immer ganz und ohne Hinunterscrollen, auch nach langer Abwesenheit: erst die neuesten
200, dann der Rest in Stapeln (IMAP bis 200, JMAP bis 500 Änderungen), die ältesten
zuerst. Jeder Stapel speichert den Stand, an dem der nächste weitermacht
(`Changes::more`). Wird die App dazwischen beendet, geht es beim nächsten Abgleich dort
weiter. Reicht das Änderungsprotokoll des Servers nicht so weit zurück oder ist der
Ordner hier leer, zählt die Zeit des letzten Abgleichs (`gaps.rs`, `catch_up`).

**Ältere Mails nachholen** (#11666): Der erste Abgleich holt die neuesten 200
Kopfzeilen, `Kern::aeltere_nachholen` je Aufruf die nächsten 200 — nur auf
Anforderung, nie den ganzen Ordner im Hintergrund. Was fehlt, ergibt der
**Vergleich der Kennungen** (`mail_proto::was_fehlt`), keine gemerkte Position:
So schließen sich auch Lücken. Was neuer ist als die neueste bekannte Mail,
bleibt dem Abgleich, sonst würde es nie als neue Post gemeldet. IMAP sucht
dafür in wachsenden UID-Fenstern statt mit `UID SEARCH ALL`. Ein `NO` auf
SEARCH oder FETCH ist ein Fehler, kein leerer Ordner; async-imap meldet beides
gleich. Je Versuch gilt eine Frist von 30 Sekunden (`NACHHOLFRIST`).
`014_nachholen.sql` merkt, ob ein Ordner vollständig ist, und die `References`
jeder Mail: Kommt der Anfang eines Gesprächs erst später, findet er darüber zu
seinen Antworten.

In „Neueste zuerst“ ohne Filter holen Desktop, Android und iOS am Listenende
von allein nach. Sonst steht über der Liste „Ältere vom Server holen“: Bei „Älteste
zuerst“ gehört Nachgeholtes an den Anfang, und ein Filter ohne Treffer zöge
sonst den ganzen Ordner herunter. Prüfen gegen GreenMail:
`cargo test -p mail-core --features test-support --test backfill_against_greenmail -- --ignored`.

**Suche** (seit Dezember 2026) läuft über den eigenen Bestand, ohne Netz:
FTS5 in `mail-store` (`005_suche.sql`), Betreff, Absender, Empfänger und
Text, alle Ordner eines Kontos. Index und Eingabe gehen durch dieselbe
Suchform (`mail_store::suchform`): „Grüße", „Gruesse" und „Grusse" finden
einander. Die Eingabe erreicht `MATCH` nie roh, sondern als Wortliste mit
Präfix. Der Index hängt per Fremdschlüssel an der Nachricht — wer eine
Nachricht löscht, löscht ihren Eintrag mit. Bestand von vor dem Index trägt
`Kern::suche_nachtragen` stapelweise nach (Desktop: beim Start im
Hintergrund). Messung:
`cargo test --release -p mail-core --test search_benchmark -- --ignored --nocapture`.

Was nie abgeglichen wurde, findet erst **„Auch auf dem Server suchen“**
(Knopf unter den Treffern, oder Enter bzw. die Suchtaste — nie je
Tastendruck): `Kern::suchen_auf_server` fragt per IMAP `UID SEARCH` jeden
Ordner (Wörter mit UND, wie getippt; Umlaute als Literal mit `CHARSET UTF-8`)
oder per JMAP `Email/query` mit `filter.text`. Fehlende Funde landen als
Kopfzeilen im Bestand, die ersten zehn samt Text, und das Ergebnis kommt aus
derselben lokalen Suche — es gibt nur eine Darstellung. Ein Ordner, der die
Suche ablehnt oder dessen UIDVALIDITY nicht zum Bestand passt, steht in
`Suchergebnis::nicht_durchsucht` und bricht die Suche nicht ab.

## Datenbank: englische Namen seit Fassung 17

Seit #11774 (R5) heißen Tabellen, Spalten, Indizes und Trigger in
`postfach.sqlite3` englisch (Liste in [docs/glossary.md](docs/glossary.md),
„Database (R5)“). Ein Gerät mit älterem Stand wandert beim ersten Start einmal,
in einer Transaktion: Scheitert sie, bleibt die Datei, wie sie war, und die App
meldet „Die Datenbank ließ sich nicht auf Fassung 017_english_names bringen …“.
Die Werte bleiben gleich, nur die Namen ändern sich. Den Suchindex baut die
Wanderung aus dem gespeicherten Suchtext neu.

Vorher schreibt die App eine Sicherung `postfach.sqlite3.vor-017` daneben
(`VACUUM INTO`, braucht so viel freien Platz wie die Datenbank groß ist). Ein
späterer Start legt `postfach.sqlite3.vor-017.geprueft` an. Ist diese Marke
älter als 7 Tage, löscht die App Sicherung und Marke.

**Rückweg**, solange die Sicherung da ist:

1. Die App beenden (alle Fenster und Hintergrunddienste, die die Datei offen haben).
2. Das Binary von vor R5 einsetzen.
3. Im Datenverzeichnis `postfach.sqlite3-wal` und `postfach.sqlite3-shm` löschen.
   Sonst spielt SQLite das WAL des neuen Codes in die zurückgelegte Datei.
4. `postfach.sqlite3.vor-017` nach `postfach.sqlite3` kopieren.
5. `postfach.sqlite3.vor-017.geprueft` löschen, falls vorhanden.

Was nach der Wanderung neu hinzukam (Mails, Entwürfe), steht nicht in der
Sicherung. Mails holt der Abgleich wieder, lokale Entwürfe nicht.

## Android: neue Versionen

Die App aktualisiert sich über die Releases dieses Repos. Kommt sie nach vorn,
fragt sie (beim Start, danach höchstens alle sechs Stunden) die Release-Liste
bei `api.github.com` ab: ohne Anmeldung, ohne Angaben zu Gerät oder Konto, still
bei Fehlern. Gibt es eine höhere Version, steht über der Mailliste „Neue Version
x.y.z“ mit „Aktualisieren“. Es zählen nur Releases mit dem Tag
`android-v<version>` und der Datei `rustymail-android.apk`, andere (etwa für den
Desktop) stören nicht. Ein Bau ohne Versionsnummer heißt nach seinem Commit und
fragt nie.

„Aktualisieren“ lädt das APK in die App, prüft es und übergibt es an Android;
dort ist nur noch die Frage des Systems zu bestätigen. Dafür hat die App seit
#11647 das Recht `REQUEST_INSTALL_PACKAGES`. Beim ersten Mal führt sie in die
Einstellung „Unbekannte Apps installieren“ und lädt nach der Rückkehr von selbst.
Geladen wird nur über https von GitHub, auch nach jeder Weiterleitung. An Android
geht nur ein APK mit demselben Paketnamen, demselben Zertifikat und einem höheren
`versionCode` als die laufende App. Einzelheiten: [docs/MOBIL.md](docs/MOBIL.md).

```sh
apps/android/release.sh 0.2.0                      # Trockenlauf: baut, prüft, zeigt
apps/android/release.sh 0.2.0 --veroeffentlichen   # dasselbe, dann Release und Tag
```

Das Skript baut über `build.sh` mit allen Prüfungen und lässt nur ein APK durch,
das Version, `versionCode` und das Zertifikat der installierten App trägt. Es
braucht den Upload-Schlüssel ([docs/MOBIL.md](docs/MOBIL.md)), einen Commit, der
schon bei GitHub liegt, und eine höhere Version als beim letzten Release.

## Lizenz

RustyMail steht unter der MIT-Lizenz oder der Apache-Lizenz 2.0, nach Wahl
(SPDX: `MIT OR Apache-2.0`). Die Texte stehen in [LICENSE-MIT](LICENSE-MIT) und
[LICENSE-APACHE](LICENSE-APACHE).

## AI Brain

Projekt-Slug: `rustymail`
