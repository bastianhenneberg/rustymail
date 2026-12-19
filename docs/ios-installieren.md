# RustyMail auf dem iPhone installieren

Für ein iPhone mit **iOS 18 oder neuer** und einen **Mac**. Du brauchst eine
kostenlose Apple-ID, kein Entwicklerkonto. Das ist die Übergangslösung, bis es
RustyMail über ein Entwicklerkonto gibt.

**Was du vorher wissen solltest** (Apples Regeln für kostenlose Konten, [1]):

- Die Freigabe gilt **7 Tage**. Danach startet die App erst wieder, wenn sie
  neu signiert ist. Sideloadly kann das selbst erledigen (Schritt 4).
- Höchstens **3 Apps** je iPhone und 10 App-Kennungen in 7 Tagen. Bleib deshalb
  bei **einer** Bundle-ID.

Stand der Angaben: 19.12.2026. Die Bedienung von Sideloadly stammt aus dessen
eigener Beschreibung (Fassung 0.80.0); den Ablauf mit RustyMail hat noch
niemand an einem iPhone durchgespielt. Sieht etwas anders aus, schick ein
Bildschirmfoto.

## Weg 1: Sideloadly und die fertige `RustyMail.ipa`

### 1. Vorbereiten

1. Lade Sideloadly **nur** von **<https://sideloadly.io>** (ähnliche Adressen
   gehören anderen) und installiere es. Hält der Mac es beim Öffnen an:
   Systemeinstellungen → Datenschutz & Sicherheit → **Dennoch öffnen** [2].
2. Leg `RustyMail.ipa` auf den Mac. Prüfe sie im Terminal: Die Zahl muss mit
   der übereinstimmen, die du mit der Datei bekommen hast.
   ```sh
   shasum -a 256 ~/Downloads/RustyMail.ipa
   ```
3. Schließ das iPhone per Kabel an und tippe auf **Vertrauen**.

Sideloadly ist ein fremdes Programm und fragt nach deiner Apple-ID. Nach eigener
Angabe schickt es sie nur an Apple [2]. Wer das trennen will, nimmt dafür eine
zweite, eigens angelegte Apple-ID.

### 2. Installieren

1. Öffne Sideloadly, wähle dein iPhone und zieh `RustyMail.ipa` hinein.
2. Trag deine Apple-ID ein.
3. Setz mit **Change Bundle ID** eine eigene Kennung, zum Beispiel
   `de.rustymail.app.deinname`. **Notier sie dir** und nimm immer dieselbe.
4. Schalte das automatische Erneuern ein (automatic refresh).
5. Starte das Installieren. Apple fragt dabei nach dem Code der
   Zwei-Faktor-Anmeldung.

### 3. Auf dem iPhone erlauben (nur beim ersten Mal)

1. **Einstellungen → Allgemein → VPN und Geräteverwaltung**: auf deine Apple-ID
   tippen und vertrauen, ab iOS 18 mit **Zulassen und Neustart** [3, 4]. Das
   iPhone muss dabei im Internet sein.
2. **Einstellungen → Datenschutz & Sicherheit**, ganz unten: **Entwicklermodus**
   einschalten. Das iPhone startet neu und fragt danach noch einmal nach [5].
   Der Eintrag erscheint erst, wenn das iPhone mit dem Mac verbunden war.
3. RustyMail öffnen und das Konto einrichten. Für Microsoft 365:
   **Mit Microsoft anmelden**.

### 4. Alle 7 Tage erneuern

**Von selbst:** Ist das automatische Erneuern an, signiert ein
Hintergrunddienst von Sideloadly die App neu, kurz bevor sie abläuft. Dafür muss
der **Mac laufen** und das iPhone sehen, per Kabel oder im selben WLAN [2].

Fürs WLAN einmal einstellen, mit angeschlossenem Kabel: **Finder** → iPhone in
der Seitenleiste → **Allgemein** → „Dieses iPhone anzeigen, wenn es im WLAN
ist“ → Anwenden. Der Bildschirm des iPhones muss an sein, damit Sideloadly es
findet [2].

**Von Hand:** iPhone anschließen und Schritt 2 wiederholen, mit **derselben
Apple-ID und derselben Bundle-ID**. Dann wird die App überschrieben, und Konten
und Mails bleiben. Trag dir alle 6 Tage eine Erinnerung ein, bis du gesehen
hast, dass es von selbst klappt.

Eine **neue Fassung** spielst du genauso ein, nur mit der neuen `.ipa`.

**Lösch die App nicht**, wenn sie abgelaufen ist: Damit wären auch Konten und
noch nicht gesendete Entwürfe auf dem iPhone weg. Erneuern genügt.

### Wenn etwas nicht klappt

| Meldung | Was hilft [2] |
|---|---|
| „Nicht vertrauenswürdiger Entwickler“ | Schritt 3.1 |
| „Developer Mode Required“ | Schritt 3.2 |
| „maximum App ID limit“ | Einige Tage warten; künftig dieselbe Bundle-ID nehmen |
| „maximum number of installed apps“ | Eine andere selbst installierte App entfernen |
| iPhone wird nicht gefunden | Kabel neu stecken, „Vertrauen“ tippen, beide neu starten |
| App installiert, aber kein Symbol | iPhone neu starten |
| Anmeldung bei Apple schlägt fehl | Sideloadly aktualisieren, später noch einmal. Sonst Weg 2 |

### Und SideStore?

SideStore erneuert Apps direkt auf dem iPhone, ohne Mac. **Zurzeit nicht zu
empfehlen:** Seit Apple Ende November 2026 etwas an seiner Anmeldung geändert
hat, melden viele Nutzer, dass Anmelden und Erneuern scheitern; die
Korrektur war am 19.12.2026 noch offen [6]. Später kann man ohne Verlust
umsteigen: Die App bleibt installiert, und SideStore installiert dieselbe
`.ipa` darüber [7].

## Weg 2: Xcode (falls Sideloadly nicht geht)

Das dauert länger und braucht den Quelltext. Es ist Apples eigener Weg und
kommt ohne fremdes Werkzeug aus. Erneuert wird hier **immer von Hand**.

**Einmalig:**

1. **Xcode** aus dem App Store installieren und einmal öffnen. Xcode 27.3
   verlangt macOS 26.6 oder neuer [8].
2. **Rust** installieren: <https://rustup.rs>.
3. Den Quelltext von RustyMail auf den Mac holen. Den Zugang bekommst du von uns.

**Bauen:**

1. Im Terminal, im Ordner von RustyMail:
   ```sh
   apps/ios/build.sh geraetekern
   open apps/ios/RustyMail.xcodeproj
   ```
2. **Xcode → Settings → Apple Accounts**: mit deiner Apple-ID anmelden. Sie
   erscheint als **Personal Team** [1, 9].
3. Links das Projekt anklicken, Ziel **RustyMail**, Reiter **Signing &
   Capabilities**: „Automatically manage signing“ an, als Team dein Personal
   Team, als Bundle Identifier deine eigene Kennung wie oben [9].
4. iPhone anschließen, oben als Ziel wählen und auf ▶ klicken. Auf dem iPhone
   gilt dabei Schritt 3 von oben.

**Alle 7 Tage:** iPhone anschließen und in Xcode wieder auf ▶ klicken.

## Wenn es das Entwicklerkonto gibt

Dann kommt RustyMail von einem anderen Absender. Rechne damit, dass du die App
einmal löschen und das Konto neu einrichten musst. Schick vorher ab, was noch
als Entwurf auf dem iPhone liegt.

## Für uns: das Paket bauen

`apps/ios/build.sh ipa` auf einem Mac mit Xcode legt `apps/ios/build/RustyMail.ipa`
ab und nennt die sha256. Das Paket ist für arm64 gebaut und **unsigniert**:
kein Team, kein Profil. Die App verlangt keine besonderen Rechte (kein Push,
keine App Groups, kein iCloud, keine Hintergrundmodi, keine Erweiterungen). Die
Passwörter liegen im Schlüsselbund der App selbst und brauchen dafür kein
eigenes Recht. Kommt später eines dazu: Push lässt ein kostenloses Konto nicht
zu [10], das Paket muss dann ohne gebaut werden.

## Quellen

Alle am 19.12.2026 gelesen.

1. Apple, Developer account overview: <https://developer.apple.com/help/account/basics/about-your-developer-account>
2. Sideloadly, FAQ: <https://sideloadly.io/faq.html>, Änderungen: <https://sideloadly.io/changelog>
3. Apple, Entwicklern vertrauen: <https://support.apple.com/de-de/118254>
4. SideStore, Install (iOS 18 und neuer): <https://docs.sidestore.io/docs/installation/install>
5. Apple, Enabling Developer Mode: <https://developer.apple.com/documentation/xcode/enabling-developer-mode-on-a-device>
6. SideStore, offene Meldungen: <https://github.com/SideStore/SideStore/issues>, Korrektur: <https://github.com/SideStore/SideStore/pull/1809>
7. SideStore, FAQ: <https://docs.sidestore.io/docs/faq>
8. Apple, Xcode-Voraussetzungen: <https://developer.apple.com/support/xcode/>
9. Apple, Code Signing für Geräte: <https://developer.apple.com/documentation/xcode/running-your-app-on-simulated-or-physical-devices>
10. Apple, Supported capabilities (iOS): <https://developer.apple.com/help/account/reference/supported-capabilities-ios/>
