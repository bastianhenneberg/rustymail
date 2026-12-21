-- Wessen Zeilen `empfangsserver` schreibt, etwa `stalwart`. Leer: kein Beweis,
-- auch wenn `empfangsserver` dasteht.
ALTER TABLE konten ADD COLUMN schreiber TEXT;

-- Bis hierher galt die Regel ohne Schreiber. Auf einem Stalwart erfüllt sie
-- nur eine Fälschung.
UPDATE mails SET absender = NULL;
