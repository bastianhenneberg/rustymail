//! Drafts and the signature.
//!
//! Two promises stand behind this module:
//!
//! - **What is saved is there immediately.** No network, no queue; the server
//!   gets its copy afterwards.
//! - **A copy at the server is only deleted once a newer one lies there** (or
//!   the draft has been sent or discarded), and only the one that is known for
//!   certain to be it.

use rusqlite::{OptionalExtension, params};

use crate::{MAX_ATTEMPTS, Result, Store};

/// What the person wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftFields {
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    /// The account's HTML signature goes along (`009_html_signatur.sql`). It
    /// is not in `text`.
    pub with_signature: bool,
    /// The document as HTML (`010_formatiert.sql`); `None` for "plain text".
    pub html: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftRow {
    pub id: String,
    pub account_id: String,
    pub kind: String,
    pub reference_id: Option<String>,
    /// What the draft needs from its reference has not been taken over yet.
    pub reference_pending: bool,
    pub in_reply_to: Option<String>,
    pub chain_json: String,
    pub fields: DraftFields,
    pub version: i64,
    pub revision: i64,
    pub uploaded_revision: i64,
    /// `offen`, `beendet` or `verschwunden` (open, finished, vanished); see
    /// `006_entwuerfe.sql`.
    pub state: String,
    pub changed_at: i64,
    pub has_attachment: bool,
    /// It was sent, and whether the mail is out is not certain yet: Message-Id
    /// and time of the attempt (`008_entwurf_versand.sql`).
    pub submission: Option<Submission>,
}

/// A send attempt that is not finished yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    /// Without angle brackets.
    pub message_id: String,
    pub at: i64,
}

/// A new draft, before it has a row.
#[derive(Debug, Clone)]
pub struct DraftHeader<'a> {
    pub id: &'a str,
    pub account_id: &'a str,
    pub kind: &'a str,
    pub reference_id: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftFile {
    pub id: String,
    pub filename: String,
    pub media_type: String,
    pub size: u64,
}

/// An image in the text of a draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftImage {
    /// Without angle brackets.
    pub content_id: String,
    pub filename: String,
    pub media_type: String,
    pub content: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftFileContent {
    pub filename: String,
    pub media_type: String,
    pub content: Vec<u8>,
}

/// What became of a save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    New,
    Changed,
    Unchanged,
    /// Superseded by a newer save, or the draft has already been sent or
    /// discarded. Nothing written.
    Skipped,
}

/// A copy at the server that has to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftCopy {
    pub id: i64,
    pub folder_id: String,
    pub own_message_id: Option<String>,
    pub remote_id: Option<String>,
    pub uidvalidity: Option<u32>,
}

/// A draft in the server's folder that has no own draft here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerDraft {
    pub local_id: String,
    pub subject: String,
    pub sent_at: i64,
    pub has_attachment: bool,
}

const COLUMNS: &str = "e.id, e.account_id, e.kind, e.reference_id, e.reference_pending,
    e.in_reply_to, e.chain_json, e.to_addresses, e.cc_addresses, e.bcc_addresses, e.subject, e.text,
    e.version, e.revision, e.uploaded_revision, e.state, e.changed_at,
    EXISTS (SELECT 1 FROM draft_files d WHERE d.draft_id = e.id AND d.content_id IS NULL),
    e.submission_message_id, e.submitted_at, e.with_signature, e.html";

fn read_draft(row: &rusqlite::Row<'_>) -> rusqlite::Result<DraftRow> {
    Ok(DraftRow {
        id: row.get(0)?,
        account_id: row.get(1)?,
        kind: row.get(2)?,
        reference_id: row.get(3)?,
        reference_pending: row.get(4)?,
        in_reply_to: row.get(5)?,
        chain_json: row.get(6)?,
        fields: DraftFields {
            to: row.get(7)?,
            cc: row.get(8)?,
            bcc: row.get(9)?,
            subject: row.get(10)?,
            text: row.get(11)?,
            with_signature: row.get(20)?,
            html: row.get(21)?,
        },
        version: row.get(12)?,
        revision: row.get(13)?,
        uploaded_revision: row.get(14)?,
        state: row.get(15)?,
        changed_at: row.get(16)?,
        has_attachment: row.get(17)?,
        submission: match (row.get::<_, Option<String>>(18)?, row.get(19)?) {
            (Some(message_id), Some(at)) => Some(Submission { message_id, at }),
            _ => None,
        },
    })
}

impl Store {
    pub fn signature(&self, account_id: &str) -> Result<Option<String>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT signature FROM accounts WHERE id = ?1",
                [account_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten())
    }

    /// A separate path next to `write_account`, which leaves the signature
    /// alone. `false` if the account does not exist.
    pub fn write_signature(&self, account_id: &str, signature: Option<&str>) -> Result<bool> {
        Ok(self.connection().execute(
            "UPDATE accounts SET signature = ?2 WHERE id = ?1",
            params![account_id, signature],
        )? > 0)
    }

    pub fn draft(&self, id: &str) -> Result<Option<DraftRow>> {
        Ok(self
            .connection()
            .query_row(
                &format!("SELECT {COLUMNS} FROM drafts e WHERE e.id = ?1"),
                [id],
                read_draft,
            )
            .optional()?)
    }

    /// All visible drafts of an account, newest first.
    pub fn pending_drafts(&self, account_id: &str) -> Result<Vec<DraftRow>> {
        let mut query = self.connection().prepare(&format!(
            "SELECT {COLUMNS} FROM drafts e
             WHERE e.account_id = ?1 AND e.state = 'offen'
             ORDER BY e.changed_at DESC"
        ))?;
        Ok(query
            .query_map([account_id], read_draft)?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Creates a draft or continues its text.
    pub fn write_draft(
        &mut self,
        header: &DraftHeader<'_>,
        fields: &DraftFields,
        version: i64,
        now: i64,
    ) -> Result<Saved> {
        let Some(old) = self.draft(header.id)? else {
            self.connection().execute(
                "INSERT INTO drafts
                    (id, account_id, kind, reference_id, reference_pending,
                     to_addresses, cc_addresses, bcc_addresses, subject, text, version, changed_at, with_signature, html)
                 VALUES (?1, ?2, ?3, ?4, ?4 IS NOT NULL, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    header.id,
                    header.account_id,
                    header.kind,
                    header.reference_id,
                    fields.to,
                    fields.cc,
                    fields.bcc,
                    fields.subject,
                    fields.text,
                    version,
                    now,
                    fields.with_signature,
                    fields.html,
                ],
            )?;
            return Ok(Saved::New);
        };
        if old.state == "beendet" || version <= old.version {
            return Ok(Saved::Skipped);
        }
        if &old.fields == fields {
            self.connection().execute(
                "UPDATE drafts SET version = ?2 WHERE id = ?1",
                params![header.id, version],
            )?;
            return Ok(Saved::Unchanged);
        }
        self.connection().execute(
            "UPDATE drafts SET
                to_addresses = ?2, cc_addresses = ?3, bcc_addresses = ?4, subject = ?5, text = ?6,
                version = ?7, changed_at = ?8, with_signature = ?9, html = ?10,
                revision = revision + 1, attempts = 0, state = 'offen'
             WHERE id = ?1",
            params![
                header.id,
                fields.to,
                fields.cc,
                fields.bcc,
                fields.subject,
                fields.text,
                version,
                now,
                fields.with_signature,
                fields.html,
            ],
        )?;
        Ok(Saved::Changed)
    }

    /// Takes over what the draft needs from its reference. After that it does
    /// without the original. If already taken over, nothing happens; otherwise
    /// forwarded attachments would hang on it twice.
    pub fn write_draft_reference(
        &mut self,
        id: &str,
        in_reply_to: Option<&str>,
        chain_json: &str,
        files: &[(String, DraftFileContent)],
    ) -> Result<()> {
        let tx = self.connection.transaction()?;
        let pending = tx.execute(
            "UPDATE drafts SET in_reply_to = ?2, chain_json = ?3, reference_pending = 0,
                    revision = revision + 1
             WHERE id = ?1 AND reference_pending = 1",
            params![id, in_reply_to, chain_json],
        )?;
        if pending > 0 {
            append_files(&tx, id, files)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Attaches files. `false` if the draft does not exist (any more).
    pub fn add_draft_files(
        &mut self,
        id: &str,
        files: &[(String, DraftFileContent)],
        now: i64,
    ) -> Result<bool> {
        let tx = self.connection.transaction()?;
        let existing = tx.execute(
            "UPDATE drafts SET revision = revision + 1, attempts = 0,
                    state = 'offen', changed_at = ?2
             WHERE id = ?1 AND state <> 'beendet'",
            params![id, now],
        )? > 0;
        if existing {
            append_files(&tx, id, files)?;
        }
        tx.commit()?;
        Ok(existing)
    }

    pub fn remove_draft_file(&mut self, id: &str, file_id: &str, now: i64) -> Result<bool> {
        let tx = self.connection.transaction()?;
        let gone = tx.execute(
            "DELETE FROM draft_files
             WHERE id = ?2 AND draft_id = ?1 AND content_id IS NULL",
            params![id, file_id],
        )? > 0;
        if gone {
            tx.execute(
                "UPDATE drafts SET revision = revision + 1, attempts = 0,
                        state = 'offen', changed_at = ?2
                 WHERE id = ?1",
                params![id, now],
            )?;
        }
        tx.commit()?;
        Ok(gone)
    }

    /// The attachments of a draft, without content.
    pub fn draft_files(&self, id: &str) -> Result<Vec<DraftFile>> {
        let mut query = self.connection().prepare(
            "SELECT id, filename, media_type, length(content)
             FROM draft_files WHERE draft_id = ?1 AND content_id IS NULL
             ORDER BY position",
        )?;
        Ok(query
            .query_map([id], |row| {
                Ok(DraftFile {
                    id: row.get(0)?,
                    filename: row.get(1)?,
                    media_type: row.get(2)?,
                    size: row.get::<_, i64>(3)?.max(0) as u64,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn draft_file_contents(&self, id: &str) -> Result<Vec<DraftFileContent>> {
        let mut query = self.connection().prepare(
            "SELECT filename, media_type, content
             FROM draft_files WHERE draft_id = ?1 AND content_id IS NULL
             ORDER BY position",
        )?;
        Ok(query
            .query_map([id], |row| {
                Ok(DraftFileContent {
                    filename: row.get(0)?,
                    media_type: row.get(1)?,
                    content: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The images in the text of a draft.
    pub fn draft_images(&self, id: &str) -> Result<Vec<DraftImage>> {
        let mut query = self.connection().prepare(
            "SELECT content_id, filename, media_type, content
             FROM draft_files WHERE draft_id = ?1 AND content_id IS NOT NULL
             ORDER BY position",
        )?;
        Ok(query
            .query_map([id], |row| {
                Ok(DraftImage {
                    content_id: row.get(0)?,
                    filename: row.get(1)?,
                    media_type: row.get(2)?,
                    content: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Stores images for the text. One that already exists under its
    /// Content-ID stays as it is. Does not change the draft: an image only
    /// counts once the document points at it, and that comes with the next
    /// save. `false` if the draft does not exist (any more).
    pub fn add_draft_images(&mut self, id: &str, images: &[DraftImage]) -> Result<bool> {
        let tx = self.connection.transaction()?;
        let existing: bool = tx
            .query_row(
                "SELECT count(*) FROM drafts WHERE id = ?1 AND state <> 'beendet'",
                [id],
                |row| row.get::<_, i64>(0),
            )
            .map(|count| count > 0)?;
        if existing {
            append_images(&tx, id, images)?;
        }
        tx.commit()?;
        Ok(existing)
    }

    /// Sent or discarded: the content goes, the row stays as a latch against
    /// late saves, and everything at the server has to go.
    pub fn finish_draft(&mut self, id: &str, now: i64) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute(
            "UPDATE drafts SET state = 'beendet', changed_at = ?2,
                    to_addresses = '', cc_addresses = '', bcc_addresses = '', subject = '', text = '',
                    submission_message_id = NULL, submitted_at = NULL
             WHERE id = ?1",
            params![id, now],
        )?;
        tx.execute("DELETE FROM draft_files WHERE draft_id = ?1", [id])?;
        tx.execute(
            "UPDATE draft_copies SET is_current = 0, attempts = 0 WHERE draft_id = ?1",
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Deleted from the list, with a way back ([`Self::bring_draft_back`]): as
    /// after [`Self::finish_draft`] it is in no list and its copies have to
    /// go, but the content stays until the next clean-up. `false`: there is no
    /// open draft with this id.
    pub fn set_draft_aside(&mut self, id: &str) -> Result<bool> {
        let tx = self.connection.transaction()?;
        let changed = tx.execute(
            "UPDATE drafts SET state = 'verschwunden' WHERE id = ?1 AND state = 'offen'",
            [id],
        )?;
        if changed > 0 {
            tx.execute(
                "UPDATE draft_copies SET is_current = 0, attempts = 0 WHERE draft_id = ?1",
                [id],
            )?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    /// Undoes [`Self::set_draft_aside`]. The server may already have deleted
    /// its copy, so it counts as one the server does not know. `false`: the
    /// content is gone.
    pub fn bring_draft_back(&self, id: &str) -> Result<bool> {
        Ok(self.connection().execute(
            "UPDATE drafts SET state = 'offen', revision = revision + 1, attempts = 0
             WHERE id = ?1 AND state = 'verschwunden'",
            [id],
        )? > 0)
    }

    /// Before submission: it goes out under this Message-Id. If it is still
    /// there after a crash, it is unknown whether the mail is out.
    /// `false` if there is no open draft with this id or an attempt is already
    /// pending; that one is resolved first.
    pub fn schedule_draft_submission(&self, id: &str, message_id: &str, at: i64) -> Result<bool> {
        Ok(self.connection().execute(
            "UPDATE drafts SET submission_message_id = ?2, submitted_at = ?3
             WHERE id = ?1 AND state <> 'beendet' AND submission_message_id IS NULL",
            params![id, message_id, at],
        )? > 0)
    }

    /// The attempt failed, or the person says: did not arrive.
    /// The draft is an ordinary one again.
    pub fn forget_draft_submission(&self, id: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE drafts SET submission_message_id = NULL, submitted_at = NULL WHERE id = ?1",
            [id],
        )?;
        Ok(())
    }

    /// Drafts of an account with a send attempt that is not finished:
    /// (id, attempt).
    pub fn drafts_in_submission(&self, account_id: &str) -> Result<Vec<(String, Submission)>> {
        let mut query = self.connection().prepare(
            "SELECT id, submission_message_id, submitted_at FROM drafts
             WHERE account_id = ?1 AND state <> 'beendet' AND submission_message_id IS NOT NULL
             ORDER BY submitted_at",
        )?;
        Ok(query
            .query_map([account_id], |row| {
                Ok((
                    row.get(0)?,
                    Submission {
                        message_id: row.get(1)?,
                        at: row.get(2)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Drafts whose latest revision the server does not know.
    pub fn drafts_to_upload(&self, account_id: &str) -> Result<Vec<String>> {
        let mut query = self.connection().prepare(
            "SELECT id FROM drafts
             WHERE account_id = ?1 AND state = 'offen' AND revision > uploaded_revision
               AND attempts < ?2
             ORDER BY changed_at",
        )?;
        Ok(query
            .query_map(params![account_id, MAX_ATTEMPTS], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Before uploading: from now on a message with this Message-Id could lie
    /// at the server. Also counts the attempt.
    pub fn schedule_draft_copy(
        &mut self,
        draft_id: &str,
        folder_id: &str,
        message_id: &str,
    ) -> Result<i64> {
        let tx = self.connection.transaction()?;
        tx.execute(
            "UPDATE drafts SET attempts = attempts + 1 WHERE id = ?1",
            [draft_id],
        )?;
        tx.execute(
            "INSERT INTO draft_copies (draft_id, folder_id, own_message_id)
             VALUES (?1, ?2, ?3)",
            params![draft_id, folder_id, message_id],
        )?;
        let copy_id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(copy_id)
    }

    /// The copy lies at the server and carries revision `revision`. All
    /// earlier ones are superseded by it. If the draft has been sent or
    /// discarded in the meantime, so is this one.
    pub fn draft_copy_stored(
        &mut self,
        copy_id: i64,
        revision: i64,
        remote_id: Option<&str>,
        uidvalidity: Option<u32>,
    ) -> Result<()> {
        let tx = self.connection.transaction()?;
        let draft: String = tx.query_row(
            "SELECT draft_id FROM draft_copies WHERE id = ?1",
            [copy_id],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE draft_copies SET is_current = 0, attempts = 0 WHERE draft_id = ?1",
            [&draft],
        )?;
        tx.execute(
            "UPDATE draft_copies SET remote_id = ?2, uidvalidity = ?3,
                    is_current = (SELECT state = 'offen' FROM drafts WHERE id = ?4)
             WHERE id = ?1",
            params![copy_id, remote_id, uidvalidity, draft],
        )?;
        tx.execute(
            "UPDATE drafts SET uploaded_revision = max(uploaded_revision, ?2), attempts = 0 WHERE id = ?1",
            params![draft, revision],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// A draft from the server's folder becomes an own draft. Its message
    /// there counts as the draft's current copy.
    #[allow(clippy::too_many_arguments)]
    pub fn adopt_draft(
        &mut self,
        header: &DraftHeader<'_>,
        fields: &DraftFields,
        in_reply_to: Option<&str>,
        chain_json: &str,
        files: &[(String, DraftFileContent)],
        images: &[DraftImage],
        folder_id: &str,
        remote_id: &str,
        changed_at: i64,
    ) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute(
            "INSERT INTO drafts
                (id, account_id, kind, in_reply_to, chain_json, to_addresses, cc_addresses, bcc_addresses,
                 subject, text, revision, uploaded_revision, changed_at, with_signature, html)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, 1, ?11, ?12, ?13)",
            params![
                header.id,
                header.account_id,
                header.kind,
                in_reply_to,
                chain_json,
                fields.to,
                fields.cc,
                fields.bcc,
                fields.subject,
                fields.text,
                changed_at,
                fields.with_signature,
                fields.html,
            ],
        )?;
        append_files(&tx, header.id, files)?;
        append_images(&tx, header.id, images)?;
        tx.execute(
            "INSERT INTO draft_copies
                (draft_id, folder_id, remote_id, uidvalidity, is_current, seen)
             VALUES (?1, ?2, ?3, (SELECT uidvalidity FROM folders WHERE id = ?2), 1, 1)",
            params![header.id, folder_id, remote_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The own draft whose current copy this message is.
    pub fn draft_for_copy(&self, folder_id: &str, remote_id: &str) -> Result<Option<String>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT e.id FROM draft_copies k JOIN drafts e ON e.id = k.draft_id
                 LEFT JOIN messages n ON n.folder_id = ?1 AND n.server_id = ?2
                 WHERE k.folder_id = ?1 AND k.is_current = 1 AND e.state = 'offen'
                   AND (k.remote_id = ?2 OR k.own_message_id = n.message_id)",
                params![folder_id, remote_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Drafts in the server's folder that have no own draft here yet: from
    /// other devices, from other programs.
    pub fn server_drafts(&self, folder_id: &str) -> Result<Vec<ServerDraft>> {
        let mut query = self.connection().prepare(
            "SELECT n.id, n.subject, n.sent_at, n.has_attachment
             FROM messages n
             WHERE n.folder_id = ?1
               AND ',' || n.flags || ',' NOT LIKE '%,geloescht,%'
               AND NOT EXISTS (
                    SELECT 1 FROM draft_copies k
                    WHERE k.folder_id = n.folder_id
                      AND (k.own_message_id = n.message_id
                           OR (k.remote_id = n.server_id
                               AND k.uidvalidity IS (SELECT o.uidvalidity FROM folders o
                                                     WHERE o.id = n.folder_id))))
               -- The copy is already deleted at the server, but a sync from
               -- before that entered it once more.
               AND NOT EXISTS (
                    SELECT 1 FROM drafts e
                    WHERE e.account_id = n.account_id
                      AND n.message_id LIKE 'entwurf.' || e.id || '.%')
             ORDER BY n.sent_at DESC",
        )?;
        Ok(query
            .query_map([folder_id], |row| {
                Ok(ServerDraft {
                    local_id: row.get(0)?,
                    subject: row.get(1)?,
                    sent_at: row.get(2)?,
                    has_attachment: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// What still has to be deleted at the server.
    pub fn outdated_draft_copies(&self, account_id: &str) -> Result<Vec<DraftCopy>> {
        let mut query = self.connection().prepare(
            "SELECT k.id, k.folder_id, k.own_message_id, k.remote_id, k.uidvalidity
             FROM draft_copies k JOIN drafts e ON e.id = k.draft_id
             WHERE e.account_id = ?1 AND k.is_current = 0 AND k.attempts < ?2
             ORDER BY k.id",
        )?;
        Ok(query
            .query_map(params![account_id, MAX_ATTEMPTS], |row| {
                Ok(DraftCopy {
                    id: row.get(0)?,
                    folder_id: row.get(1)?,
                    own_message_id: row.get(2)?,
                    remote_id: row.get(3)?,
                    uidvalidity: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The copy is gone at the server, so here too, along with its message.
    pub fn draft_copy_gone(&mut self, copy_id: i64) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute(
            "DELETE FROM messages WHERE id IN (
                SELECT n.id FROM messages n JOIN draft_copies k ON k.folder_id = n.folder_id
                WHERE k.id = ?1
                  AND (k.own_message_id = n.message_id
                       OR (k.remote_id = n.server_id
                           AND k.uidvalidity IS (SELECT o.uidvalidity FROM folders o
                                                 WHERE o.id = n.folder_id))))",
            [copy_id],
        )?;
        tx.execute("DELETE FROM draft_copies WHERE id = ?1", [copy_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn draft_copy_failed(&self, copy_id: i64) -> Result<()> {
        self.connection().execute(
            "UPDATE draft_copies SET attempts = attempts + 1 WHERE id = ?1",
            [copy_id],
        )?;
        Ok(())
    }

    /// After a sync of the folder: what became of the copies?
    ///
    /// If one that was there before is missing, someone else deleted it, sent
    /// it or replaced it with a new revision. The draft here then vanishes from
    /// the list, unless it carries changes the server does not know yet: those
    /// take precedence and are stored anew.
    /// Returns how many drafts vanished.
    pub fn catch_up_drafts(&mut self, folder_id: &str) -> Result<usize> {
        let tx = self.connection.transaction()?;
        tx.execute(
            "UPDATE draft_copies AS k SET seen = 1,
                    remote_id = n.server_id,
                    uidvalidity = (SELECT uidvalidity FROM folders WHERE id = ?1)
             FROM messages n
             WHERE k.folder_id = ?1 AND n.folder_id = ?1
               AND k.own_message_id = n.message_id",
            [folder_id],
        )?;
        tx.execute(
            "CREATE TEMP TABLE IF NOT EXISTS missing_copies (copy_id INTEGER, draft_id TEXT)",
            [],
        )?;
        tx.execute("DELETE FROM missing_copies", [])?;
        tx.execute(
            "INSERT INTO missing_copies
             SELECT k.id, k.draft_id FROM draft_copies k
             WHERE k.folder_id = ?1 AND k.is_current = 1 AND k.seen = 1
               AND NOT EXISTS (
                    SELECT 1 FROM messages n
                    WHERE n.folder_id = ?1 AND n.server_id = k.remote_id
                      AND k.uidvalidity IS (SELECT uidvalidity FROM folders WHERE id = ?1))",
            [folder_id],
        )?;
        let vanished = tx.execute(
            "UPDATE drafts SET state = 'verschwunden'
             WHERE state = 'offen' AND revision <= uploaded_revision
               AND id IN (SELECT draft_id FROM missing_copies)",
            [],
        )?;
        tx.execute(
            "DELETE FROM draft_copies WHERE id IN (SELECT copy_id FROM missing_copies)",
            [],
        )?;
        tx.commit()?;
        Ok(vanished)
    }

    /// At start: removes what has been finished or vanished since `before`
    /// and has nothing left at the server. What failed too often lately gets
    /// new attempts.
    pub fn clean_up_drafts(&self, before: i64) -> Result<usize> {
        self.connection()
            .execute("UPDATE drafts SET attempts = 0 WHERE attempts > 0", [])?;
        self.connection().execute(
            "UPDATE draft_copies SET attempts = 0 WHERE attempts > 0",
            [],
        )?;
        Ok(self.connection().execute(
            "DELETE FROM drafts
             WHERE state <> 'offen' AND changed_at < ?1
               AND NOT EXISTS (SELECT 1 FROM draft_copies k WHERE k.draft_id = drafts.id)",
            [before],
        )?)
    }

    /// The account points at another server: the copies do not exist there,
    /// their UIDs would hit someone else's mail. The drafts themselves stay and
    /// are stored anew.
    pub(crate) fn forget_draft_copies(&self, account_id: &str) -> Result<()> {
        self.connection().execute(
            "DELETE FROM draft_copies
             WHERE draft_id IN (SELECT id FROM drafts WHERE account_id = ?1)",
            [account_id],
        )?;
        self.connection().execute(
            "UPDATE drafts SET uploaded_revision = 0, attempts = 0 WHERE account_id = ?1",
            [account_id],
        )?;
        Ok(())
    }
}

fn append_files(
    tx: &rusqlite::Transaction<'_>,
    draft_id: &str,
    files: &[(String, DraftFileContent)],
) -> Result<()> {
    let mut statement = tx.prepare(
        "INSERT INTO draft_files (id, draft_id, position, filename, media_type, content)
         VALUES (?1, ?2,
                 (SELECT coalesce(max(position), 0) + 1 FROM draft_files WHERE draft_id = ?2),
                 ?3, ?4, ?5)",
    )?;
    for (id, file) in files {
        statement.execute(params![
            id,
            draft_id,
            file.filename,
            file.media_type,
            file.content
        ])?;
    }
    Ok(())
}

fn append_images(
    tx: &rusqlite::Transaction<'_>,
    draft_id: &str,
    images: &[DraftImage],
) -> Result<()> {
    let mut statement = tx.prepare(
        "INSERT INTO draft_files
            (id, draft_id, position, filename, media_type, content, content_id)
         SELECT ?1, ?2,
                (SELECT coalesce(max(position), 0) + 1 FROM draft_files WHERE draft_id = ?2),
                ?3, ?4, ?5, ?6
         WHERE NOT EXISTS (
             SELECT 1 FROM draft_files WHERE draft_id = ?2 AND content_id = ?6)",
    )?;
    for image in images {
        statement.execute(params![
            format!("{draft_id}.{}", image.content_id),
            draft_id,
            image.filename,
            image.media_type,
            image.content,
            image.content_id,
        ])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AccountRow, MessageRow};

    const FOLDER: &str = "k1/Drafts";

    fn store() -> Store {
        let store = Store::in_memory().expect("database");
        store
            .write_account(&AccountRow {
                id: "k1".into(),
                label: "Test".into(),
                address: "test@beispiel.example".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("account");
        store
            .save_folder(FOLDER, "k1", "Drafts", '/')
            .expect("folder");
        store.save_uidvalidity(FOLDER, 7).expect("UIDVALIDITY");
        store
    }

    fn header(id: &str) -> DraftHeader<'_> {
        DraftHeader {
            id,
            account_id: "k1",
            kind: "neu",
            reference_id: None,
        }
    }

    fn fields(text: &str) -> DraftFields {
        DraftFields {
            to: "Max".into(),
            subject: "Angebot".into(),
            text: text.into(),
            ..DraftFields::default()
        }
    }

    fn message(store: &mut Store, uid: &str, message_id: &str) {
        store
            .write_messages(&[MessageRow {
                id: format!("{FOLDER}/{uid}"),
                account_id: "k1".into(),
                folder_id: FOLDER.into(),
                server_id: uid.into(),
                message_id: Some(message_id.into()),
                thread_key: uid.into(),
                subject: "Angebot".into(),
                subject_normalized: "angebot".into(),
                from_name: None,
                from_address: "test@beispiel.example".into(),
                sent_at: 5,
                received_at: None,
                auto_submitted: None,
                size: 1,
                flags: "entwurf,gelesen".into(),
                seen: true,
                flagged: false,
                has_attachment: false,
                recipients: None,
            }])
            .expect("message");
    }

    /// Upload the way the core does it: schedule, then confirm.
    fn upload(store: &mut Store, id: &str, uid: &str) {
        let revision = store.draft(id).expect("read").expect("present").revision;
        let cc = store
            .schedule_draft_copy(id, FOLDER, &format!("entwurf.{id}.{uid}@rustymail"))
            .expect("schedule");
        store
            .draft_copy_stored(cc, revision, Some(uid), Some(7))
            .expect("stored");
    }

    #[test]
    fn a_stale_save_does_not_overwrite_the_newer_one() {
        let mut s = store();
        assert_eq!(
            s.write_draft(&header("e"), &fields("eins"), 1, 10)
                .expect("1"),
            Saved::New
        );
        assert_eq!(
            s.write_draft(&header("e"), &fields("drei"), 3, 30)
                .expect("3"),
            Saved::Changed
        );
        assert_eq!(
            s.write_draft(&header("e"), &fields("zwei"), 2, 20)
                .expect("2"),
            Saved::Skipped
        );
        assert_eq!(
            s.draft("e").expect("read").expect("present").fields.text,
            "drei"
        );
    }

    #[test]
    fn same_content_does_not_go_to_the_server_again() {
        let mut s = store();
        s.write_draft(&header("e"), &fields("eins"), 1, 10)
            .expect("new");
        assert_eq!(s.drafts_to_upload("k1").expect("pending"), ["e"]);
        upload(&mut s, "e", "11");
        assert!(s.drafts_to_upload("k1").expect("pending").is_empty());
        assert_eq!(
            s.write_draft(&header("e"), &fields("eins"), 2, 20)
                .expect("same"),
            Saved::Unchanged
        );
        assert!(s.drafts_to_upload("k1").expect("pending").is_empty());
    }

    #[test]
    fn a_new_revision_supersedes_the_old_copy() {
        let mut s = store();
        s.write_draft(&header("e"), &fields("eins"), 1, 10)
            .expect("new");
        upload(&mut s, "e", "11");
        assert!(s.outdated_draft_copies("k1").expect("none").is_empty());
        s.write_draft(&header("e"), &fields("zwei"), 2, 20)
            .expect("new");
        upload(&mut s, "e", "12");
        let gone = s.outdated_draft_copies("k1").expect("one");
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].remote_id.as_deref(), Some("11"));
        s.draft_copy_gone(gone[0].id).expect("gone");
        assert!(s.outdated_draft_copies("k1").expect("none").is_empty());
    }

    #[test]
    fn after_finishing_no_late_save_revives_it() {
        let mut s = store();
        s.write_draft(&header("e"), &fields("eins"), 1, 10)
            .expect("new");
        // The upload is still running while sending.
        let cc = s
            .schedule_draft_copy("e", FOLDER, "entwurf.e.1@rustymail")
            .expect("schedule");
        s.finish_draft("e", 20).expect("finish");
        s.draft_copy_stored(cc, 1, Some("11"), Some(7))
            .expect("stored");

        assert_eq!(
            s.write_draft(&header("e"), &fields("spät"), 9, 30)
                .expect("late"),
            Saved::Skipped
        );
        assert!(s.pending_drafts("k1").expect("pending").is_empty());
        // The copy that still arrived afterwards has to go.
        assert_eq!(s.outdated_draft_copies("k1").expect("one").len(), 1);
        // And as long as it lies there, the latch stays.
        assert_eq!(s.clean_up_drafts(1_000).expect("clean up"), 0);
        s.draft_copy_gone(cc).expect("gone");
        assert_eq!(s.clean_up_drafts(1_000).expect("clean up"), 1);
    }

    /// Set aside it is in no list and its copy has to go; brought back it has
    /// its whole content again and goes to the server once more.
    #[test]
    fn set_aside_and_brought_back_with_its_content() {
        let mut s = store();
        s.write_draft(&header("e"), &fields("eins"), 1, 10)
            .expect("new");
        s.add_draft_files(
            "e",
            &[(
                "f".into(),
                DraftFileContent {
                    filename: "plan.txt".into(),
                    media_type: "text/plain".into(),
                    content: b"Der Plan".to_vec(),
                },
            )],
            11,
        )
        .expect("attach");
        upload(&mut s, "e", "11");
        assert!(s.drafts_to_upload("k1").expect("uploaded").is_empty());

        assert!(s.set_draft_aside("e").expect("aside"));
        assert!(!s.set_draft_aside("e").expect("only once"));
        assert!(s.pending_drafts("k1").expect("list").is_empty());
        assert_eq!(s.outdated_draft_copies("k1").expect("copy").len(), 1);
        assert!(s.drafts_to_upload("k1").expect("none").is_empty());

        assert!(s.bring_draft_back("e").expect("back"));
        let back = s.pending_drafts("k1").expect("list");
        assert_eq!(back[0].fields, fields("eins"));
        assert_eq!(back[0].changed_at, 11);
        assert_eq!(s.draft_file_contents("e").expect("files").len(), 1);
        assert_eq!(s.drafts_to_upload("k1").expect("again"), ["e"]);
        // The old copy goes all the same, otherwise there would be two.
        assert_eq!(s.outdated_draft_copies("k1").expect("copy").len(), 1);

        // Finished means finished: no way back.
        s.finish_draft("e", 20).expect("finish");
        assert!(!s.bring_draft_back("e").expect("gone"));
    }

    #[test]
    fn own_copies_are_not_listed_twice() {
        let mut s = store();
        s.write_draft(&header("e"), &fields("eins"), 1, 10)
            .expect("new");
        upload(&mut s, "e", "11");
        message(&mut s, "11", "entwurf.e.11@rustymail");
        message(&mut s, "20", "fremd@woanders");
        let foreign = s.server_drafts(FOLDER).expect("list");
        assert_eq!(foreign.len(), 1);
        assert_eq!(foreign[0].local_id, format!("{FOLDER}/20"));
        assert_eq!(
            s.draft_for_copy(FOLDER, "11").expect("draft for copy"),
            Some("e".into())
        );
    }

    #[test]
    fn deleted_elsewhere_it_vanishes_deleted_elsewhere_and_changed_here_it_stays() {
        let mut s = store();
        for id in ["sauber", "geaendert"] {
            s.write_draft(&header(id), &fields("eins"), 1, 10)
                .expect("new");
        }
        upload(&mut s, "sauber", "11");
        upload(&mut s, "geaendert", "12");
        // Not synced yet: that they are missing means nothing.
        assert_eq!(s.catch_up_drafts(FOLDER).expect("catch up"), 0);
        message(&mut s, "11", "entwurf.sauber.11@rustymail");
        message(&mut s, "12", "entwurf.geaendert.12@rustymail");
        assert_eq!(s.catch_up_drafts(FOLDER).expect("catch up"), 0);

        s.write_draft(&header("geaendert"), &fields("zwei"), 2, 20)
            .expect("new");
        s.remove_messages(FOLDER, &["11".into(), "12".into()])
            .expect("gone");
        assert_eq!(s.catch_up_drafts(FOLDER).expect("catch up"), 1);

        let pending: Vec<String> = s
            .pending_drafts("k1")
            .expect("pending")
            .into_iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(pending, ["geaendert"]);
        assert_eq!(s.drafts_to_upload("k1").expect("pending"), ["geaendert"]);
        // Whoever keeps writing in the open editor brings it back.
        s.write_draft(&header("sauber"), &fields("weiter"), 2, 30)
            .expect("continue");
        assert_eq!(s.pending_drafts("k1").expect("pending").len(), 2);
    }

    #[test]
    fn a_server_change_forgets_the_copies_not_the_drafts() {
        let mut s = store();
        s.write_draft(&header("e"), &fields("eins"), 1, 10)
            .expect("new");
        upload(&mut s, "e", "11");
        s.clear_account_contents("k1").expect("clear");
        assert_eq!(s.pending_drafts("k1").expect("pending").len(), 1);
        assert!(s.outdated_draft_copies("k1").expect("none").is_empty());
        assert_eq!(s.drafts_to_upload("k1").expect("pending"), ["e"]);
    }

    #[test]
    fn a_send_attempt_stays_until_it_is_resolved() {
        let mut s = store();
        s.write_draft(&header("e"), &fields("eins"), 1, 10)
            .expect("new");
        assert!(
            s.schedule_draft_submission("e", "v.e.1@rustymail", 50)
                .expect("schedule")
        );
        // A second attempt while the first is open: no.
        assert!(
            !s.schedule_draft_submission("e", "v.e.2@rustymail", 60)
                .expect("second")
        );
        let submission = Submission {
            message_id: "v.e.1@rustymail".into(),
            at: 50,
        };
        assert_eq!(
            s.draft("e").expect("read").expect("present").submission,
            Some(submission.clone())
        );
        assert_eq!(
            s.drafts_in_submission("k1").expect("list"),
            [("e".to_owned(), submission)]
        );
        // Writing on does not delete it: it is resolved explicitly.
        s.write_draft(&header("e"), &fields("zwei"), 2, 20)
            .expect("continue");
        assert!(
            s.draft("e")
                .expect("read")
                .expect("present")
                .submission
                .is_some()
        );

        s.forget_draft_submission("e").expect("forget");
        assert!(s.drafts_in_submission("k1").expect("list").is_empty());
        assert!(
            s.schedule_draft_submission("e", "v.e.3@rustymail", 70)
                .expect("new")
        );
        s.finish_draft("e", 80).expect("finish");
        assert!(s.drafts_in_submission("k1").expect("list").is_empty());
        assert!(
            !s.schedule_draft_submission("e", "v.e.4@rustymail", 90)
                .expect("finished")
        );
    }

    #[test]
    fn the_signature_survives_an_account_change() {
        let s = store();
        assert!(s.write_signature("k1", Some("Viele Grüße")).expect("set"));
        assert!(!s.write_signature("gibtesnicht", Some("x")).expect("set"));
        let mut account = s.account("k1").expect("read").expect("present");
        account.label = "Umbenannt".into();
        s.write_account(&account).expect("write");
        assert_eq!(
            s.signature("k1").expect("read").as_deref(),
            Some("Viele Grüße")
        );
    }
}
