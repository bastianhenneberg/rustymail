-- Fassung 7: Schlummern, je Nachricht und nicht je Gespräch.
--
-- Ein geschlummertes Gespräch liegt beim Server im Ordner „Schlummern", jede
-- Nachricht mit dem Schlüsselwort `$schlummer-<unixsekunden>`. So sieht
-- jedes Gerät, wann es wiederkommt, und das Gerät, das gerade läuft, weckt
-- für alle. Diese Tabelle ist die Kopie davon auf dem Gerät: Der Wecker muss
-- auch ohne Netz wissen, was fällig ist.
--
-- Je Nachricht über die Message-ID, weil die Kennung beim Umzug wechselt
-- (IMAP vergibt im Zielordner eine neue UID) — die Message-ID nicht.
--
-- `geweckt_am`: gesetzt, sobald es wieder da ist. Ein Umzug behält das
-- Datum der Mail; ohne diese Spalte käme ein drei Wochen altes Gespräch
-- unten in der Liste zurück, wo es keiner sieht. Die Gesprächsliste
-- sortiert nach dem Späteren von beidem.
--
-- Die Tabelle `schlummer` aus 001 kommt weg: Sie hing am Gespräch, nicht an
-- der Nachricht, und wurde nie beschrieben (`Kern::schlummern` gab bis
-- hierher nur einen Fehler zurück).
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

DROP INDEX IF EXISTS schlummer_faellig;
DROP TABLE IF EXISTS schlummer;

CREATE TABLE schlummernd (
    konto_id          TEXT NOT NULL REFERENCES konten(id) ON DELETE CASCADE,
    message_id        TEXT NOT NULL,
    thread_schluessel TEXT NOT NULL,
    bis               INTEGER NOT NULL,
    schluesselwort    TEXT NOT NULL,
    geweckt_am        INTEGER,
    PRIMARY KEY (konto_id, message_id)
) STRICT;

CREATE INDEX schlummernd_faellig ON schlummernd (konto_id, geweckt_am, bis);
