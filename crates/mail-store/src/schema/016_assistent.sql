-- Fassung 16: Der Postfachassistent (#11750).
--
-- `assistent_quellen`: je eingerichteter Quelle eine Zeile. `kennung` ist
-- eindeutig, `art` sagt, wie sie zu fragen ist ('anthropic', 'ollama').
-- Heute gibt es je Art höchstens eine Zeile, mit der Art als Kennung. Spätere
-- Arten passen ohne Umbau hinein: 'openai_kompatibel' (OpenRouter, Gemini,
-- Grok/Groq …) mit mehreren Einträgen, je eigener Kennung, Adresse und
-- Modell; ein lokal angemeldetes Programm ohne Schlüssel. Deshalb ist `art`
-- ein freier Name ohne CHECK — eine CHECK-Liste lässt sich in SQLite nicht
-- ändern, nur die Tabelle neu bauen. Eine Art, die der Kern nicht kennt
-- (Datenbank einer neueren Fassung), liest er als „aus“.
-- Jede Quelle behält ihre Angaben, auch wenn eine andere gewählt ist.
--
-- `assistent`: höchstens eine Zeile, welche Quelle gewählt ist. Fehlt sie
-- oder ist `gewaehlt` leer, ist der Assistent aus. Gilt für alle Konten.
--
-- KEIN Schlüssel. Ein API-Schlüssel liegt im Tresor der Plattform unter
-- `assistent:<kennung>`, nie hier.
--
-- `assistent_konten`: die Konten, für die der Mensch eingewilligt hat, dass
-- ihre Mails an die gewählte Quelle gehen, mit dem Zeitpunkt (ms seit 1970).
-- Fehlt ein Konto hier, geht für seine Mails keine Anfrage hinaus.
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

CREATE TABLE assistent_quellen (
    kennung  TEXT PRIMARY KEY,
    art      TEXT NOT NULL,
    adresse  TEXT,
    modell   TEXT
) STRICT;

CREATE TABLE assistent (
    id        INTEGER PRIMARY KEY CHECK (id = 1),
    gewaehlt  TEXT REFERENCES assistent_quellen(kennung) ON DELETE SET NULL
) STRICT;

CREATE TABLE assistent_konten (
    konto_id  TEXT PRIMARY KEY REFERENCES konten(id) ON DELETE CASCADE,
    seit      INTEGER NOT NULL
) STRICT;
