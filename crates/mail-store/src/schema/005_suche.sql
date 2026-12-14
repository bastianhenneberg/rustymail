-- Fassung 5: die Suche, diesmal befüllt.
--
-- 001 hat eine FTS5-Tabelle `suche` mit eigenem Inhalt angelegt, die nie
-- jemand befüllt hat — sie ist auf jedem Gerät leer. Sie wird hier ersetzt,
-- nicht ergänzt, aus zwei Gründen:
--
-- 1. Löschen. In der alten Tabelle hing eine Zeile an ihrer Nachricht nur
--    über die Spalte `nachricht_id UNINDEXED`. Eine Nachricht entfernen hiess
--    dort, die ganze Tabelle samt aller Textkörper zu durchsuchen — beim
--    Abgleich eines Ordners für jede verschwundene Mail einmal.
-- 2. Normalisierung. Was im Index steht, ist nicht der Text der Mail,
--    sondern seine Suchform („Grüße" → „grusse", „Müller" → „muller",
--    „Mueller" → „muller"). Die rechnet `mail-store` in Rust aus, für den
--    Index und für die Eingabe mit DERSELBEN Funktion. Der Tokenizer kennt
--    keine deutsche Ersatzschreibung; `remove_diacritics` macht aus „ä" ein
--    „a", aus „ae" aber nichts, und aus „ß" gar nichts.
--
-- Der Aufbau: Die Suchform steht in einer gewöhnlichen Tabelle `suchtext`,
-- die per Fremdschlüssel an der Nachricht hängt. Die FTS5-Tabelle liest ihren
-- Inhalt von dort (`content=`) und wird von Auslösern auf `suchtext`
-- nachgeführt — auf `suchtext`, nicht auf `nachrichten`. Damit nimmt jedes
-- Löschen einer Nachricht (Abgleich, Verschieben, Ordner zurücksetzen, Konto
-- leeren oder löschen) ihre Suchzeile über die Kaskade mit, und deren
-- Auslöser nimmt den Index mit. Die Warnung aus 001 — ein verpasstes Löschen
-- liefert Treffer auf Nachrichten, die es nicht mehr gibt — ist damit kein
-- Pflichtschritt für jeden Aufrufer mehr, sondern Folge des Schemas. Und die
-- Suchabfrage verbindet zusätzlich mit `nachrichten`, sodass selbst ein
-- veralteter Index keinen Geistertreffer zeigt.
--
-- `zeile` ist ein INTEGER PRIMARY KEY und damit die Zeilennummer selbst:
-- VACUUM nummeriert eine Tabelle ohne diesen Schlüssel neu, und dann zeigte
-- der Index auf fremde Mails.
--
-- `an` und `text` sind NULL, solange der Körper nicht im Index steht — die
-- Kopfzeilen kommen beim Abgleich, Empfänger und Text erst mit dem Körper.
-- NULL heisst „noch nicht", ein leerer Text „hat keinen".
--
-- Befüllt wird von Rust aus (Suchform), deshalb hier keine Daten: Beim
-- Öffnen des Speichers trägt `suche_kopfzeilen_nachtragen` die Kopfzeilen
-- des Bestands ein, Text und Empfänger schon geholter Körper trägt der Kern
-- aus der Rohfassung nach (`Kern::suche_nachtragen`).
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

DROP TABLE suche;

CREATE TABLE suchtext (
    zeile           INTEGER PRIMARY KEY,
    nachricht_id    TEXT NOT NULL UNIQUE REFERENCES nachrichten(id) ON DELETE CASCADE,
    betreff         TEXT NOT NULL DEFAULT '',
    von             TEXT NOT NULL DEFAULT '',
    an              TEXT,
    text            TEXT
) STRICT;

-- Von der Indexzeile zur Nachricht, ohne die Zeile selbst zu lesen: Sie
-- trägt den ganzen Text, und eine Suche nach einem häufigen Wort schlägt
-- tausende Zeilen nach. Gemessen bei 5000 Mails: ohne diesen Index 27 ms je
-- Tastendruck, fast alles im Lesen der Texte.
CREATE INDEX suchtext_zur_nachricht ON suchtext (zeile, nachricht_id);

-- Präfix-Indizes für ein bis drei Zeichen: Gesucht wird bei jedem
-- Tastendruck, und die ersten Buchstaben eines Wortes sind genau die
-- Präfixe, die ohne eigenen Index die ganze Wortliste ablaufen.
CREATE VIRTUAL TABLE suche USING fts5 (
    betreff,
    von,
    an,
    text,
    content = 'suchtext',
    content_rowid = 'zeile',
    prefix = '1 2 3',
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER suchtext_eingefuegt AFTER INSERT ON suchtext BEGIN
    INSERT INTO suche (rowid, betreff, von, an, text)
    VALUES (new.zeile, new.betreff, new.von, new.an, new.text);
END;

CREATE TRIGGER suchtext_geloescht AFTER DELETE ON suchtext BEGIN
    INSERT INTO suche (suche, rowid, betreff, von, an, text)
    VALUES ('delete', old.zeile, old.betreff, old.von, old.an, old.text);
END;

-- Nur bei echter Änderung neu indizieren: Jeder Abgleich schreibt die
-- Kopfzeilen der neuesten Nachrichten erneut, und meistens ist nichts anders.
CREATE TRIGGER suchtext_geaendert AFTER UPDATE ON suchtext
WHEN old.betreff IS NOT new.betreff OR old.von IS NOT new.von
  OR old.an IS NOT new.an OR old.text IS NOT new.text
BEGIN
    INSERT INTO suche (suche, rowid, betreff, von, an, text)
    VALUES ('delete', old.zeile, old.betreff, old.von, old.an, old.text);
    INSERT INTO suche (rowid, betreff, von, an, text)
    VALUES (new.zeile, new.betreff, new.von, new.an, new.text);
END;
