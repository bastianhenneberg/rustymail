-- Fassung 8: Ein Entwurf, der gerade gesendet wird (Bug #1851).
--
-- Senden und Beenden sind zwei Schritte. Stirbt die App dazwischen, ist die
-- Mail draussen und der Entwurf noch da — und wer ihn noch einmal sendet,
-- verschickt ihn doppelt. Deshalb wird VOR dem Einliefern festgeschrieben,
-- unter welcher Message-Id er hinausgeht. Steht sie beim nächsten Abgleich
-- noch da, sieht der Kern in „Gesendet" nach: Liegt sie dort, ist der Entwurf
-- gesendet; sonst entscheidet die Person. Still noch einmal gesendet wird nie.
--
-- 007 gehört der Gesprächsliste (anderer Zweig); diese Datei braucht sie nicht.
-- Eigene Datei statt Änderung an 006 — siehe 001.

ALTER TABLE entwuerfe ADD COLUMN versand_message_id TEXT;
ALTER TABLE entwuerfe ADD COLUMN versand_am INTEGER;
