# RustyMail

Eigener Mail-Client: Rust-Kern, native Oberflächen für Desktop, iOS und
Android. Aufbau, Bauanleitung und die nicht verhandelbaren Regeln stehen in
[README.md](README.md) — vor der ersten Änderung lesen.

## AI Brain

Projekt-Slug: `rustymail`

## Was diese App NICHT ist

Sie ist **nicht** `peppermint/mailbox` als App. Das Paket bedient die Online-Produkte und bleibt
dort. Hier gibt es keine Mitte, keine Zuweisung und keine gemeinsame Werkzeugleiste.

**Auf Arbeitsplätzen läuft RustyMail ohne Server** (Bastian, 22.12.2026): ein Benutzer,
kein lokales nanohive, kein Systembenutzer, kein Container, kein polkit.

**Die Wabe kommt mit** (Bastian, 23.12.2026; bestätigt 25.12.2026). Sie ist der einzige lokale
Speicher und Abgleich je Gerät, geteilt mit nanohive und imkr. Sie läuft als Dienst unter
demselben Benutzer, „keinen zweiten Benutzer“. RustyMail prüft bei der Installation, ob die Wabe
da ist, und installiert sie sonst mit. Aufgaben, Termine und Kontakte legt RustyMail über den
Socket der Wabe ab, nicht in eigenen Tabellen. Mails bleiben im eigenen Speicher (`mail-store`).
Tests nutzen eine eigene Wabe in eigenen XDG-Ordnern, nie die von Bastian. Die KI-Funktionen
(zusammenfassen, Entwurf vorschlagen, einsortieren) ruft die App selbst beim Modell auf. Ein
Entwurf landet in „Entwürfe“; gesendet wird nur, wenn ein Mensch auf Senden drückt — nie von
selbst. Ohne KI-Zugang ist RustyMail ein vollständiger Mail-Client. nanohive läuft nur als Server
(z. B. codingmachine, mit nanohive-mail); ob sich die App optional daran hängt, ist eine eigene,
spätere Entscheidung. (Bis 22.12.2026 galt: „In RustyMail steckt keine KI“, alles in nanohive.)

Wer mehr aus dem Paket hierher holen will, braucht dafür eine Entscheidung, keine Analogie.

## Sprache im Code

**Englisch** (Bastian, 23.12.2026, weil RustyMail Open Source wird): Kisten, Bezeichner,
Kommentare, Testnamen, Logmeldungen und Commit-Nachrichten. Die Wörter stehen in
`docs/glossary.md`; ein neues Fachwort kommt dort hinein, bevor es im Code steht.
Die Umstellung läuft in Schritten (#11774). Bis sie fertig ist, gibt es noch deutsche Namen;
die werden nicht vermischt, sondern im jeweiligen Schritt ganz umbenannt.

Was der Nutzer sieht, bleibt deutsch und kommt in Übersetzungen (Deutsch Vorgabe, dazu
Englisch). Was gespeichert ist (Tabellen, Spalten, Schlüsselbund-Schlüssel, Dateinamen,
serde-Namen), ändert sich nur mit einem Migrationsweg.

## Beim Arbeiten

- **iPhone und Android können dasselbe, jede App bleibt nativ** (Bastian, 28.12.2026):
  gleiche Funktionen, Aktionen, Gesten und Menüeinträge, im Gewand der jeweiligen
  Plattform. Wer eine Funktion auf einer Seite baut oder ändert, zieht die andere mit
  oder nennt die Abweichung mit Grund.
- `cargo test` läuft ohne NDK, Xcode oder JVM. Das ist Absicht: Jede Änderung,
  die den Kern von einer Plattform-Toolchain abhängig macht, nimmt diese
  Eigenschaft weg.
- Die Desktop-App braucht ein Display. In einer Session ohne
  `WAYLAND_DISPLAY` startet sie nicht — das ist die Session, nicht die App.
- Neue Wanderungen in `crates/mail-store/src/schema/` als **neue** Datei.
  Bestehende nie ändern: Auf Geräten, die sie schon angewandt haben, läuft
  die Änderung nicht nach, und dort entsteht ein Schema, das es nirgends
  sonst gibt.
