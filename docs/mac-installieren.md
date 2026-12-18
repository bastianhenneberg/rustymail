# RustyMail auf dem Mac installieren

Für einen Mac mit **macOS 11 (Big Sur) oder neuer** — also auch macOS 12, 13, 14 … — und einem **Apple-Chip**
(M1, M2, M3, M4 …). Welchen Chip dein Mac hat, steht unter  → „Über diesen
Mac“ bei „Chip“. Steht dort „Prozessor … Intel“, sag Bescheid: Dafür gibt es
ein eigenes Paket.

## 1. Installieren

1. Öffne die Datei **`RustyMail-….dmg`** mit einem Doppelklick.
2. Es geht ein Fenster mit **RustyMail** und **Programme** auf. Zieh
   RustyMail auf Programme.
3. Wirf das Laufwerk „RustyMail“ wieder aus (im Finder links auf ⏏ klicken).
   Die `.dmg`-Datei kannst du danach löschen.

## 2. Beim ersten Öffnen: einmal erlauben

RustyMail kommt nicht aus dem App Store, und Apple kennt den Absender nicht.
Deshalb hält dein Mac die App beim ersten Start an. **Das ist normal und nur
einmal nötig.**

1. Öffne **Programme** und doppelklicke auf **RustyMail**.
2. Es erscheint die Meldung, dass „RustyMail“ nicht geöffnet wurde, weil Apple
   nicht prüfen konnte, ob sie frei von Schadsoftware ist. Klicke auf
   **Fertig**, *nicht* auf „In den Papierkorb legen“.
3. Öffne  → **Systemeinstellungen** → **Datenschutz & Sicherheit**.
4. Scrolle ganz nach unten zum Abschnitt **Sicherheit**. Dort steht
   „RustyMail“ wurde blockiert …, daneben **Dennoch öffnen**. Klicke darauf.
5. Bestätige mit deinem Mac-Passwort (oder Touch ID) und noch einmal mit
   **Dennoch öffnen**.

Ab jetzt startet RustyMail ganz normal, wie jede andere App.

## 3. Konto einrichten (Microsoft 365)

1. Beim ersten Start zeigt RustyMail **Konto hinzufügen**.
2. Klicke auf **Mit Microsoft anmelden**. Dein Browser öffnet die
   Microsoft-Anmeldung. Melde dich dort mit deiner Firmen-Adresse an wie
   gewohnt.
3. Danach sagt der Browser, dass du zu RustyMail zurückkehren kannst. Wechsle
   zurück: Das Konto ist angelegt, und der Posteingang füllt sich.

**Schlüsselbund:** Dein Mac fragt eventuell, ob RustyMail den Schlüsselbund
benutzen darf. Dort legt RustyMail die Anmeldung sicher ab. Klicke auf
**Immer erlauben**. Nach einer neuen Fassung von RustyMail kann diese Frage
noch einmal kommen.

## 4. Arbeiten

- **Neue E-Mail** oben schreibt eine neue Nachricht, **Senden** verschickt sie.
- Kopieren, Einfügen, Rückgängig usw. gehen wie gewohnt mit **⌘C**, **⌘V**,
  **⌘Z**. **⌘F** sucht, **⌘Q** beendet RustyMail.
- Weitere Konten und die Signatur findest du unter **Einstellungen**.

## Neue Fassung einspielen

Neue `.dmg` öffnen und RustyMail wieder auf Programme ziehen, „Ersetzen“
bestätigen. Deine Konten und Mails bleiben erhalten. Schritt 2 (einmal
erlauben) kann dabei noch einmal nötig sein.

## Wenn etwas nicht klappt

- **„Dennoch öffnen“ fehlt:** Erst nach dem Versuch aus Schritt 2.1 taucht der
  Knopf auf, und zwar nur etwa eine Stunde lang. Einfach RustyMail noch einmal
  doppelklicken und dann direkt in die Systemeinstellungen gehen.
- **„RustyMail ist beschädigt“:** Sag Bescheid. Dann ist beim Herunterladen
  etwas schiefgegangen, oder das Paket passt nicht zu deinem Mac.
- **Deinstallieren:** RustyMail aus Programme in den Papierkorb ziehen. Die
  Mails auf dem Mac liegen in `~/Library/Application Support/RustyMail`. Die
  Anmeldung entfernst du in der App unter Einstellungen → Konto entfernen,
  bevor du die App löschst.

---

*Für Entwickler:* Das Paket entsteht mit `apps/desktop/macos/paket.sh` auf
einem Mac (Rust und die Command Line Tools von Apple, kein Xcode nötig). Es ist
nur ad hoc signiert und nicht notarisiert. Deshalb ist Schritt 2 nötig. Ohne
Schritt 2 ginge es nur mit einer „Developer ID“ aus einem bezahlten
Apple-Entwicklerkonto (99 € im Jahr) und einer Notarisierung bei Apple.
