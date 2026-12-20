-- Fassung 13: Wonach die Mailliste eines Ordners sortiert ist (#11664).
--
-- Am Ordner und nicht in einer eigenen Tabelle: Die Wahl geht mit ihm und
-- mit seinem Konto weg, ohne Aufräumlauf. NULL heisst: nie gewählt, also
-- neueste zuerst. Die Werte schreibt und liest `mail_core::sortierung`; was
-- sie nicht kennt, gilt als nie gewählt.
--
-- Der Filter steht bewusst NICHT hier: Wer morgen den Posteingang öffnet,
-- soll alles sehen und nicht, was er gestern ausgeblendet hat.
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

ALTER TABLE ordner ADD COLUMN sortierung TEXT;
