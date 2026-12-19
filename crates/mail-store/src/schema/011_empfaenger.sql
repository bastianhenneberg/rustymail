-- Fassung 11: an wen eine Nachricht ging (#11648).
--
-- Für „Gesendet“: Dort ist der Absender man selbst, und die Liste soll den
-- Empfänger nennen. Bisher stand er nur in der Rohfassung, und die ist erst
-- geholt, wenn jemand die Mail geöffnet hat.
--
-- `empfaenger` ist JSON, geschrieben und gelesen in `mail_core::gegenueber`:
-- zwei Listen, An und Kopie, darin je Person Name (oder null) und Adresse —
--     [[["Eva Klein","eva@beispiel.de"]],[[null,"max@beispiel.de"]]]
-- Eine Spalte und keine Tabelle: Gelesen wird sie nur als Ganzes, für eine
-- Zeile der Liste. Höchstens zwanzig je Liste; die vollständige Angabe steht
-- in der Rohfassung.
--
-- NULL heisst „noch nicht bekannt“, zwei leere Listen „hat keine“. Befüllt
-- wird beim Abgleich aus den Kopfzeilen. Bestand, dessen Rohfassung da ist,
-- trägt der Kern im Hintergrund nach (`Kern::suche_nachtragen`).
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

ALTER TABLE nachrichten ADD COLUMN empfaenger TEXT;
