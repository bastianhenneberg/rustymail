-- Fassung 4: der Stand, an dem sich der nächste Abgleich misst.
--
-- Bisher holte jeder Abgleich die neuesten 200 Kopfzeilen, auch wenn sich
-- nichts getan hatte. Mit diesen Spalten fragt er nur noch nach dem, was
-- seit dem letzten Mal anders ist:
--
-- - `uidnext` (IMAP): Alles ab dieser UID ist neu.
-- - `server_anzahl` (IMAP EXISTS): Geht die Rechnung „alt + neu = jetzt"
--   nicht auf, ist etwas verschwunden. Eigene Spalte und nicht `gesamt`:
--   `gesamt` zeigt die Oberfläche an, das hier ist Abgleichbuchhaltung.
-- - `zustand` (JMAP `state`): Ausgangspunkt für `Email/changes`.
--
-- `uidvalidity` und `highestmodseq` stehen schon seit 001 in der Tabelle.
-- Ändert sich die UIDVALIDITY, wird der ganze Stand mit verworfen
-- (`ordner_zuruecksetzen`).
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

ALTER TABLE ordner ADD COLUMN uidnext INTEGER;
ALTER TABLE ordner ADD COLUMN server_anzahl INTEGER;
ALTER TABLE ordner ADD COLUMN zustand TEXT;
