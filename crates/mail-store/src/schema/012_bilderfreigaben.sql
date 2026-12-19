-- Fassung 12: Absender, deren externe Bilder ohne Nachfrage laden (#11657).
--
-- Je Adresse, kleingeschrieben (`mail_core::bilderfreigabe`), nicht je Domain:
-- Wer den Newsletter eines Anbieters freigibt, meint nicht alle, die dort ein
-- Postfach haben. Sie gilt für alle Konten auf diesem Gerät.
--
-- Ob eine Nachricht wirklich von dieser Adresse kommt, steht NICHT hier: Das
-- liest der Kern aus ihrer Rohfassung. Wo Bilder zu sehen wären, liegt die
-- immer schon da, auch bei Bestand von vor dieser Fassung.
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

CREATE TABLE bilderfreigaben (
    absender TEXT PRIMARY KEY,
    seit     INTEGER NOT NULL
) STRICT;
