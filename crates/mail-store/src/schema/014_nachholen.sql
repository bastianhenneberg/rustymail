-- Fassung 14: ältere Kopfzeilen nachholen (#11666).
--
-- `ordner.vollstaendig`: Liegt alles, was der Ordner beim Server hat, auf
-- diesem Gerät? NULL heisst: nie festgestellt, dann schätzt
-- `aeltere_moeglich`. IMAP nennt eine Anzahl, an der man es ablesen kann,
-- JMAP nicht — dort bliebe der Hinweis „Ältere können noch auf dem Server
-- liegen" sonst für immer stehen, auch wenn die älteste Mail längst da ist.
--
-- `bezuege`: worauf eine Nachricht antwortet (In-Reply-To und References,
-- ohne spitze Klammern). Beim Nachholen kommt die Antwort VOR ihrer
-- Ausgangsmail, und die Ausgangsmail selbst nennt die Antwort nicht. Ohne
-- diese Tabelle stünde jedes Gespräch, das über eine Seitengrenze reicht,
-- als zwei in der Liste.
--
-- `nachrichten.bezuege_bekannt`: 0 bei allem, was vor dieser Fassung geholt
-- wurde. Das Nachholen trägt es beim ersten Mal nach. Ein eigenes Feld, weil
-- eine Nachricht ohne Bezüge keine Zeile in `bezuege` hat.
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

ALTER TABLE ordner ADD COLUMN vollstaendig INTEGER;
ALTER TABLE nachrichten ADD COLUMN bezuege_bekannt INTEGER NOT NULL DEFAULT 0;

CREATE TABLE bezuege (
    nachricht_id    TEXT NOT NULL REFERENCES nachrichten(id) ON DELETE CASCADE,
    message_id      TEXT NOT NULL,
    PRIMARY KEY (nachricht_id, message_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX bezuege_message_id ON bezuege (message_id);
