-- Fassung 16: Der Postfachassistent (#11750).
--
-- `assistent` hat höchstens eine Zeile: die Einstellung für alle Konten auf
-- diesem Gerät. Fehlt sie, ist der Assistent aus.
--
-- `quelle` ist ein Name ('aus', 'anthropic', 'ollama'), ohne CHECK: Ein
-- weiterer Anbieter (ein lokales Programm, Codex) kommt ohne neue Wanderung
-- dazu — eine CHECK-Liste lässt sich in SQLite nicht ändern, nur die Tabelle
-- neu bauen. Was ein Name bedeutet, legt der Kern fest; einen, den er nicht
-- kennt (Datenbank einer neueren Fassung), liest er als „aus“.
-- `modell` gilt für die gewählte Quelle, `ollama_adresse` nur für Ollama
-- und bleibt beim Wechsel stehen, damit man zurückwechseln kann.
--
-- KEIN Schlüssel. Der API-Schlüssel liegt im Tresor der Plattform
-- (Kennung `assistent:anthropic`), nie hier.
--
-- `assistent_konten`: die Konten, für die der Mensch eingewilligt hat, dass
-- ihre Mails an die gewählte Quelle gehen, mit dem Zeitpunkt (ms seit 1970).
-- Fehlt ein Konto hier, geht für seine Mails keine Anfrage hinaus.
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

CREATE TABLE assistent (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    quelle          TEXT NOT NULL,
    modell          TEXT,
    ollama_adresse  TEXT
) STRICT;

CREATE TABLE assistent_konten (
    konto_id  TEXT PRIMARY KEY REFERENCES konten(id) ON DELETE CASCADE,
    seit      INTEGER NOT NULL
) STRICT;
