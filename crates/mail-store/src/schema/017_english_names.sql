-- Version 17: English names for every table, column, index and trigger (#11774, R5).
--
-- Only names change. Every value stays byte for byte: states such as 'offen',
-- protocols, kinds such as 'claude_abo', the German serde keys inside the JSON
-- columns. The comments that earlier migrations wrote into their CREATE
-- statements stay in the stored schema as they are; RENAME changes names only.
--
-- The whole file runs in one transaction like every migration (`Store::migrate`):
-- either everything is new or everything is old. Before it runs, the store
-- writes a copy of the database next to it (`postfach.sqlite3.vor-017`).
--
-- RENAME needs `legacy_alter_table` to be off (the default), otherwise
-- references in foreign keys are not rewritten. The test
-- `migration_17_renames_every_name` checks it.
--
-- A new file instead of a change to 001–016: see 001.

-- 1. The search index. An FTS5 table cannot rename its columns, and
--    `content = 'suchtext'` / `content_rowid = 'zeile'` are text in its
--    definition: after renaming `suchtext` the index would point at nothing.
--    It is derived data, so it is dropped here (with its shadow tables and
--    triggers) and rebuilt from `search_text` further down.
DROP TRIGGER suchtext_eingefuegt;
DROP TRIGGER suchtext_geloescht;
DROP TRIGGER suchtext_geaendert;
DROP TABLE suche;

-- 2. Indexes: renaming an index means dropping and creating it. They come
--    back in step 5 with the same columns, order, DESC and WHERE.
DROP INDEX nachrichten_thread;
DROP INDEX nachrichten_ordner_zeit;
DROP INDEX nachrichten_message_id;
DROP INDEX nachrichten_ungelesen;
DROP INDEX nachrichten_betreff_norm;
DROP INDEX nachrichten_anhang_offen;
DROP INDEX entwuerfe_konto;
DROP INDEX entwurf_dateien_entwurf;
DROP INDEX entwurf_kopien_entwurf;
DROP INDEX entwurf_kopien_ort;
DROP INDEX schlummernd_faellig;
DROP INDEX bezuege_message_id;
DROP INDEX suchtext_zur_nachricht;

-- 3. Tables, then columns. RENAME rewrites the REFERENCES clauses and CHECK
--    constraints of every table, and `sqlite_sequence` for `queue`.
ALTER TABLE konten RENAME TO accounts;
ALTER TABLE ordner RENAME TO folders;
ALTER TABLE nachrichten RENAME TO messages;
ALTER TABLE koerper RENAME TO bodies;
ALTER TABLE anhaenge RENAME TO attachments;
ALTER TABLE ausstehend RENAME TO queue;
ALTER TABLE entwuerfe RENAME TO drafts;
ALTER TABLE entwurf_dateien RENAME TO draft_files;
ALTER TABLE entwurf_kopien RENAME TO draft_copies;
ALTER TABLE schlummernd RENAME TO snoozed;
ALTER TABLE signatur_bilder RENAME TO signature_images;
ALTER TABLE suchtext RENAME TO search_text;
ALTER TABLE bilderfreigaben RENAME TO remote_content_permissions;
ALTER TABLE bezuege RENAME TO message_references;
ALTER TABLE assistent RENAME TO assistant;
ALTER TABLE assistent_quellen RENAME TO assistant_sources;
ALTER TABLE assistent_konten RENAME TO assistant_accounts;

ALTER TABLE accounts RENAME COLUMN beschriftung TO label;
ALTER TABLE accounts RENAME COLUMN adresse TO address;
ALTER TABLE accounts RENAME COLUMN protokoll TO protocol;
ALTER TABLE accounts RENAME COLUMN zugang_json TO server_access_json;
ALTER TABLE accounts RENAME COLUMN tresor_kennung TO keyring_id;
ALTER TABLE accounts RENAME COLUMN zuletzt_geprueft_am TO last_checked_at;
ALTER TABLE accounts RENAME COLUMN gesundheit TO health;
ALTER TABLE accounts RENAME COLUMN absendername TO sender_name;
ALTER TABLE accounts RENAME COLUMN signatur TO signature;
ALTER TABLE accounts RENAME COLUMN signatur_art TO signature_kind;
ALTER TABLE accounts RENAME COLUMN signatur_html TO signature_html;
ALTER TABLE accounts RENAME COLUMN formatiert TO formatted;

ALTER TABLE folders RENAME COLUMN konto_id TO account_id;
ALTER TABLE folders RENAME COLUMN pfad TO path;
ALTER TABLE folders RENAME COLUMN trenner TO delimiter;
ALTER TABLE folders RENAME COLUMN rolle TO role;
ALTER TABLE folders RENAME COLUMN gesamt TO total;
ALTER TABLE folders RENAME COLUMN ungelesen TO unread;
ALTER TABLE folders RENAME COLUMN abgeglichen_am TO synced_at;
ALTER TABLE folders RENAME COLUMN server_anzahl TO server_count;
ALTER TABLE folders RENAME COLUMN zustand TO state;
ALTER TABLE folders RENAME COLUMN sortierung TO sort_order;
ALTER TABLE folders RENAME COLUMN vollstaendig TO complete;

ALTER TABLE messages RENAME COLUMN konto_id TO account_id;
ALTER TABLE messages RENAME COLUMN ordner_id TO folder_id;
ALTER TABLE messages RENAME COLUMN server_kennung TO server_id;
ALTER TABLE messages RENAME COLUMN thread_schluessel TO thread_key;
ALTER TABLE messages RENAME COLUMN betreff TO subject;
ALTER TABLE messages RENAME COLUMN von_name TO from_name;
ALTER TABLE messages RENAME COLUMN von_adresse TO from_address;
ALTER TABLE messages RENAME COLUMN gesendet_am TO sent_at;
ALTER TABLE messages RENAME COLUMN empfangen_am TO received_at;
ALTER TABLE messages RENAME COLUMN groesse TO size;
ALTER TABLE messages RENAME COLUMN flaggen TO flags;
ALTER TABLE messages RENAME COLUMN hat_anhang TO has_attachment;
ALTER TABLE messages RENAME COLUMN koerper_geholt TO body_fetched;
ALTER TABLE messages RENAME COLUMN gelesen TO seen;
ALTER TABLE messages RENAME COLUMN markiert TO flagged;
ALTER TABLE messages RENAME COLUMN betreff_normalisiert TO subject_normalized;
ALTER TABLE messages RENAME COLUMN empfaenger TO recipients;
ALTER TABLE messages RENAME COLUMN bezuege_bekannt TO references_known;
ALTER TABLE messages RENAME COLUMN anhang_bekannt TO attachment_checked;

ALTER TABLE bodies RENAME COLUMN nachricht_id TO local_id;
ALTER TABLE bodies RENAME COLUMN roh TO raw;

ALTER TABLE attachments RENAME COLUMN nachricht_id TO local_id;
ALTER TABLE attachments RENAME COLUMN dateiname TO filename;
ALTER TABLE attachments RENAME COLUMN medientyp TO media_type;
ALTER TABLE attachments RENAME COLUMN groesse TO size;
ALTER TABLE attachments RENAME COLUMN pfad TO path;

ALTER TABLE queue RENAME COLUMN konto_id TO account_id;
ALTER TABLE queue RENAME COLUMN art TO kind;
ALTER TABLE queue RENAME COLUMN nutzlast_json TO payload_json;
ALTER TABLE queue RENAME COLUMN angelegt_am TO created_at;
ALTER TABLE queue RENAME COLUMN versuche TO attempts;
ALTER TABLE queue RENAME COLUMN letzter_fehler TO last_error;

ALTER TABLE drafts RENAME COLUMN konto_id TO account_id;
ALTER TABLE drafts RENAME COLUMN art TO kind;
ALTER TABLE drafts RENAME COLUMN bezug_nachricht_id TO reference_id;
ALTER TABLE drafts RENAME COLUMN bezug_offen TO reference_pending;
ALTER TABLE drafts RENAME COLUMN antwort_auf TO in_reply_to;
ALTER TABLE drafts RENAME COLUMN kette_json TO chain_json;
ALTER TABLE drafts RENAME COLUMN an TO to_addresses;
ALTER TABLE drafts RENAME COLUMN kopie TO cc_addresses;
ALTER TABLE drafts RENAME COLUMN blindkopie TO bcc_addresses;
ALTER TABLE drafts RENAME COLUMN betreff TO subject;
ALTER TABLE drafts RENAME COLUMN stand TO version;
ALTER TABLE drafts RENAME COLUMN aenderung TO revision;
ALTER TABLE drafts RENAME COLUMN hochgeladen TO uploaded_revision;
ALTER TABLE drafts RENAME COLUMN versuche TO attempts;
ALTER TABLE drafts RENAME COLUMN zustand TO state;
ALTER TABLE drafts RENAME COLUMN geaendert_am TO changed_at;
ALTER TABLE drafts RENAME COLUMN versand_message_id TO submission_message_id;
ALTER TABLE drafts RENAME COLUMN versand_am TO submitted_at;
ALTER TABLE drafts RENAME COLUMN mit_signatur TO with_signature;

ALTER TABLE draft_files RENAME COLUMN entwurf_id TO draft_id;
ALTER TABLE draft_files RENAME COLUMN stelle TO position;
ALTER TABLE draft_files RENAME COLUMN dateiname TO filename;
ALTER TABLE draft_files RENAME COLUMN medientyp TO media_type;
ALTER TABLE draft_files RENAME COLUMN inhalt TO content;

ALTER TABLE draft_copies RENAME COLUMN entwurf_id TO draft_id;
ALTER TABLE draft_copies RENAME COLUMN ordner_id TO folder_id;
ALTER TABLE draft_copies RENAME COLUMN eigene_message_id TO own_message_id;
ALTER TABLE draft_copies RENAME COLUMN kennung TO remote_id;
ALTER TABLE draft_copies RENAME COLUMN aktuell TO is_current;
ALTER TABLE draft_copies RENAME COLUMN gesehen TO seen;
ALTER TABLE draft_copies RENAME COLUMN versuche TO attempts;

ALTER TABLE snoozed RENAME COLUMN konto_id TO account_id;
ALTER TABLE snoozed RENAME COLUMN thread_schluessel TO thread_key;
ALTER TABLE snoozed RENAME COLUMN bis TO until;
ALTER TABLE snoozed RENAME COLUMN schluesselwort TO keyword;
ALTER TABLE snoozed RENAME COLUMN geweckt_am TO woken_at;

ALTER TABLE signature_images RENAME COLUMN konto_id TO account_id;
ALTER TABLE signature_images RENAME COLUMN stelle TO position;
ALTER TABLE signature_images RENAME COLUMN dateiname TO filename;
ALTER TABLE signature_images RENAME COLUMN medientyp TO media_type;
ALTER TABLE signature_images RENAME COLUMN inhalt TO content;

ALTER TABLE search_text RENAME COLUMN zeile TO id;
ALTER TABLE search_text RENAME COLUMN nachricht_id TO local_id;
ALTER TABLE search_text RENAME COLUMN betreff TO subject;
ALTER TABLE search_text RENAME COLUMN von TO sender;
ALTER TABLE search_text RENAME COLUMN an TO recipients;

ALTER TABLE remote_content_permissions RENAME COLUMN absender TO sender;
ALTER TABLE remote_content_permissions RENAME COLUMN seit TO since;

ALTER TABLE message_references RENAME COLUMN nachricht_id TO local_id;

ALTER TABLE assistant RENAME COLUMN gewaehlt TO selected;

ALTER TABLE assistant_sources RENAME COLUMN kennung TO id;
ALTER TABLE assistant_sources RENAME COLUMN art TO kind;
ALTER TABLE assistant_sources RENAME COLUMN adresse TO address;
ALTER TABLE assistant_sources RENAME COLUMN modell TO model;

ALTER TABLE assistant_accounts RENAME COLUMN konto_id TO account_id;
ALTER TABLE assistant_accounts RENAME COLUMN seit TO since;

-- 4. The search index again, under the new names, filled from `search_text`.
CREATE VIRTUAL TABLE search USING fts5 (
    subject,
    sender,
    recipients,
    text,
    content = 'search_text',
    content_rowid = 'id',
    prefix = '1 2 3',
    tokenize = 'unicode61 remove_diacritics 2'
);

INSERT INTO search (search) VALUES ('rebuild');

CREATE TRIGGER search_text_inserted AFTER INSERT ON search_text BEGIN
    INSERT INTO search (rowid, subject, sender, recipients, text)
    VALUES (new.id, new.subject, new.sender, new.recipients, new.text);
END;

CREATE TRIGGER search_text_deleted AFTER DELETE ON search_text BEGIN
    INSERT INTO search (search, rowid, subject, sender, recipients, text)
    VALUES ('delete', old.id, old.subject, old.sender, old.recipients, old.text);
END;

-- Only re-index on a real change: every sync writes the headers of the
-- newest messages again, and usually nothing is different.
CREATE TRIGGER search_text_updated AFTER UPDATE ON search_text
WHEN old.subject IS NOT new.subject OR old.sender IS NOT new.sender
  OR old.recipients IS NOT new.recipients OR old.text IS NOT new.text
BEGIN
    INSERT INTO search (search, rowid, subject, sender, recipients, text)
    VALUES ('delete', old.id, old.subject, old.sender, old.recipients, old.text);
    INSERT INTO search (rowid, subject, sender, recipients, text)
    VALUES (new.id, new.subject, new.sender, new.recipients, new.text);
END;

-- 5. The indexes from step 2.
CREATE INDEX messages_thread ON messages (thread_key, sent_at DESC);
CREATE INDEX messages_folder_time ON messages (folder_id, sent_at DESC);
CREATE INDEX messages_message_id ON messages (message_id);
CREATE INDEX messages_unread ON messages (folder_id, seen);
CREATE INDEX messages_subject_normalized ON messages (subject_normalized, sent_at DESC);
CREATE INDEX messages_attachment_unchecked ON messages (folder_id, sent_at DESC)
    WHERE attachment_checked = 0;
CREATE INDEX drafts_account ON drafts (account_id, state, changed_at DESC);
CREATE INDEX draft_files_draft ON draft_files (draft_id, position);
CREATE INDEX draft_copies_draft ON draft_copies (draft_id);
CREATE INDEX draft_copies_location ON draft_copies (folder_id, remote_id);
CREATE INDEX snoozed_due ON snoozed (account_id, woken_at, until);
CREATE INDEX message_references_message_id ON message_references (message_id);
CREATE INDEX search_text_to_message ON search_text (id, local_id);

-- 6. The list of migrations itself. `Store::migrate` writes the row for this
--    migration into whichever of the two exists after the file has run.
ALTER TABLE wanderungen RENAME TO migrations;
ALTER TABLE migrations RENAME COLUMN gelaufen_am TO applied_at;
