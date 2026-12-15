-- Fassung 6: Entwürfe und die Signatur.
--
-- 001 hat eine Tabelle `entwuerfe` angelegt, die nie jemand beschrieben hat —
-- sie ist auf jedem Gerät leer. Sie wird hier ersetzt: Sie kannte nur HTML,
-- keine Anhänge und keinen Ort auf dem Server.
--
-- Ein Entwurf lebt an zwei Stellen. Hier steht die maßgebliche Fassung, beim
-- Server liegt eine Kopie, damit andere Geräte und Programme ihn sehen.
-- IMAP kann eine Nachricht nicht ändern: Jede neue Fassung ist eine neue
-- Nachricht, und die alte muss danach weg. Dafür ist `entwurf_kopien` da.
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

ALTER TABLE konten ADD COLUMN signatur TEXT;

DROP TABLE entwuerfe;

CREATE TABLE entwuerfe (
    id              TEXT PRIMARY KEY,
    konto_id        TEXT NOT NULL REFERENCES konten(id) ON DELETE CASCADE,
    art             TEXT NOT NULL,
    -- Die Nachricht, auf die er sich bezieht. Nur ein Hinweis: Ihre Kennung
    -- gilt nicht mehr, sobald sie archiviert wird. Was der Entwurf von ihr
    -- braucht, steht deshalb in `antwort_auf`, `kette_json` und
    -- `entwurf_dateien`. `bezug_offen`: Das Übernehmen steht noch aus.
    bezug_nachricht_id TEXT,
    bezug_offen     INTEGER NOT NULL DEFAULT 0,
    antwort_auf     TEXT,
    kette_json      TEXT NOT NULL DEFAULT '[]',
    -- Die Empfängerfelder so, wie sie getippt wurden — auch halb fertig.
    an              TEXT NOT NULL DEFAULT '',
    kopie           TEXT NOT NULL DEFAULT '',
    blindkopie      TEXT NOT NULL DEFAULT '',
    betreff         TEXT NOT NULL DEFAULT '',
    text            TEXT NOT NULL DEFAULT '',
    -- Zählt die Oberfläche hoch. Überholt eine ältere Speicherung eine
    -- neuere, gilt die höhere Zahl.
    stand           INTEGER NOT NULL DEFAULT 0,
    -- Zählt jede echte Änderung am Inhalt, auch an den Anhängen. Ist
    -- `hochgeladen` kleiner, kennt der Server die letzte Fassung nicht.
    aenderung       INTEGER NOT NULL DEFAULT 1,
    hochgeladen     INTEGER NOT NULL DEFAULT 0,
    versuche        INTEGER NOT NULL DEFAULT 0,
    -- offen:        zu sehen und zu bearbeiten
    -- beendet:      gesendet oder verworfen. Die Zeile bleibt eine Weile
    --               stehen, damit eine verspätete Speicherung ihn nicht
    --               wiederbelebt und die Kopie beim Server noch weggeräumt
    --               werden kann.
    -- verschwunden: auf einem anderen Gerät gelöscht, gesendet oder ersetzt.
    --               Nicht mehr zu sehen, aber noch da — falls hier gerade
    --               jemand daran schreibt.
    zustand         TEXT NOT NULL DEFAULT 'offen'
                    CHECK (zustand IN ('offen', 'beendet', 'verschwunden')),
    geaendert_am    INTEGER NOT NULL
) STRICT;

CREATE INDEX entwuerfe_konto ON entwuerfe (konto_id, zustand, geaendert_am DESC);

CREATE TABLE entwurf_dateien (
    id              TEXT PRIMARY KEY,
    entwurf_id      TEXT NOT NULL REFERENCES entwuerfe(id) ON DELETE CASCADE,
    stelle          INTEGER NOT NULL,
    dateiname       TEXT NOT NULL,
    medientyp       TEXT NOT NULL,
    inhalt          BLOB NOT NULL
) STRICT;

CREATE INDEX entwurf_dateien_entwurf ON entwurf_dateien (entwurf_id, stelle);

-- Was beim Server von einem Entwurf liegt. `aktuell = 0` heisst: muss dort
-- noch gelöscht werden.
--
-- Die Zeile entsteht VOR dem Einlegen, ohne `kennung`. Stirbt die App
-- dazwischen, findet der nächste Abgleich die Nachricht über ihre Message-Id
-- wieder, statt sie doppelt liegen zu lassen.
CREATE TABLE entwurf_kopien (
    id              INTEGER PRIMARY KEY,
    entwurf_id      TEXT NOT NULL REFERENCES entwuerfe(id) ON DELETE CASCADE,
    ordner_id       TEXT NOT NULL,
    -- Die Message-Id, wenn WIR die Kopie eingelegt haben; sie ist je
    -- Fassung einmalig. NULL bei einem Entwurf aus einem anderen Programm:
    -- Dort darf über sie nichts gelöscht werden, weil manche Programme sie
    -- über mehrere Fassungen behalten.
    eigene_message_id TEXT,
    kennung         TEXT,
    -- Zu welchem Bestand die UID gehört. Passt sie nicht mehr, zeigt die
    -- UID auf eine fremde Nachricht, und gelöscht wird nichts.
    uidvalidity     INTEGER,
    aktuell         INTEGER NOT NULL DEFAULT 0,
    -- Ein Abgleich hat sie im Ordner gesehen. Erst dann heisst ihr Fehlen,
    -- dass sie jemand anderes entfernt hat.
    gesehen         INTEGER NOT NULL DEFAULT 0,
    versuche        INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE INDEX entwurf_kopien_entwurf ON entwurf_kopien (entwurf_id);
CREATE INDEX entwurf_kopien_ort ON entwurf_kopien (ordner_id, kennung);
