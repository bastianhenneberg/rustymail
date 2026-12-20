-- Fassung 15: Hat die Nachricht einen Anhang? (#11665)
--
-- `nachrichten.hat_anhang` gibt es seit Fassung 1, gesetzt hat es nie jemand.
-- `anhang_bekannt` sagt, ob der Wert festgestellt ist. 0 bei allem, was vor
-- dieser Fassung da war, und bei jeder neuen Nachricht, bis der Kern beim
-- Server nach ihrem Aufbau gefragt oder ihren Körper geladen hat. So wird
-- jede genau einmal gefragt.
--
-- Der Teilindex hält die Frage „fehlt noch etwas?" nach jedem Abgleich
-- billig: Ist nichts offen, ist er leer.
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

ALTER TABLE nachrichten ADD COLUMN anhang_bekannt INTEGER NOT NULL DEFAULT 0;

CREATE INDEX nachrichten_anhang_offen ON nachrichten (ordner_id, gesendet_am DESC)
    WHERE anhang_bekannt = 0;
