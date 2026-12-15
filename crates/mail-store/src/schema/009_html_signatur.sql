-- Fassung 9: HTML-Signaturen mit Bildern (#11448).
--
-- Bisher war die Signatur Klartext (`konten.signatur`, Fassung 6). Die bleibt,
-- wie sie ist: Wer eine Klartext-Signatur hat, behält sie, und wer auf HTML
-- umstellt und zurück, findet seinen Text wieder.
--
-- `signatur_art` sagt, welche gilt. Vorgabe `text` — so gilt für jedes
-- bestehende Konto nach dieser Wanderung genau das, was vorher galt.
--
-- `signatur_html` ist schon bereinigt (`mail_core::signatur`), und die Bilder
-- darin zeigen nur noch auf `cid:`. Die Bilder selbst liegen in
-- `signatur_bilder` als BLOB und nicht als Datei im Datenverzeichnis:
-- - wie `entwurf_dateien` — eine Stelle, ein Weg, keine Pfade;
-- - sie gehen über den Fremdschlüssel mit dem Konto weg, ohne Aufräumlauf;
-- - Desktop, Android und iOS haben verschiedene Datenverzeichnisse, die
--   Datenbank ist überall dieselbe;
-- - je Bild höchstens 1 MB (geprüft im Kern), das trägt SQLite mühelos.
--
-- Eigene Datei statt Änderung an 006 — siehe 001.

ALTER TABLE konten ADD COLUMN signatur_art TEXT NOT NULL DEFAULT 'text'
    CHECK (signatur_art IN ('text', 'html'));
ALTER TABLE konten ADD COLUMN signatur_html TEXT;

CREATE TABLE signatur_bilder (
    konto_id        TEXT NOT NULL REFERENCES konten(id) ON DELETE CASCADE,
    -- Ohne spitze Klammern, so wie sie im HTML nach `cid:` steht.
    content_id      TEXT NOT NULL,
    stelle          INTEGER NOT NULL,
    dateiname       TEXT NOT NULL,
    medientyp       TEXT NOT NULL,
    inhalt          BLOB NOT NULL,
    PRIMARY KEY (konto_id, content_id)
) STRICT;

-- Die HTML-Signatur des Kontos geht mit dieser Mail. Sie steht nicht im
-- Text des Entwurfs, sondern wird beim Bauen eingesetzt — so wird sie beim
-- Wiederöffnen nicht verdoppelt und lässt sich je Mail abschalten.
-- Klartext-Signaturen stehen weiter im Text; für sie bleibt das 0.
ALTER TABLE entwuerfe ADD COLUMN mit_signatur INTEGER NOT NULL DEFAULT 0;
