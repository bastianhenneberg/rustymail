//! JMAP (RFC 8620/8621) — the second implementation of the same contract.
//!
//! Spoken by hand instead of via `jmap-client`: its defaults pull in
//! `aws-lc-rs` as crypto provider, and rustls would then have two to choose from.
//! Besides, a mail client needs only four method calls —
//! `Mailbox/get`, `Email/query`, `Email/get`, `Email/set` — and in JSON
//! those are easier to follow than a foreign API.
//!
//! **The three places where JMAP is not "IMAP with JSON":**
//!
//! 1. **No UIDs.** `Email/id` is a string and is valid across folders.
//!    That is why the id in the contract is `id: String` and not
//!    `uid: u32` — a number invented for JMAP would be a lie that is
//!    exposed on the second sync.
//! 2. **Folders are memberships.** A message can sit in several
//!    `mailboxIds`. "Moving" here means: replacing the set.
//! 3. **The server knows threads itself** (`threadId`). Our own threading
//!    via References stays anyway — for IMAP, and so that both sides
//!    arrive at the same result.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::attachment;
use crate::auto_submitted;
use crate::connecting::{CONNECT_TIMEOUT, Restart};
use crate::silence::{SILENCE, transfer_time};
use crate::timestamp;
use crate::{
    AccountBackend, Address, Backfill, Changes, Flag, Folder, Headers, IdList, Location, Lookup,
    Notice, Notifier, Page, ProtocolError, PushSubscriptions, PushTarget, RawLookup, Result,
    ServerHit, ServerSearch, SyncState, TrashDeletion, missing_ids,
};

/// What is needed from the session document.
#[derive(Debug, Clone)]
struct ServerSession {
    api_url: String,
    download_template: String,
    upload_template: String,
    account_id: String,
    /// Whether the server offers sending via JMAP. Not every one does —
    /// some only read and expect SMTP for sending.
    can_send: bool,
    /// `eventSourceUrl` (RFC 8620 §7.3): the template for the push stream.
    /// Without it only polling remains.
    event_source_template: Option<String>,
    /// `applicationServerKey` (RFC 9749): the key the server signs its
    /// pushes with.
    vapid_key: Option<String>,
    /// `maxObjectsInSet` (RFC 8620 §2): so many changes per `/set` call.
    max_objects_in_set: usize,
}

/// The value of the header field (RFC 8621 §4.1.3), `null` without one. The
/// server answers under exactly this name.
const AUTO_SUBMITTED: &str = "header:Auto-Submitted:asText";

/// What a row of the thread list needs from an Email.
const HEADER_PROPERTIES: &[&str] = &[
    "id",
    "blobId",
    "subject",
    "from",
    "to",
    "cc",
    "receivedAt",
    "sentAt",
    "size",
    "keywords",
    "messageId",
    "inReplyTo",
    "references",
    AUTO_SUBMITTED,
];

/// At most this many rounds of `Email/changes` (up to 500 changes each) per
/// question.
const MAX_CHANGES_ROUNDS: usize = 4;

/// The changes path reports at most this many changed Emails at once; the
/// rest comes with the next batch (`Changes::more`).
const MAX_CHANGES: usize = 500;

/// This many Emails per `Email/get`: every server must manage that (RFC 8620,
/// section 2, recommends at least 500 for `maxObjectsInGet`).
const PER_REQUEST: usize = 500;

/// The creation id of the one object a `/set` or `/import` call creates: a
/// name in the protocol, the server echoes it back under `created`.
const NEW: &str = "neu"; // i18n: keep — JMAP creation id, sent to the server

/// This often `ids` starts over when the mail it pages on from is just
/// disappearing.
const IDS_ATTEMPTS: usize = 5;

/// This often `delete_from_trash` asks again when the mailbox is changing at
/// the same moment.
const TRASH_ATTEMPTS: usize = 5;

const READ_CAPABILITIES: &[&str] = &["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"];
const SEND_CAPABILITIES: &[&str] = &[
    "urn:ietf:params:jmap:core",
    "urn:ietf:params:jmap:mail",
    "urn:ietf:params:jmap:submission",
];

/// This many of the newest messages are scanned by `find_by_message_id`.
const MAX_MESSAGE_ID_SCAN: usize = 200;

pub struct JmapBackend {
    /// Base address of the server, e.g. `https://mail.beispiel.example`.
    base_url: String,
    username: String,
    secret: String,
    /// If building fails (TLS cannot be set up), the first call reports
    /// it — `new` stays infallible, as with IMAP.
    client: std::result::Result<reqwest::Client, String>,
    session: tokio::sync::OnceCell<ServerSession>,
    restart: Restart,
    /// After this long without a byte an answer counts as lost.
    silence: std::time::Duration,
}

/// Why a request came back without an answer.
enum NoAnswer {
    /// The connection stands, and nothing came.
    Silent,
    Broken(reqwest::Error),
}

impl NoAnswer {
    fn is_connect(&self) -> bool {
        matches!(self, Self::Broken(error) if error.is_connect())
    }
}

impl std::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Silent => f.write_str(mail_texts::proto_no_response()),
            Self::Broken(error) => f.write_str(&crate::tls::with_causes(error)),
        }
    }
}

impl From<NoAnswer> for ProtocolError {
    fn from(reason: NoAnswer) -> Self {
        Self::Unreachable(reason.to_string())
    }
}

/// Whether a request may be sent again when its answer is lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repeat {
    /// It only reads.
    Allowed,
    /// The server may have carried it out.
    Never,
}

/// The status and the whole body.
type Answer = (reqwest::StatusCode, Vec<u8>);

/// HTTP/2 puts all requests on one connection, and one that is dead stays in
/// the pool: giving up a request does not close it. So hyper checks it with
/// PING while an answer is outstanding, and a new one is open before
/// [`SILENCE`] is over.
fn http_settings() -> reqwest::ClientBuilder {
    const CHECK: std::time::Duration = std::time::Duration::from_secs(20);
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .http2_keep_alive_interval(CHECK)
        .http2_keep_alive_timeout(CHECK)
}

/// Methods that change nothing at the server and may be sent twice.
fn only_reads(method: &str) -> bool {
    ["/get", "/changes", "/query"]
        .iter()
        .any(|suffix| method.ends_with(suffix))
}

impl JmapBackend {
    pub fn new(base_url: String, username: String, secret: String) -> Self {
        // Must happen BEFORE building the HTTP client: reqwest reaches for
        // the process-wide provider on its first call.
        crate::tls::ensure_crypto_provider();
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            username,
            secret,
            client: crate::tls::http_client(crate::tls::Trust::Platform, http_settings()),
            session: tokio::sync::OnceCell::new(),
            restart: Restart::default(),
            silence: SILENCE,
        }
    }

    /// Tests only, against a local test server with a self-signed
    /// certificate.
    #[cfg(feature = "test-support")]
    pub fn trusting_any_certificate(mut self) -> Self {
        self.client = crate::tls::http_client(crate::tls::Trust::Unverified, http_settings());
        self
    }

    #[cfg(feature = "test-support")]
    pub fn with_silence(mut self, silence: std::time::Duration) -> Self {
        self.silence = silence;
        self
    }

    /// Waits for the headers of an answer, but not without end.
    async fn headers_within(
        limit: std::time::Duration,
        request: reqwest::RequestBuilder,
    ) -> std::result::Result<reqwest::Response, NoAnswer> {
        match tokio::time::timeout(limit, request.send()).await {
            Ok(response) => response.map_err(NoAnswer::Broken),
            Err(_) => Err(NoAnswer::Silent),
        }
    }

    /// Sends a request and reads the answer to its end. It may take as long
    /// as it likes, as long as bytes keep coming.
    ///
    /// `size` is what goes up: the headers of the answer only come after it,
    /// and reqwest does not tell how far it is.
    async fn exchange(
        &self,
        repeat: Repeat,
        size: usize,
        request: impl Fn() -> reqwest::RequestBuilder,
    ) -> std::result::Result<Answer, NoAnswer> {
        let limit = self.silence + transfer_time(size as u64);
        let attempt = async || {
            let send = || Self::headers_within(limit, request());
            let mut response = match repeat {
                Repeat::Allowed => self.restart.run(send).await?,
                Repeat::Never => send().await?,
            };
            let mut body = Vec::new();
            loop {
                match tokio::time::timeout(self.silence, response.chunk()).await {
                    Ok(Ok(Some(chunk))) => body.extend_from_slice(&chunk),
                    Ok(Ok(None)) => return Ok((response.status(), body)),
                    Ok(Err(error)) => return Err(NoAnswer::Broken(error)),
                    Err(_) => return Err(NoAnswer::Silent),
                }
            }
        };
        match attempt().await {
            // The kept connection was dead: once more over a new one, as with
            // IMAP. Whoever cannot be reached at all is not asked twice.
            Err(reason) if repeat == Repeat::Allowed && !reason.is_connect() => {
                tracing::debug!(base_url = %self.base_url, %reason, "JMAP: asking again");
                attempt().await
            }
            answer => answer,
        }
    }

    fn client(&self) -> Result<&reqwest::Client> {
        self.client
            .as_ref()
            .map_err(|reason| ProtocolError::Unreachable(reason.clone()))
    }

    async fn session(&self) -> Result<&ServerSession> {
        self.session
            .get_or_try_init(|| async {
                let address = format!("{}/.well-known/jmap", self.base_url);
                let client = self.client()?;
                let (status, body) = self
                    .exchange(Repeat::Allowed, 0, || {
                        client
                            .get(&address)
                            .basic_auth(&self.username, Some(&self.secret))
                    })
                    .await
                    .map_err(|reason| ProtocolError::Unreachable(format!("{address}: {reason}")))?;

                if status == reqwest::StatusCode::UNAUTHORIZED {
                    return Err(ProtocolError::LoginRejected(
                        mail_texts::proto_credentials_refused().to_owned(),
                    ));
                }

                let document: Value = serde_json::from_slice(&body).map_err(|error| {
                    ProtocolError::Unexpected(mail_texts::proto_session_document(error))
                })?;

                // The mail account is in `primaryAccounts` — NOT simply
                // the first one from `accounts`: that also lists shared
                // mailboxes and calendar accounts.
                let account_id = document
                    .pointer("/primaryAccounts/urn:ietf:params:jmap:mail")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        ProtocolError::Unexpected(mail_texts::proto_no_mail_account().to_owned())
                    })?
                    .to_owned();

                let api_url = self.complete_url(
                    document
                        .get("apiUrl")
                        .and_then(Value::as_str)
                        .unwrap_or("/jmap/"),
                );
                let download_template = self.complete_url(
                    document
                        .get("downloadUrl")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                );

                let upload_template = self.complete_url(
                    document
                        .get("uploadUrl")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                );
                let can_send = document
                    .pointer("/capabilities/urn:ietf:params:jmap:submission")
                    .is_some();
                let event_source_template = document
                    .get("eventSourceUrl")
                    .and_then(Value::as_str)
                    .filter(|template| !template.is_empty())
                    .map(|template| self.complete_url(template));
                let vapid_key = document
                    .pointer(
                        "/capabilities/urn:ietf:params:jmap:webpush-vapid/applicationServerKey",
                    )
                    .and_then(Value::as_str)
                    .map(str::to_owned);

                let max_objects_in_set = document
                    .pointer("/capabilities/urn:ietf:params:jmap:core/maxObjectsInSet")
                    .and_then(Value::as_u64)
                    .map_or(PER_REQUEST, |most| {
                        most.clamp(1, PER_REQUEST as u64) as usize
                    });

                Ok(ServerSession {
                    api_url,
                    download_template,
                    upload_template,
                    account_id,
                    can_send,
                    event_source_template,
                    vapid_key,
                    max_objects_in_set,
                })
            })
            .await
    }

    /// The addresses in the session document may be relative.
    fn complete_url(&self, address: &str) -> String {
        if address.starts_with("http://") || address.starts_with("https://") {
            address.to_owned()
        } else {
            format!("{}{}", self.base_url, address)
        }
    }

    /// One method call, one response.
    async fn call(&self, method: &str, arguments: Value) -> Result<Value> {
        self.call_with(READ_CAPABILITIES, method, arguments).await
    }

    /// Like `call`, with its own list of capabilities used. The submission
    /// capability is not in every call: a server that does not know it
    /// would otherwise refuse reading as well.
    async fn call_with(&self, using: &[&str], method: &str, arguments: Value) -> Result<Value> {
        let session = self.session().await?;

        let body = json!({
            "using": using,
            "methodCalls": [[method, arguments, "0"]]
        });

        let client = self.client()?;
        let repeat = if only_reads(method) {
            Repeat::Allowed
        } else {
            Repeat::Never
        };
        let (status, answer) = self
            .exchange(repeat, 0, || {
                client
                    .post(&session.api_url)
                    .basic_auth(&self.username, Some(&self.secret))
                    .json(&body)
            })
            .await?;

        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ProtocolError::LoginRejected(
                mail_texts::proto_credentials_refused().to_owned(),
            ));
        }
        // Later, not never.
        if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(ProtocolError::Unreachable(format!("{method}: {status}")));
        }

        let document: Value = serde_json::from_slice(&answer)
            .map_err(|error| ProtocolError::Unexpected(error.to_string()))?;

        let first = document
            .pointer("/methodResponses/0")
            .ok_or_else(|| ProtocolError::Unexpected(mail_texts::proto_no_answer_to(method)))?;

        // An error comes back as a "method" of its own, not as an HTTP
        // status. Whoever checks only the status takes an error message for
        // a result and carries on with an empty list.
        let name = first.get(0).and_then(Value::as_str).unwrap_or_default();
        if name == "error" {
            let kind = first
                .pointer("/1/type")
                .and_then(Value::as_str)
                .unwrap_or(mail_texts::proto_unknown());
            return Err(ProtocolError::Unexpected(format!("{method}: {kind}")));
        }

        first
            .get(1)
            .cloned()
            .ok_or_else(|| ProtocolError::Unexpected(mail_texts::proto_empty_answer_to(method)))
    }

    async fn account_id(&self) -> Result<String> {
        Ok(self.session().await?.account_id.clone())
    }

    /// Uploads a raw message and returns the blob id.
    async fn upload(&self, raw: &[u8]) -> Result<String> {
        let session = self.session().await?;
        if session.upload_template.is_empty() {
            return Err(ProtocolError::Unexpected(
                mail_texts::proto_no_upload_address().to_owned(),
            ));
        }
        let address = session
            .upload_template
            .replace("{accountId}", &session.account_id);
        let client = self.client()?;
        let (status, answer) = self
            .exchange(Repeat::Never, raw.len(), || {
                client
                    .post(&address)
                    .basic_auth(&self.username, Some(&self.secret))
                    .header(reqwest::header::CONTENT_TYPE, "message/rfc822")
                    .body(raw.to_vec())
            })
            .await?;
        if !status.is_success() {
            return Err(ProtocolError::Unexpected(
                mail_texts::proto_upload_rejected(status),
            ));
        }
        let document: Value = serde_json::from_slice(&answer)
            .map_err(|error| ProtocolError::Unexpected(error.to_string()))?;
        document
            .get("blobId")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                ProtocolError::Unexpected(mail_texts::proto_upload_without_blob().to_owned())
            })
    }

    /// Puts an uploaded message into a folder and returns its
    /// id.
    async fn import_message(
        &self,
        folders: &str,
        raw: &[u8],
        received_at: i64,
        keywords: &[String],
    ) -> Result<String> {
        let account = self.account_id().await?;
        let blob = self.upload(raw).await?;
        let words: serde_json::Map<String, Value> = keywords
            .iter()
            .map(|word| (word.clone(), json!(true)))
            .collect();
        let response = self
            .call(
                "Email/import",
                json!({
                    "accountId": account,
                    "emails": { NEW: {
                        "blobId": blob,
                        "mailboxIds": { folders: true },
                        "keywords": words,
                        // The date MUST go along, for the same reason as with
                        // IMAP APPEND: otherwise the copy carries the time of
                        // the append.
                        "receivedAt": timestamp::to_rfc3339(received_at),
                    }}
                }),
            )
            .await?;
        if let Some(error) = response.pointer(&format!("/notCreated/{NEW}")) {
            return Err(ProtocolError::Unexpected(
                mail_texts::proto_import_rejected(
                    error
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or(mail_texts::proto_unknown()),
                ),
            ));
        }
        response
            .pointer(&format!("/created/{NEW}/id"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                ProtocolError::Unexpected(mail_texts::proto_import_without_id().to_owned())
            })
    }

    /// The `state` of the Email objects, without fetching a single one.
    async fn email_state(&self, account: &str) -> Result<Option<String>> {
        let empty = self
            .call("Email/get", json!({ "accountId": account, "ids": [] }))
            .await?;
        Ok(empty
            .get("state")
            .and_then(Value::as_str)
            .map(str::to_owned))
    }

    /// All Emails of the account created or changed since `state`.
    /// `None`: the server does not reach back that far, or there is so much
    /// that paging through everything is cheaper.
    async fn changed_since(&self, account: &str, state: &str) -> Result<Option<Changed>> {
        let mut since = state.to_owned();
        let mut ids: Vec<String> = Vec::new();
        for _ in 0..MAX_CHANGES_ROUNDS {
            let response = match self
                .call(
                    "Email/changes",
                    json!({ "accountId": account, "sinceState": since, "maxChanges": 500 }),
                )
                .await
            {
                Err(ProtocolError::Unexpected(text))
                    if text.ends_with("cannotCalculateChanges") =>
                {
                    return Ok(None);
                }
                response => response?,
            };
            for field in ["created", "updated"] {
                ids.extend(
                    list(&response, field)?
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned),
                );
            }
            since = response
                .get("newState")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    ProtocolError::Unexpected(mail_texts::proto_changes_without_state().into())
                })?
                .to_owned();
            if response.get("hasMoreChanges").and_then(Value::as_bool) != Some(true) {
                ids.sort();
                ids.dedup();
                return Ok(Some(Changed { ids, state: since }));
            }
        }
        Ok(None)
    }

    /// Downloads a raw message.
    async fn download_blob(&self, account: &str, blob_id: &str) -> Result<Vec<u8>> {
        let address = self
            .session()
            .await?
            .download_template
            .replace("{accountId}", account)
            .replace("{blobId}", blob_id)
            .replace("{name}", "nachricht.eml")
            .replace("{type}", "message/rfc822");
        let client = self.client()?;
        let (status, raw) = self
            .exchange(Repeat::Allowed, 0, || {
                client
                    .get(&address)
                    .basic_auth(&self.username, Some(&self.secret))
            })
            .await?;
        // Without this check the server's error page counts as a mail.
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ProtocolError::LoginRejected(
                mail_texts::proto_credentials_refused().to_owned(),
            ));
        }
        if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(ProtocolError::Unreachable(
                mail_texts::proto_download_status(status),
            ));
        }
        if !status.is_success() {
            return Err(ProtocolError::Unexpected(
                mail_texts::proto_download_status(status),
            ));
        }
        Ok(raw)
    }

    /// One `Email/set` for `AccountBackend::delete_from_trash`.
    ///
    /// `destroy` removes an Email from ALL its mailboxes. So it is asked first
    /// where each one lies, and `ifInState` makes the server refuse if that
    /// has changed since: a mail that somebody is just taking out of the trash
    /// must not be destroyed.
    async fn delete_part_from_trash(
        &self,
        path: &str,
        ids: &[String],
        deletion: &mut TrashDeletion,
    ) -> Result<()> {
        let account = self.account_id().await?;
        let mut attempt = 0;
        loop {
            attempt += 1;
            let response = self
                .call(
                    "Email/get",
                    json!({
                        "accountId": account,
                        "ids": ids,
                        "properties": ["id", "mailboxIds"]
                    }),
                )
                .await?;
            let mut destroy: Vec<String> = Vec::new();
            let mut update = serde_json::Map::new();
            for entry in all_answered(&response, ids.len())? {
                let Some(id) = entry.get("id").and_then(Value::as_str) else {
                    continue;
                };
                if !is_in(&entry, path) {
                    continue;
                }
                let elsewhere = entry
                    .get("mailboxIds")
                    .and_then(Value::as_object)
                    .is_some_and(|mailboxes| mailboxes.len() > 1);
                if elsewhere {
                    let trash = format!("mailboxIds/{}", json_pointer(path));
                    update.insert(id.to_owned(), json!({ trash: null }));
                } else {
                    destroy.push(id.to_owned());
                }
            }
            if destroy.is_empty() && update.is_empty() {
                deletion.gone.extend_from_slice(ids);
                return Ok(());
            }
            let state = response.get("state").and_then(Value::as_str);
            let mut arguments =
                json!({ "accountId": account, "destroy": destroy, "update": update });
            if let Some(state) = state {
                arguments["ifInState"] = json!(state);
            }
            let response = match self.call("Email/set", arguments).await {
                Err(ProtocolError::Unexpected(text))
                    if text.ends_with("stateMismatch") && attempt < TRASH_ATTEMPTS =>
                {
                    continue;
                }
                response => response?,
            };
            let mut kept: HashSet<String> = HashSet::new();
            for field in ["notDestroyed", "notUpdated"] {
                let refused = response.get(field).and_then(Value::as_object);
                for (id, error) in refused.into_iter().flatten() {
                    let kind = error
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or(mail_texts::proto_unknown());
                    // Already gone counts as gone.
                    if kind != "notFound" {
                        deletion.refused = Some(mail_texts::proto_not_deleted(id, kind));
                        kept.insert(id.clone());
                    }
                }
            }
            let gone = ids.iter().filter(|id| !kept.contains(*id)).cloned();
            deletion.gone.extend(gone);
            return Ok(());
        }
    }

    /// The id of the folder with a role (`drafts`, `sent` …).
    async fn folder_with_role(&self, role: &str) -> Result<Option<String>> {
        Ok(self
            .folders()
            .await?
            .into_iter()
            .find(|folders| folders.role.as_deref() == Some(role))
            .map(|folders| folders.path))
    }

    /// The identity to send as: the one with the sender address, otherwise
    /// the first. Without an identity the server accepts no submission.
    async fn identity(&self, sender: &str) -> Result<String> {
        let account = self.account_id().await?;
        let response = self
            .call_with(
                SEND_CAPABILITIES,
                "Identity/get",
                json!({ "accountId": account, "ids": null }),
            )
            .await?;
        let list = response
            .get("list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let matching = list.iter().find(|identity| {
            identity
                .get("email")
                .and_then(Value::as_str)
                .is_some_and(|address| address.eq_ignore_ascii_case(sender))
        });
        matching
            .or_else(|| list.first())
            .and_then(|identity| identity.get("id"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                ProtocolError::Unexpected(mail_texts::proto_no_sender_identity().to_owned())
            })
    }
}

#[async_trait]
impl AccountBackend for JmapBackend {
    async fn folders(&self) -> Result<Vec<Folder>> {
        let account = self.account_id().await?;
        let response = self
            .call(
                "Mailbox/get",
                json!({
                    "accountId": account,
                    "ids": null,
                    "properties": ["id", "name", "parentId", "role", "totalEmails", "unreadEmails"]
                }),
            )
            .await?;

        let list = response
            .get("list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        Ok(list
            .into_iter()
            .filter_map(|entry| {
                let id = entry.get("id")?.as_str()?.to_owned();
                let name = entry
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                Some(Folder {
                    // The path is the Mailbox id: it stays the same when
                    // someone renames the folder. The name is only for
                    // display.
                    path: id,
                    name,
                    delimiter: '/',
                    parent: entry
                        .get("parentId")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    total: entry
                        .get("totalEmails")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32,
                    unread: entry
                        .get("unreadEmails")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32,
                    // JMAP roles are named like the SPECIAL-USE attributes,
                    // only lowercase — "sent", "drafts", "trash", "junk".
                    role: entry.get("role").and_then(Value::as_str).map(str::to_owned),
                    uidvalidity: None,
                    highestmodseq: None,
                })
            })
            .collect())
    }

    async fn unread(&self, paths: &[String]) -> Result<HashMap<String, u32>> {
        let account = self.account_id().await?;
        let response = self
            .call(
                "Mailbox/get",
                json!({
                    "accountId": account,
                    "ids": paths,
                    "properties": ["id", "unreadEmails"]
                }),
            )
            .await?;
        Ok(response
            .get("list")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let id = entry.get("id")?.as_str()?.to_owned();
                Some((id, entry.get("unreadEmails")?.as_u64()? as u32))
            })
            .collect())
    }

    async fn headers(&self, path: &str, cursor: Option<&str>, count: u32) -> Result<Page> {
        let account = self.account_id().await?;
        let begin: u64 = cursor.and_then(|value| value.parse().ok()).unwrap_or(0);

        // Take the `state` BEFORE reading. Whatever happens between it and
        // the query, `Email/changes` reports once more next time — filed
        // twice does no harm, swallowed does.
        let sync_state = match cursor {
            Some(_) => None,
            None => {
                let empty = self
                    .call("Email/get", json!({ "accountId": account, "ids": [] }))
                    .await?;
                Some(SyncState {
                    state: empty
                        .get("state")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    ..SyncState::default()
                })
            }
        };

        let found = self
            .call(
                "Email/query",
                json!({
                    "accountId": account,
                    "filter": { "inMailbox": path },
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                    "position": begin,
                    "limit": count,
                    "calculateTotal": true
                }),
            )
            .await?;

        // An answer without the list is no empty folder: the core would
        // clear it on the device.
        let ids = list(&found, "ids")?;
        let total = found.get("total").and_then(Value::as_u64).unwrap_or(0);

        if ids.is_empty() {
            if total > begin {
                return Err(ProtocolError::Unexpected(
                    mail_texts::proto_messages_withheld().to_owned(),
                ));
            }
            return Ok(Page {
                headers: Vec::new(),
                next_cursor: None,
                uidvalidity: None,
                sync_state,
            });
        }

        let fetched = begin + ids.len() as u64;
        let next_cursor = (fetched < total).then(|| fetched.to_string());

        let messages = self
            .call(
                "Email/get",
                json!({
                    "accountId": account,
                    "ids": ids,
                    "properties": HEADER_PROPERTIES
                }),
            )
            .await?;

        let entries = all_answered(&messages, ids.len())?;

        Ok(Page {
            headers: entries.iter().filter_map(to_headers).collect(),
            next_cursor,
            uidvalidity: None,
            sync_state,
        })
    }

    /// Only the ids, newest first, until enough are missing. It asks right
    /// away for one more than are known plus are to be fetched: without
    /// gaps, one request is then enough. If the server hands out fewer, it
    /// continues behind them.
    async fn backfill(
        &self,
        path: &str,
        known: &HashSet<String>,
        refetch: &HashSet<String>,
        count: u32,
    ) -> Result<Backfill> {
        let account = self.account_id().await?;
        let mut ids: Vec<String> = Vec::new();
        let mut state: Option<Value> = None;
        let mut unchanged = true;
        let (missing, complete) = loop {
            let found = self
                .call(
                    "Email/query",
                    json!({
                        "accountId": account,
                        "filter": { "inMailbox": path },
                        "sort": [{ "property": "receivedAt", "isAscending": false }],
                        "position": ids.len(),
                        "limit": known.len() + count as usize + 1
                    }),
                )
                .await?;
            // If the folder changes between two requests, the positions
            // shift, and a mail can slip through in between.
            let now = found.get("queryState").cloned();
            unchanged &= state.is_none() || state == now;
            state = now;

            let before = ids.len();
            ids.extend(
                found
                    .get("ids")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned),
            );
            let (missing, all) = missing_ids(ids.iter().cloned(), known, refetch, count);
            // Only an empty page means the end: the server does not have to
            // say how many it hands out at most.
            if !all || ids.len() == before {
                break (missing, all);
            }
        };

        let mut headers = Vec::new();
        if !missing.is_empty() {
            let messages = self
                .call(
                    "Email/get",
                    json!({
                        "accountId": account,
                        "ids": missing,
                        "properties": HEADER_PROPERTIES
                    }),
                )
                .await?;
            headers.extend(
                messages
                    .get("list")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(to_headers),
            );
        }
        Ok(Backfill {
            headers,
            complete: complete && unchanged,
            uidvalidity: None,
        })
    }

    /// Pages with `anchor` instead of by position: if a mail disappears on the
    /// way, the positions move up, and another would slip through unseen.
    async fn ids(&self, path: &str) -> Result<IdList> {
        let account = self.account_id().await?;
        // Before paging: whatever arrives meanwhile is reported by `new_ids`.
        let cursor = self.email_state(&account).await?;
        'from_scratch: for _ in 0..IDS_ATTEMPTS {
            let mut ids: Vec<String> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            loop {
                let mut question = json!({
                    "accountId": account,
                    "filter": { "inMailbox": path },
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                    "limit": PER_REQUEST
                });
                if let Some(last_id) = ids.last() {
                    question["anchor"] = json!(last_id);
                    question["anchorOffset"] = json!(1);
                }
                let page = match self.call("Email/query", question).await {
                    Err(ProtocolError::Unexpected(text)) if text.ends_with("anchorNotFound") => {
                        continue 'from_scratch;
                    }
                    response => list(&response?, "ids")?,
                };
                // Only an empty page means the end: the server does not
                // have to say how many it hands out at most.
                if page.is_empty() {
                    ids.reverse();
                    return Ok(IdList {
                        ids,
                        uidvalidity: None,
                        cursor,
                    });
                }
                let before = ids.len();
                for id in page.iter().filter_map(Value::as_str) {
                    if seen.insert(id.to_owned()) {
                        ids.push(id.to_owned());
                    }
                }
                if ids.len() == before {
                    return Err(ProtocolError::Unexpected(
                        mail_texts::proto_paging_stuck().to_owned(),
                    ));
                }
            }
        }
        Err(ProtocolError::Unexpected(
            mail_texts::proto_folder_changes_too_fast().to_owned(),
        ))
    }

    /// `Email/changes` applies to the whole account: which of the changed
    /// Emails are in the folder only `Email/get` tells. Without a change it
    /// stays at one request.
    async fn new_ids(
        &self,
        path: &str,
        _uidvalidity: Option<u32>,
        cursor: &str,
    ) -> Result<Option<IdList>> {
        let account = self.account_id().await?;
        let Some(changed) = self.changed_since(&account, cursor).await? else {
            return Ok(None);
        };
        let mut in_folder: Vec<(i64, String)> = Vec::new();
        for part in changed.ids.chunks(PER_REQUEST) {
            let response = self
                .call(
                    "Email/get",
                    json!({
                        "accountId": account,
                        "ids": part,
                        "properties": ["id", "mailboxIds", "receivedAt"]
                    }),
                )
                .await?;
            for entry in list(&response, "list")? {
                if !is_in(&entry, path) {
                    continue;
                }
                if let Some(id) = entry.get("id").and_then(Value::as_str) {
                    let received = entry
                        .get("receivedAt")
                        .and_then(Value::as_str)
                        .and_then(timestamp::from_rfc3339)
                        .unwrap_or(0);
                    in_folder.push((received, id.to_owned()));
                }
            }
        }
        in_folder.sort();
        Ok(Some(IdList {
            ids: in_folder.into_iter().map(|(_, id)| id).collect(),
            uidvalidity: None,
            cursor: Some(changed.state),
        }))
    }

    async fn headers_of(
        &self,
        _path: &str,
        _uidvalidity: Option<u32>,
        ids: &[String],
    ) -> Result<Option<Vec<Headers>>> {
        let account = self.account_id().await?;
        let mut headers = Vec::new();
        for part in ids.chunks(PER_REQUEST) {
            let response = self
                .call(
                    "Email/get",
                    json!({
                        "accountId": account,
                        "ids": part,
                        "properties": HEADER_PROPERTIES
                    }),
                )
                .await?;
            headers.extend(list(&response, "list")?.iter().filter_map(to_headers));
        }
        Ok(Some(headers))
    }

    async fn raw_message_at(&self, path: &str, location: &Location) -> Result<RawLookup> {
        let account = self.account_id().await?;
        let response = self
            .call(
                "Email/get",
                json!({
                    "accountId": account,
                    "ids": [location.id],
                    "properties": ["id", "blobId", "mailboxIds"]
                }),
            )
            .await?;
        let found = list(&response, "list")?;
        let Some(entry) = found.first().filter(|entry| is_in(entry, path)) else {
            return Ok(RawLookup::Gone);
        };
        let blob_id = entry.get("blobId").and_then(Value::as_str).ok_or_else(|| {
            ProtocolError::Unexpected(mail_texts::proto_no_blob_for(&location.id))
        })?;
        Ok(RawLookup::Found(
            self.download_blob(&account, blob_id).await?,
        ))
    }

    async fn has_attachments(&self, _path: &str, ids: &[String]) -> Result<Vec<(String, bool)>> {
        let account = self.account_id().await?;
        let messages = self
            .call(
                "Email/get",
                json!({
                    "accountId": account,
                    "ids": ids,
                    "properties": ["id", "bodyStructure"],
                    "bodyProperties": attachment::JMAP_PART_PROPERTIES
                }),
            )
            .await?;
        Ok(messages
            .get("list")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let id = entry.get("id")?.as_str()?.to_owned();
                Some((id, attachment::in_jmap(entry.get("bodyStructure")?)))
            })
            .collect())
    }

    /// The changes path for JMAP: `Email/changes` since the remembered `state`.
    ///
    /// `Email/changes` applies to the whole account, not to one Mailbox.
    /// That is why `Email/get` fetches the changed Emails with `mailboxIds`: if
    /// one is still in this folder, it is filed again (with its flags); if
    /// it is no longer in it, it has been removed here.
    /// `Email/queryChanges` would be per folder, but reports no flag
    /// changes — `keywords` is neither a filter nor a sort order.
    async fn changes(
        &self,
        path: &str,
        sync_state: &SyncState,
        _known: &[String],
    ) -> Result<Option<Changes>> {
        let Some(mut since) = sync_state.state.clone() else {
            return Ok(None);
        };
        let account = self.account_id().await?;

        let mut changed: Vec<String> = Vec::new();
        let mut removed: Vec<String> = Vec::new();
        let mut more = true;
        for _ in 0..MAX_CHANGES_ROUNDS {
            let room = MAX_CHANGES.saturating_sub(changed.len());
            if room == 0 {
                break;
            }
            let response = match self
                .call(
                    "Email/changes",
                    json!({ "accountId": account, "sinceState": since, "maxChanges": room }),
                )
                .await
            {
                Ok(response) => response,
                // The server does not keep its log that far back (or not
                // at all). Not an error — just no shortcut.
                Err(ProtocolError::Unexpected(text))
                    if text.ends_with("cannotCalculateChanges") =>
                {
                    return Ok(None);
                }
                Err(error) => return Err(error),
            };

            let ids = |field: &str| -> Vec<String> {
                response
                    .get(field)
                    .and_then(Value::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default()
            };
            changed.extend(ids("created"));
            changed.extend(ids("updated"));
            removed.extend(ids("destroyed"));

            let reached = response
                .get("newState")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    ProtocolError::Unexpected(mail_texts::proto_changes_without_state().into())
                })?
                .to_owned();
            more = response
                .get("hasMoreChanges")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            // More, but from the same place: asking on would never end.
            if more && reached == since {
                return Ok(None);
            }
            since = reached;
            if !more {
                break;
            }
        }

        changed.sort();
        changed.dedup();

        let mut headers = Vec::new();
        let mut properties = HEADER_PROPERTIES.to_vec();
        properties.push("mailboxIds");
        // Usually one part: a server need not keep to `maxChanges`.
        for part in changed.chunks(PER_REQUEST) {
            let messages = self
                .call(
                    "Email/get",
                    json!({
                        "accountId": account,
                        "ids": part,
                        "properties": properties
                    }),
                )
                .await?;

            for entry in &all_answered(&messages, part.len())? {
                let in_folder = entry
                    .pointer(&format!("/mailboxIds/{}", json_pointer(path)))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if in_folder {
                    headers.extend(to_headers(entry));
                } else if let Some(id) = entry.get("id").and_then(Value::as_str) {
                    removed.push(id.to_owned());
                }
            }
            // Deleted between `changes` and `get`.
            for id in messages
                .get("notFound")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                removed.push(id.to_owned());
            }
        }

        Ok(Some(Changes {
            headers,
            flags: Vec::new(),
            removed,
            sync_state: SyncState {
                state: Some(since),
                ..SyncState::default()
            },
            more,
        }))
    }

    async fn raw_message(&self, _path: &str, id: &str) -> Result<Vec<u8>> {
        let account = self.account_id().await?;
        let message = self
            .call(
                "Email/get",
                json!({ "accountId": account, "ids": [id], "properties": ["blobId"] }),
            )
            .await?;

        let blob_id = message
            .pointer("/list/0/blobId")
            .and_then(Value::as_str)
            .ok_or_else(|| ProtocolError::Unexpected(mail_texts::proto_no_blob_for(id)))?;

        self.download_blob(&account, blob_id).await
    }

    async fn set_flags(&self, _path: &str, id: &str, add: &[Flag], remove: &[Flag]) -> Result<()> {
        let account = self.account_id().await?;

        // JMAP sets single keywords via patch paths:
        // `keywords/$seen: true` instead of a whole set. That is the
        // form that does not throw away concurrent changes from other devices.
        let mut changes = serde_json::Map::new();
        for flag in add {
            changes.insert(format!("keywords/{}", to_keyword(flag)), json!(true));
        }
        for flag in remove {
            changes.insert(format!("keywords/{}", to_keyword(flag)), Value::Null);
        }

        let response = self
            .call(
                "Email/set",
                json!({ "accountId": account, "update": { id: changes } }),
            )
            .await?;

        check_not_updated(&response, id)
    }

    async fn move_message(&self, _from: &str, id: &str, destination: &str) -> Result<()> {
        let account = self.account_id().await?;

        // The membership is REPLACED, not moved: in JMAP a message can sit
        // in several folders, and "one membership off, one on" would not
        // be the same when repeated.
        let response = self
            .call(
                "Email/set",
                json!({
                    "accountId": account,
                    "update": { id: { "mailboxIds": { destination: true } } }
                }),
            )
            .await?;

        // Deleted for good in the meantime, by another device: then there is
        // nothing left to move. IMAP answers OK to that as well.
        if response
            .pointer(&format!("/notUpdated/{}/type", json_pointer(id)))
            .and_then(Value::as_str)
            == Some("notFound")
        {
            return Ok(());
        }

        check_not_updated(&response, id)
    }

    async fn append(&self, path: &str, raw: &[u8], received_at: i64, flags: &[Flag]) -> Result<()> {
        let words: Vec<String> = flags.iter().map(to_keyword).collect();
        self.import_message(path, raw, received_at, &words)
            .await
            .map(|_| ())
    }

    /// JMAP names the id right on import — no search needed.
    async fn append_and_locate(
        &self,
        path: &str,
        raw: &[u8],
        received_at: i64,
        flags: &[Flag],
        _message_id: &str,
    ) -> Result<Option<Location>> {
        let words: Vec<String> = flags.iter().map(to_keyword).collect();
        let id = self.import_message(path, raw, received_at, &words).await?;
        Ok(Some(Location {
            id,
            uidvalidity: None,
        }))
    }

    /// Via the newest messages of the folder and not via the `header`
    /// filter: a server need not support that (RFC 8621 §4.4.1). Only a
    /// message that was just appended is looked for. If the folder has more
    /// than `MAX_MESSAGE_ID_SCAN`, "not found" is inconclusive.
    async fn find_by_message_id(&self, path: &str, message_id: &str) -> Result<Lookup> {
        let account = self.account_id().await?;
        let matches_found = self
            .call(
                "Email/query",
                json!({
                    "accountId": account,
                    "filter": { "inMailbox": path },
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                    "limit": MAX_MESSAGE_ID_SCAN
                }),
            )
            .await?;
        let ids = matches_found
            .get("ids")
            .cloned()
            .unwrap_or_else(|| json!([]));
        let seen = ids.as_array().map_or(0, Vec::len);
        let whole = seen < MAX_MESSAGE_ID_SCAN;
        if seen == 0 {
            return Ok(Lookup::Absent);
        }
        let messages = self
            .call(
                "Email/get",
                json!({ "accountId": account, "ids": ids, "properties": ["id", "messageId"] }),
            )
            .await?;
        let locations: Vec<Location> = messages
            .get("list")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|entry| {
                entry
                    .get("messageId")
                    .and_then(Value::as_array)
                    .is_some_and(|list| list.iter().any(|id| id == message_id))
            })
            .filter_map(|entry| entry.get("id").and_then(Value::as_str))
            .map(|id| Location {
                id: id.to_owned(),
                uidvalidity: None,
            })
            .collect();
        Ok(if locations.is_empty() && !whole {
            Lookup::Unclear
        } else {
            Lookup::from_locations(locations)
        })
    }

    /// ONE `Email/query` across all Mailboxes with `filter.text`, then
    /// `Email/get` with `mailboxIds`: an Email belongs to each of its
    /// folders listed in `paths`. JMAP does not search Mailboxes one by one,
    /// so only all or nothing can be refused — and then it is an
    /// error.
    async fn search(&self, paths: &[String], query: &str, count: u32) -> Result<ServerSearch> {
        let query = query.trim();
        if query.is_empty() || paths.is_empty() {
            return Ok(ServerSearch::default());
        }
        let account = self.account_id().await?;
        let matches_found = self
            .call(
                "Email/query",
                json!({
                    "accountId": account,
                    "filter": { "text": query },
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                    "limit": count.max(1)
                }),
            )
            .await?;
        let ids = matches_found
            .get("ids")
            .cloned()
            .unwrap_or_else(|| json!([]));
        if ids.as_array().is_none_or(Vec::is_empty) {
            return Ok(ServerSearch::default());
        }

        let mut properties: Vec<&str> = HEADER_PROPERTIES.to_vec();
        properties.push("mailboxIds");
        let messages = self
            .call(
                "Email/get",
                json!({ "accountId": account, "ids": ids, "properties": properties }),
            )
            .await?;

        let mut hits = Vec::new();
        for entry in messages
            .get("list")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(headers) = to_headers(entry) else {
                continue;
            };
            let Some(folders) = entry.get("mailboxIds").and_then(Value::as_object) else {
                continue;
            };
            for (path, contained) in folders {
                if contained.as_bool() == Some(true) && paths.iter().any(|wanted| wanted == path) {
                    hits.push(ServerHit {
                        path: path.clone(),
                        headers: headers.clone(),
                        uidvalidity: None,
                    });
                }
            }
        }
        Ok(ServerSearch {
            hits,
            rejected: Vec::new(),
        })
    }

    async fn delete_permanently(&self, _path: &str, location: &Location) -> Result<bool> {
        let account = self.account_id().await?;
        let response = self
            .call(
                "Email/set",
                json!({ "accountId": account, "destroy": [location.id] }),
            )
            .await?;
        let error = response
            .get("notDestroyed")
            .and_then(|list| list.get(&location.id))
            .map(|error| {
                error
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or(mail_texts::proto_unknown())
                    .to_owned()
            });
        match error.as_deref() {
            // Already gone counts as gone.
            None | Some("notFound") => Ok(true),
            Some(kind) => Err(ProtocolError::Unexpected(mail_texts::proto_not_deleted(
                &location.id,
                kind,
            ))),
        }
    }

    async fn delete_from_trash(
        &self,
        path: &str,
        _uidvalidity: Option<u32>,
        ids: &[String],
    ) -> Result<Option<TrashDeletion>> {
        let at_most = self.session().await?.max_objects_in_set;
        let mut deletion = TrashDeletion::default();
        for part in ids.chunks(at_most) {
            self.delete_part_from_trash(path, part, &mut deletion)
                .await?;
        }
        Ok(Some(deletion))
    }

    async fn create_drafts_folder(&self) -> Result<String> {
        let account = self.account_id().await?;
        let response = self
            .call(
                "Mailbox/set",
                json!({
                    "accountId": account,
                    "create": { NEW: { "name": "Drafts", "role": "drafts" } }
                }),
            )
            .await?;
        response
            .pointer(&format!("/created/{NEW}/id"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                ProtocolError::Unexpected(mail_texts::proto_drafts_folder_not_created().to_owned())
            })
    }

    /// JMAP has no PERMANENTFLAGS: keywords are part of the
    /// protocol (RFC 8621, 4.1.1), every Mailbox supports them.
    async fn supports_own_keywords(&self, _path: &str) -> Result<bool> {
        Ok(true)
    }

    async fn ensure_folder(&self, name: &str) -> Result<String> {
        let account = self.account_id().await?;
        let list = self
            .call(
                "Mailbox/get",
                json!({ "accountId": account, "properties": ["id", "name", "parentId"] }),
            )
            .await?;
        let present = list
            .get("list")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|folders| {
                folders.get("name").and_then(Value::as_str) == Some(name)
                    && folders.get("parentId").is_none_or(Value::is_null)
            })
            .and_then(|folders| folders.get("id").and_then(Value::as_str));
        if let Some(id) = present {
            return Ok(id.to_owned());
        }
        let response = self
            .call(
                "Mailbox/set",
                json!({ "accountId": account, "create": { NEW: { "name": name } } }),
            )
            .await?;
        response
            .pointer(&format!("/created/{NEW}/id"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| ProtocolError::Unexpected(mail_texts::proto_folder_not_created(name)))
    }

    async fn create_folder_below(&self, parent: &Folder, name: &str) -> Result<()> {
        let account = self.account_id().await?;
        let new = json!({ "name": name, "parentId": parent.path, "isSubscribed": true });
        let response = self
            .call(
                "Mailbox/set",
                json!({ "accountId": account, "create": { NEW: new } }),
            )
            .await?;
        response
            .pointer(&format!("/created/{NEW}/id"))
            .map(|_| ())
            .ok_or_else(|| ProtocolError::Unexpected(mail_texts::proto_folder_not_created(name)))
    }

    /// Sending with JMAP means: first import the message as a draft, then
    /// submit it. After a successful submission the server deletes the
    /// draft itself (`onSuccessDestroyEmail`) — the copy in "Sent" is
    /// filed separately by the core afterwards, with the Bcc line, which
    /// must be missing here.
    async fn send(&self, raw: &[u8], sender: &str, recipients: &[String]) -> Result<()> {
        if !self.session().await?.can_send {
            return Err(ProtocolError::Unexpected(
                mail_texts::proto_no_jmap_sending().to_owned(),
            ));
        }
        let account = self.account_id().await?;
        let identity = self.identity(sender).await?;

        let target_folder = match self.folder_with_role("drafts").await? {
            Some(folders) => folders,
            None => self.folder_with_role("sent").await?.ok_or_else(|| {
                ProtocolError::Unexpected(mail_texts::proto_no_folder_to_submit().to_owned())
            })?,
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        let draft = self
            .import_message(
                &target_folder,
                raw,
                now,
                &["$draft".to_owned(), "$seen".to_owned()],
            )
            .await?;

        let response = self
            .call_with(
                SEND_CAPABILITIES,
                "EmailSubmission/set",
                json!({
                    "accountId": account,
                    "create": { "auftrag": {
                        "identityId": identity,
                        "emailId": draft,
                        // The envelope explicitly: without it the server
                        // reads the recipients from the headers — and the
                        // Bcc is not there.
                        "envelope": {
                            "mailFrom": { "email": sender },
                            "rcptTo": recipients
                                .iter()
                                .map(|address| json!({ "email": address }))
                                .collect::<Vec<_>>(),
                        }
                    }},
                    "onSuccessDestroyEmail": ["#auftrag"]
                }),
            )
            .await;

        let error = match &response {
            Ok(response) => response.pointer("/notCreated/auftrag").map(|error| {
                let kind = error
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or(mail_texts::proto_unknown());
                let description = error
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                ProtocolError::Unexpected(mail_texts::proto_submission_rejected(kind, description))
            }),
            Err(_) => None,
        };
        if response.is_err() || error.is_some() {
            // Do not leave the draft behind: otherwise every failed attempt
            // leaves one more copy in Drafts.
            let _ = self
                .call(
                    "Email/set",
                    json!({ "accountId": account, "destroy": [draft] }),
                )
                .await;
        }
        response?;
        match error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn restart_connecting(&self) {
        self.restart.ring();
    }

    async fn notifier(&self, _path: &str) -> Result<Option<Box<dyn Notifier>>> {
        let Some(template) = self.session().await?.event_source_template.clone() else {
            tracing::info!(base_url = %self.base_url, "JMAP server without eventSourceUrl — polling remains");
            return Ok(None);
        };
        // Only Email and Mailbox: those are the types a sync asks
        // about. `closeafter=no` keeps the stream open; `ping` makes the
        // server send a sign of life whose absence reveals a dead
        // connection.
        let address = template
            .replace("{types}", "Email,Mailbox")
            .replace("{closeafter}", "no")
            .replace("{ping}", &PING.as_secs().to_string());
        let client = self.client()?;
        let response = self
            .restart
            .run(|| {
                let request = client
                    .get(&address)
                    .basic_auth(&self.username, Some(&self.secret))
                    .header(reqwest::header::ACCEPT, "text/event-stream");
                Self::headers_within(self.silence, request)
            })
            .await
            .map_err(|reason| ProtocolError::Unreachable(format!("Push: {reason}")))?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ProtocolError::LoginRejected(
                mail_texts::proto_credentials_refused().to_owned(),
            ));
        }
        if !response.status().is_success() {
            return Err(ProtocolError::Unreachable(format!(
                "Push: HTTP {}",
                response.status()
            )));
        }
        tracing::debug!(base_url = %self.base_url, "JMAP notifier is up");
        Ok(Some(Box::new(JmapNotifier {
            response,
            buffer: Vec::new(),
            last_activity: tokio::time::Instant::now(),
        })))
    }

    fn push_subscriptions(&self) -> Option<&dyn PushSubscriptions> {
        Some(self)
    }

    async fn check_connection(&self) -> Result<()> {
        self.folders().await?;
        // Not an error if the server does not offer JMAP sending: then
        // only sending fails, with a clear message. Here it is only
        // logged.
        if !self.session().await?.can_send {
            tracing::warn!("JMAP server does not offer sending");
        }
        Ok(())
    }
}

/// `PushSubscription` belongs to the login, not to an account: its methods
/// take no `accountId` and need only the core capability (RFC 8620 §7.2).
const CORE_CAPABILITY: &[&str] = &["urn:ietf:params:jmap:core"];

/// What rings: delivered mail and nothing else (RFC 8621 §1.5). With
/// `Email` every "seen" from another device would wake the phone.
const PUSH_TYPES: &[&str] = &["EmailDelivery"];

impl JmapBackend {
    /// The subscriptions of `device`: id, and whether it is confirmed.
    async fn push_subscriptions_of(&self, device: &str) -> Result<Vec<(String, bool)>> {
        let response = self
            .call_with(
                CORE_CAPABILITY,
                "PushSubscription/get",
                json!({
                    "ids": null,
                    "properties": ["id", "deviceClientId", "verificationCode"],
                }),
            )
            .await?;
        Ok(list(&response, "list")?
            .iter()
            .filter(|entry| entry.get("deviceClientId").and_then(Value::as_str) == Some(device))
            .filter_map(|entry| {
                let id = entry.get("id").and_then(Value::as_str)?;
                let confirmed = entry
                    .get("verificationCode")
                    .is_some_and(|code| !code.is_null());
                Some((id.to_owned(), confirmed))
            })
            .collect())
    }

    async fn set_push(&self, arguments: Value) -> Result<Value> {
        self.call_with(CORE_CAPABILITY, "PushSubscription/set", arguments)
            .await
    }
}

/// base64url with its padding. Devices give the keys without, and Stalwart
/// before 0.16.14 then refuses them ("Failed to decode keys", measured with
/// 0.16.13); 1.2.4 takes both.
fn padded(key: &str) -> String {
    let key = key.trim_end_matches('=');
    format!("{key}{}", "=".repeat((4 - key.len() % 4) % 4))
}

#[async_trait]
impl PushSubscriptions for JmapBackend {
    async fn vapid_key(&self) -> Result<Option<String>> {
        Ok(self.session().await?.vapid_key.clone())
    }

    async fn subscribe(&self, device: &str, target: &PushTarget) -> Result<()> {
        // Address and keys cannot be changed afterwards (RFC 8620 §7.2):
        // a new one takes the place of the old one, in the same call.
        let old: Vec<String> = self
            .push_subscriptions_of(device)
            .await?
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let response = self
            .set_push(json!({
                "create": { NEW: {
                    "deviceClientId": device,
                    "url": target.url,
                    "keys": { "p256dh": padded(&target.p256dh), "auth": padded(&target.auth) },
                    "types": PUSH_TYPES,
                    // As long as the server allows: Stalwart gives 7 days.
                    "expires": null,
                }},
                "destroy": old,
            }))
            .await?;
        if response
            .pointer(&format!("/created/{NEW}/id"))
            .and_then(Value::as_str)
            .is_some()
        {
            return Ok(());
        }
        let refused = response.pointer(&format!("/notCreated/{NEW}"));
        let reason = refused
            .and_then(|error| error.get("description").or_else(|| error.get("type")))
            .and_then(Value::as_str)
            .unwrap_or(mail_texts::proto_unknown());
        Err(ProtocolError::Unexpected(format!(
            "PushSubscription/set: {reason}"
        )))
    }

    async fn confirm(&self, subscription_id: &str, code: &str) -> Result<bool> {
        let response = self
            .set_push(json!({
                "update": { subscription_id: { "verificationCode": code } }
            }))
            .await?;
        let gone = response
            .get("notUpdated")
            .and_then(|refused| refused.get(subscription_id))
            .and_then(|error| error.get("type"))
            .is_some_and(|kind| kind == "notFound");
        if gone {
            return Ok(false);
        }
        check_not_updated(&response, subscription_id)?;
        Ok(true)
    }

    async fn renew(&self, device: &str) -> Result<bool> {
        let confirmed = self
            .push_subscriptions_of(device)
            .await?
            .into_iter()
            .find(|(_, confirmed)| *confirmed);
        let Some((id, _)) = confirmed else {
            return Ok(false);
        };
        let response = self
            .set_push(json!({ "update": { &id: { "expires": null } } }))
            .await?;
        check_not_updated(&response, &id)?;
        Ok(true)
    }

    async fn unsubscribe(&self, device: &str) -> Result<()> {
        let ids: Vec<String> = self
            .push_subscriptions_of(device)
            .await?
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        if ids.is_empty() {
            return Ok(());
        }
        // Gone in between is as good as removed; a network error is already
        // an error of the call.
        self.set_push(json!({ "destroy": ids })).await?;
        Ok(())
    }
}

/// How often the server should write a sign of life into the push stream.
const PING: std::time::Duration = std::time::Duration::from_secs(30);

/// If nothing at all arrives for this long — not even a ping — the stream
/// counts as dead. Two pings and some slack: a single late one should not
/// cost a new connection right away.
const DEAD_AFTER_SILENCE: std::time::Duration = std::time::Duration::from_secs(75);

/// JMAP push via Server-Sent Events, read by hand: the format is
/// `event:` and `data:` lines, separated by an empty line — not worth a
/// dependency of its own.
pub struct JmapNotifier {
    response: reqwest::Response,
    /// What has been read from the stream but is not yet a complete message.
    buffer: Vec<u8>,
    /// When anything last arrived.
    last_activity: tokio::time::Instant,
}

/// One complete SSE message from the front of the buffer, if already there.
/// Returns the event name (`message` if none is given).
fn sse_message(buffer: &mut Vec<u8>) -> Option<String> {
    let end = buffer
        .windows(2)
        .position(|pair_bytes| pair_bytes == b"\n\n")
        .map(|index| (index, 2))
        .into_iter()
        .chain(
            buffer
                .windows(4)
                .position(|quad_bytes| quad_bytes == b"\r\n\r\n")
                .map(|index| (index, 4)),
        )
        .min_by_key(|(index, _)| *index)?;
    let message: Vec<u8> = buffer.drain(..end.0 + end.1).collect();
    let text = String::from_utf8_lossy(&message);
    let mut name = None;
    let mut data = false;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("event:") {
            name = Some(value.trim().to_owned());
        } else if line.starts_with("data:") {
            data = true;
        }
    }
    // Only comments (`: …`) or empty: no message, but consumed.
    if name.is_none() && !data {
        return Some(String::new());
    }
    Some(name.unwrap_or_else(|| "message".to_owned()))
}

#[async_trait]
impl Notifier for JmapNotifier {
    async fn wait(&mut self, at_most: std::time::Duration) -> Result<Notice> {
        let end = tokio::time::Instant::now() + at_most;
        loop {
            // First whatever is already in the buffer. If several changes
            // came at once, it rings ONCE — one sync fetches them all.
            let mut changed = false;
            while let Some(name) = sse_message(&mut self.buffer) {
                // `state` is the state change (RFC 8620 §7.3); a server
                // that omits the name sends it as `message`.
                // `ping` and comments are only signs of life.
                if name == "state" || name == "message" {
                    changed = true;
                }
            }
            if changed {
                return Ok(Notice::Changed);
            }

            let dead_at = self.last_activity + DEAD_AFTER_SILENCE;
            let until = end.min(dead_at);
            match tokio::time::timeout_at(until, self.response.chunk()).await {
                Ok(Ok(Some(chunk))) => {
                    self.last_activity = tokio::time::Instant::now();
                    self.buffer.extend_from_slice(&chunk);
                }
                Ok(Ok(None)) => {
                    return Err(ProtocolError::Unreachable(
                        mail_texts::proto_push_stream_ended().to_owned(),
                    ));
                }
                Ok(Err(error)) => {
                    return Err(ProtocolError::Unreachable(format!("Push: {error}")));
                }
                Err(_) if tokio::time::Instant::now() >= dead_at => {
                    return Err(ProtocolError::Unreachable(
                        mail_texts::proto_push_stream_silent().to_owned(),
                    ));
                }
                Err(_) => return Ok(Notice::Quiet),
            }
        }
    }
}

/// `Email/set` reports failures per id in `notUpdated` — with HTTP 200.
/// A key as part of a JSON pointer (RFC 6901): `~` and `/`
/// must be escaped. Mailbox ids are usually harmless, but that is not
/// guaranteed.
/// What `Email/changes` reported.
struct Changed {
    ids: Vec<String>,
    /// It reaches up to here.
    state: String,
}

/// The `list` of an `Email/get` that asked for `asked` ids. Each one is in it
/// or under `notFound` (RFC 8620 §5.1). An answer that passes over some would
/// lose them for good, because the next question starts at the new state.
fn all_answered(response: &Value, asked: usize) -> Result<Vec<Value>> {
    let entries = list(response, "list")?;
    let not_found = response
        .get("notFound")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    if entries.len() + not_found < asked {
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_messages_withheld().to_owned(),
        ));
    }
    Ok(entries)
}

/// A field that MUST be a list. If it is missing, that is an error and not
/// an empty list.
fn list(response: &Value, field: &str) -> Result<Vec<Value>> {
    response
        .get(field)
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| ProtocolError::Unexpected(mail_texts::proto_answer_without_field(field)))
}

fn is_in(entry: &Value, path: &str) -> bool {
    entry
        .pointer(&format!("/mailboxIds/{}", json_pointer(path)))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn json_pointer(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn check_not_updated(response: &Value, id: &str) -> Result<()> {
    if let Some(error) = response.pointer(&format!("/notUpdated/{id}")) {
        let kind = error
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or(mail_texts::proto_unknown());
        let reason = mail_texts::proto_not_changed(id, kind);
        // RFC 8620 §5.3: too many changes for now. That is no refusal.
        return Err(match kind {
            "rateLimit" => ProtocolError::Unreachable(reason),
            _ => ProtocolError::Unexpected(reason),
        });
    }
    Ok(())
}

fn to_keyword(flag: &Flag) -> String {
    match flag {
        Flag::Seen => "$seen".to_owned(),
        Flag::Flagged => "$flagged".to_owned(),
        Flag::Answered => "$answered".to_owned(),
        Flag::Forwarded => "$forwarded".to_owned(),
        Flag::Draft => "$draft".to_owned(),
        Flag::Deleted => "$deleted".to_owned(),
        Flag::Keyword(name) => name.to_lowercase(),
    }
}

fn from_keyword(word: &str) -> Flag {
    match word {
        "$seen" => Flag::Seen,
        "$flagged" => Flag::Flagged,
        "$answered" => Flag::Answered,
        "$forwarded" => Flag::Forwarded,
        "$draft" => Flag::Draft,
        "$deleted" => Flag::Deleted,
        other_keyword => Flag::Keyword(other_keyword.to_owned()),
    }
}

fn to_headers(entry: &Value) -> Option<Headers> {
    let id = entry.get("id")?.as_str()?.to_owned();

    let received_text = entry.get("receivedAt").and_then(Value::as_str);
    let timestamp_text = entry
        .get("sentAt")
        .and_then(Value::as_str)
        .or(received_text)
        .unwrap_or_default();

    let single_id = |field: &str| -> Option<String> {
        entry
            .get(field)
            .and_then(Value::as_array)
            .and_then(|list| list.first())
            .and_then(Value::as_str)
            .map(str::to_owned)
    };

    let addresses = |field: &str| -> Vec<Address> {
        entry
            .get(field)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|person| {
                Some(Address {
                    name: person
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned),
                    address: person.get("email")?.as_str()?.to_owned(),
                })
            })
            .collect()
    };

    Some(Headers {
        id,
        message_id: single_id("messageId"),
        in_reply_to: single_id("inReplyTo"),
        references: entry
            .get("references")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        subject: entry
            .get("subject")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        from_name: entry
            .pointer("/from/0/name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
        from: entry
            .pointer("/from/0/email")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        to: addresses("to"),
        cc: addresses("cc"),
        sent_at: timestamp::from_rfc3339(timestamp_text).unwrap_or(0),
        received_at: received_text.and_then(timestamp::from_rfc3339),
        auto_submitted: auto_submitted::keyword(entry.get(AUTO_SUBMITTED).and_then(Value::as_str)),
        size: entry.get("size").and_then(Value::as_u64).unwrap_or(0) as u32,
        flags: entry
            .get("keywords")
            .and_then(Value::as_object)
            .map(|words| words.keys().map(|word| from_keyword(word)).collect())
            .unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    type Script = Arc<dyn Fn(&str, &Value) -> Value + Send + Sync>;

    /// A JMAP server to poke at: answers every method call with whatever
    /// the script says, and records what was asked. No Stalwart needed,
    /// and the edge cases (`cannotCalculateChanges`, `hasMoreChanges`)
    /// can be triggered on purpose — which a real server rarely does.
    async fn fake_server(script: Script) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
        let http_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base_url = format!("http://{}", http_listener.local_addr().expect("address"));
        let transcript = Arc::new(Mutex::new(Vec::new()));
        let logging = transcript.clone();
        let api = base_url.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = http_listener.accept().await else {
                    return;
                };
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 4096];
                // Read the head, then as much body as Content-Length says.
                let (header_end, length) = loop {
                    let n = stream.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break (None, 0);
                    }
                    buffer.extend_from_slice(&chunk[..n]);
                    if let Some(index) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&buffer[..index]).to_lowercase();
                        let length = header
                            .lines()
                            .find_map(|z| z.strip_prefix("content-length:"))
                            .and_then(|w| w.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        break (Some(index + 4), length);
                    }
                };
                let Some(header_end) = header_end else {
                    continue;
                };
                while buffer.len() < header_end + length {
                    let n = stream.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buffer.extend_from_slice(&chunk[..n]);
                }

                let response = if buffer.starts_with(b"GET") {
                    json!({
                        "apiUrl": format!("{api}/api"),
                        "primaryAccounts": { "urn:ietf:params:jmap:mail": "konto1" }
                    })
                } else {
                    let body: Value =
                        serde_json::from_slice(&buffer[header_end..]).expect("JSON body");
                    let method = body.pointer("/methodCalls/0/0").and_then(Value::as_str);
                    let arguments = body.pointer("/methodCalls/0/1").cloned();
                    let (method, arguments) = (
                        method.unwrap_or_default().to_owned(),
                        arguments.unwrap_or_default(),
                    );
                    logging
                        .lock()
                        .unwrap()
                        .push((method.clone(), arguments.clone()));
                    let result = script(&method, &arguments);
                    let name = if result.get("type").is_some() {
                        "error".into()
                    } else {
                        method
                    };
                    json!({ "methodResponses": [[name, result, "0"]] })
                };
                let text = response.to_string();
                let _ = stream
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
                            text.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        (base_url, transcript)
    }

    fn email(id: &str, mailbox: &str) -> Value {
        json!({
            "id": id, "subject": format!("Betreff {id}"), "from": [{ "email": "a@b.example" }],
            "receivedAt": "2026-12-14T10:00:00Z", "size": 10,
            "keywords": { "$seen": true }, "mailboxIds": { mailbox: true }
        })
    }

    fn sync_state(state: &str) -> SyncState {
        SyncState {
            state: Some(state.into()),
            ..SyncState::default()
        }
    }

    /// Emails by id with their mailboxes; `Email/get` and `Email/set` work on
    /// them. The state is the number of changes so far.
    type Mailboxes = Arc<Mutex<(u32, HashMap<String, Vec<String>>)>>;

    fn trash_script(mails: Mailboxes, moves_in_between: Option<&'static str>) -> Script {
        let pending = Mutex::new(moves_in_between);
        Arc::new(move |method, arguments| {
            let mut mails = mails.lock().unwrap();
            if method == "Email/get" {
                let asked: Vec<&str> = arguments["ids"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                let list: Vec<Value> = asked
                    .iter()
                    .filter_map(|id| {
                        let boxes: serde_json::Map<_, _> = mails
                            .1
                            .get(*id)?
                            .iter()
                            .map(|mailbox| (mailbox.clone(), json!(true)))
                            .collect();
                        Some(json!({ "id": id, "mailboxIds": boxes }))
                    })
                    .collect();
                let not_found: Vec<&&str> = asked
                    .iter()
                    .filter(|id| !mails.1.contains_key(**id))
                    .collect();
                let answer = json!({
                    "state": mails.0.to_string(), "list": list, "notFound": not_found
                });
                // Another device is faster, right after the answer.
                if let Some(id) = pending.lock().unwrap().take() {
                    mails.1.insert(id.to_owned(), vec!["inbox".to_owned()]);
                    mails.0 += 1;
                }
                return answer;
            }
            assert_eq!(method, "Email/set");
            if arguments["ifInState"] != json!(mails.0.to_string()) {
                return json!({ "type": "stateMismatch" });
            }
            let mut refused = serde_json::Map::new();
            for id in arguments["destroy"].as_array().unwrap() {
                let id = id.as_str().unwrap();
                if id == "locked" {
                    refused.insert(id.to_owned(), json!({ "type": "forbidden" }));
                } else {
                    mails.1.remove(id);
                }
            }
            for (id, patch) in arguments["update"].as_object().unwrap() {
                assert_eq!(patch, &json!({ "mailboxIds/trash": null }));
                mails
                    .1
                    .get_mut(id)
                    .unwrap()
                    .retain(|mailbox| mailbox != "trash");
            }
            mails.0 += 1;
            json!({ "notDestroyed": refused })
        })
    }

    fn mailboxes(mails: &[(&str, &[&str])]) -> Mailboxes {
        let mails = mails
            .iter()
            .map(|(id, boxes)| {
                let boxes = boxes.iter().map(|mailbox| (*mailbox).to_owned()).collect();
                ((*id).to_owned(), boxes)
            })
            .collect();
        Arc::new(Mutex::new((1, mails)))
    }

    async fn empty(script: Script, ids: &[&str]) -> TrashDeletion {
        let (base_url, _) = fake_server(script).await;
        let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
        JmapBackend::new(base_url, "a".into(), "b".into())
            .delete_from_trash("trash", None, &ids)
            .await
            .expect("delete")
            .expect("JMAP has no epochs")
    }

    /// `destroy` would take the mail out of the project folder as well.
    #[tokio::test]
    async fn a_mail_that_also_lies_elsewhere_only_leaves_the_trash() {
        let mails = mailboxes(&[
            ("only", &["trash"]),
            ("both", &["trash", "project"]),
            ("locked", &["trash"]),
            ("restored", &["inbox"]),
        ]);
        let deletion = empty(
            trash_script(mails.clone(), None),
            &["only", "both", "locked", "restored", "vanished"],
        )
        .await;
        assert_eq!(deletion.gone, ["only", "both", "restored", "vanished"]);
        assert!(deletion.refused.expect("reason").contains("forbidden"));
        let mails = mails.lock().unwrap();
        assert!(!mails.1.contains_key("only"));
        assert_eq!(mails.1["both"], ["project"]);
        assert_eq!(mails.1["restored"], ["inbox"]);
    }

    #[tokio::test]
    async fn a_mail_taken_out_at_the_same_moment_is_not_destroyed() {
        let mails = mailboxes(&[("a", &["trash"]), ("b", &["trash"])]);
        let deletion = empty(trash_script(mails.clone(), Some("b")), &["a", "b"]).await;
        assert_eq!(deletion.gone, ["a", "b"]);
        let mails = mails.lock().unwrap();
        assert!(!mails.1.contains_key("a"));
        assert_eq!(mails.1["b"], ["inbox"]);
    }

    #[tokio::test]
    async fn delete_treats_already_gone_as_success_and_reports_everything_else() {
        let (base_url, transcript) = fake_server(Arc::new(|_, arguments| {
            match arguments.pointer("/destroy/0").and_then(Value::as_str) {
                Some("weg") => json!({ "notDestroyed": { "weg": { "type": "notFound" } } }),
                Some("gesperrt") => {
                    json!({ "notDestroyed": { "gesperrt": { "type": "forbidden" } } })
                }
                _ => json!({ "destroyed": ["da"] }),
            }
        }))
        .await;
        let backend = JmapBackend::new(base_url, "a".into(), "b".into());
        let place = |id: &str| Location {
            id: id.to_owned(),
            uidvalidity: None,
        };
        assert!(
            backend
                .delete_permanently("d", &place("da"))
                .await
                .expect("present")
        );
        assert!(
            backend
                .delete_permanently("d", &place("weg"))
                .await
                .expect("gone")
        );
        assert!(
            backend
                .delete_permanently("d", &place("gesperrt"))
                .await
                .is_err()
        );
        assert!(
            transcript
                .lock()
                .unwrap()
                .iter()
                .all(|(m, _)| m == "Email/set")
        );
    }

    #[tokio::test]
    async fn the_server_search_asks_with_text_as_typed_across_all_mailboxes() {
        let (base_url, transcript) = fake_server(Arc::new(|method, _| match method {
            "Email/query" => json!({ "ids": ["e1", "e2"] }),
            _ => json!({ "list": [
                // In two searched Mailboxes: two hits.
                {
                    "id": "e1", "subject": "Grüße",
                    "from": [{ "name": "Eva Klein", "email": "a@b.example" }],
                    "to": [{ "name": "Max Muster", "email": "m@b.example" }, { "name": null, "email": "e@b.example" }],
                    "cc": null,
                    "receivedAt": "2026-12-14T10:00:00Z", "size": 10, "keywords": {},
                    "mailboxIds": { "eingang": true, "archiv": true }
                },
                // Only in a Mailbox nobody asked about.
                email("e2", "fremd")
            ]}),
        }))
        .await;
        let backend = JmapBackend::new(base_url, "a".into(), "b".into());
        let result = backend
            .search(&["eingang".into(), "archiv".into()], "  Grüße Müller ", 25)
            .await
            .expect("search");

        let transcript = transcript.lock().unwrap();
        let (method, request) = &transcript[0];
        assert_eq!(method, "Email/query");
        // Input as typed (trimmed), no case folding, no `inMailbox`.
        assert_eq!(request["filter"], json!({ "text": "Grüße Müller" }));
        assert_eq!(request["limit"], json!(25));
        assert_eq!(request["sort"][0]["property"], json!("receivedAt"));
        let (method, request) = &transcript[1];
        assert_eq!(method, "Email/get");
        assert_eq!(request["ids"], json!(["e1", "e2"]));
        assert!(
            request["properties"]
                .as_array()
                .expect("properties")
                .contains(&json!("mailboxIds"))
        );

        let mut places: Vec<(String, String)> = result
            .hits
            .iter()
            .map(|hit| (hit.path.clone(), hit.headers.id.clone()))
            .collect();
        places.sort();
        assert_eq!(
            places,
            vec![
                ("archiv".to_owned(), "e1".to_owned()),
                ("eingang".to_owned(), "e1".to_owned())
            ]
        );
        let header = &result.hits[0].headers;
        assert_eq!(header.subject, "Grüße");
        assert_eq!(header.from_name.as_deref(), Some("Eva Klein"));
        assert_eq!(header.from, "a@b.example");
        let to: Vec<_> = header
            .to
            .iter()
            .map(|p| (p.name.as_deref(), p.address.as_str()))
            .collect();
        assert_eq!(
            to,
            [(Some("Max Muster"), "m@b.example"), (None, "e@b.example")]
        );
        assert_eq!(header.cc, []);
        for field in ["to", "cc"] {
            assert!(
                request["properties"]
                    .as_array()
                    .expect("list")
                    .contains(&json!(field))
            );
        }
        assert!(result.rejected.is_empty());
    }

    #[tokio::test]
    async fn an_empty_server_search_does_not_ask() {
        let (base_url, transcript) = fake_server(Arc::new(|_, _| json!({ "ids": [] }))).await;
        let backend = JmapBackend::new(base_url, "a".into(), "b".into());
        let result = backend
            .search(&["eingang".into()], "   ", 25)
            .await
            .expect("empty");
        assert!(result.hits.is_empty());
        assert!(transcript.lock().unwrap().is_empty());
        // No hit: no Email/get afterwards.
        let result = backend
            .search(&["eingang".into()], "nichts", 25)
            .await
            .expect("none");
        assert!(result.hits.is_empty());
        let methods: Vec<String> = transcript
            .lock()
            .unwrap()
            .iter()
            .map(|(m, _)| m.clone())
            .collect();
        assert_eq!(methods, vec!["Email/query"]);
    }

    #[tokio::test]
    async fn the_message_id_finds_exactly_its_message() {
        let (base_url, _) = fake_server(Arc::new(|method, _| match method {
            "Email/query" => json!({ "ids": ["e1", "e2"] }),
            _ => json!({ "list": [
                { "id": "e1", "messageId": ["entwurf.a.1@rustymail"] },
                { "id": "e2", "messageId": null }
            ]}),
        }))
        .await;
        let backend = JmapBackend::new(base_url, "a".into(), "b".into());
        let matches_found = backend
            .find_by_message_id("d", "entwurf.a.1@rustymail")
            .await
            .expect("search")
            .locations();
        assert_eq!(matches_found.len(), 1);
        assert_eq!(matches_found[0].id, "e1");
    }

    #[tokio::test]
    async fn without_state_no_changes_path_and_no_request() {
        let (base_url, transcript) = fake_server(Arc::new(|_, _| json!({}))).await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let result = backend
            .changes("m1", &SyncState::default(), &[])
            .await
            .expect("result");
        assert!(result.is_none());
        assert!(transcript.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn cannot_calculate_changes_means_full_sync() {
        let (base_url, _) = fake_server(Arc::new(|method, _| match method {
            "Email/changes" => json!({ "type": "cannotCalculateChanges" }),
            _ => json!({}),
        }))
        .await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let result = backend
            .changes("m1", &sync_state("s1"), &[])
            .await
            .expect("no error");
        assert!(result.is_none(), "must fall back to the full path");
    }

    #[tokio::test]
    async fn another_error_stays_an_error() {
        let (base_url, _) = fake_server(Arc::new(|_, _| json!({ "type": "serverFail" }))).await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        assert!(backend.changes("m1", &sync_state("s1"), &[]).await.is_err());
    }

    #[tokio::test]
    async fn no_change_costs_exactly_one_call() {
        let (base_url, transcript) = fake_server(Arc::new(|_, _| {
            json!({ "newState": "s1", "hasMoreChanges": false,
                    "created": [], "updated": [], "destroyed": [] })
        }))
        .await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let result = backend
            .changes("m1", &sync_state("s1"), &[])
            .await
            .expect("result")
            .expect("changes path");
        assert!(result.headers.is_empty() && result.removed.is_empty());
        assert_eq!(result.sync_state.state.as_deref(), Some("s1"));
        let calls: Vec<String> = transcript
            .lock()
            .unwrap()
            .iter()
            .map(|(m, _)| m.clone())
            .collect();
        assert_eq!(calls, vec!["Email/changes"]);
    }

    #[tokio::test]
    async fn changes_over_several_rounds_sorted_by_folder() {
        let (base_url, transcript) = fake_server(Arc::new(|method, arguments| {
            match (method, arguments.get("sinceState").and_then(Value::as_str)) {
                ("Email/changes", Some("s1")) => json!({
                    "newState": "s2", "hasMoreChanges": true,
                    "created": ["neu"], "updated": [], "destroyed": ["weg"]
                }),
                ("Email/changes", Some("s2")) => json!({
                    "newState": "s3", "hasMoreChanges": false,
                    "created": [], "updated": ["gelesen", "verschoben", "verschwunden"],
                    "destroyed": []
                }),
                ("Email/get", _) => json!({
                    "state": "s3",
                    "list": [email("neu", "m1"), email("gelesen", "m1"), email("verschoben", "m2")],
                    "notFound": ["verschwunden"]
                }),
                _ => json!({ "type": "unknownMethod" }),
            }
        }))
        .await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let result = backend
            .changes("m1", &sync_state("s1"), &[])
            .await
            .expect("result")
            .expect("changes path");

        let mut in_folder: Vec<_> = result.headers.iter().map(|k| k.id.as_str()).collect();
        in_folder.sort();
        assert_eq!(in_folder, vec!["gelesen", "neu"]);
        assert!(result.headers.iter().all(|k| k.flags.contains(&Flag::Seen)));
        let mut removed = result.removed.clone();
        removed.sort();
        assert_eq!(removed, vec!["verschoben", "verschwunden", "weg"]);
        assert_eq!(result.sync_state.state.as_deref(), Some("s3"));

        // Email/get asks only for the changed ones — and for `mailboxIds`.
        let transcript = transcript.lock().unwrap();
        let (_, get) = transcript
            .iter()
            .find(|(m, _)| m == "Email/get")
            .expect("Email/get");
        assert_eq!(get["ids"].as_array().map(Vec::len), Some(4));
        assert!(
            get["properties"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p == "mailboxIds")
        );
    }

    /// 1200 new mails, and a server that hands out what it was asked for.
    #[tokio::test]
    async fn a_big_block_comes_in_batches_and_none_is_left_out() {
        let (base_url, _) = fake_server(Arc::new(|method, arguments| match method {
            "Email/changes" => {
                let since: usize = arguments["sinceState"].as_str().unwrap().parse().unwrap();
                let most = arguments["maxChanges"].as_u64().unwrap() as usize;
                let until = (since + most.min(300)).min(1200);
                let created: Vec<String> = (since..until).map(|n| format!("e{n}")).collect();
                json!({ "newState": until.to_string(), "hasMoreChanges": until < 1200,
                        "created": created, "updated": [], "destroyed": [] })
            }
            _ => {
                let ids = arguments["ids"].as_array().unwrap();
                let list: Vec<Value> = ids
                    .iter()
                    .map(|id| email(id.as_str().unwrap(), "m1"))
                    .collect();
                json!({ "state": "1200", "list": list, "notFound": [] })
            }
        }))
        .await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let mut state = sync_state("0");
        let mut sizes = Vec::new();
        let mut arrived = HashSet::new();
        loop {
            let changes = backend.changes("m1", &state, &[]).await;
            let changes = changes.expect("result").expect("changes path");
            sizes.push(changes.headers.len());
            arrived.extend(changes.headers.into_iter().map(|header| header.id));
            state = changes.sync_state;
            if !changes.more {
                break;
            }
        }
        assert_eq!(sizes, [500, 500, 200]);
        assert_eq!(arrived.len(), 1200);
    }

    /// Asking on from the same state would never end.
    #[tokio::test]
    async fn a_server_that_does_not_get_further_means_full_sync() {
        let (base_url, _) = fake_server(Arc::new(|_, _| {
            json!({ "newState": "s1", "hasMoreChanges": true,
                    "created": [], "updated": [], "destroyed": [] })
        }))
        .await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let changes = backend.changes("m1", &sync_state("s1"), &[]).await;
        assert!(changes.expect("no error").is_none());
    }

    #[tokio::test]
    async fn unread_numbers_of_the_asked_mailboxes() {
        let (base_url, transcript) = fake_server(Arc::new(|method, _| match method {
            "Mailbox/get" => json!({ "list": [
                { "id": "m1", "unreadEmails": 65 }, { "id": "m2", "unreadEmails": 0 }
            ], "notFound": ["m3"] }),
            _ => json!({ "type": "unknownMethod" }),
        }))
        .await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let paths = ["m1", "m2", "m3"].map(String::from);
        let unread = backend.unread(&paths).await.expect("numbers");
        let expected = [("m1".to_owned(), 65), ("m2".to_owned(), 0)];
        assert_eq!(unread, HashMap::from(expected));
        let transcript = transcript.lock().unwrap();
        assert_eq!(transcript[0].1["ids"], json!(["m1", "m2", "m3"]));
    }

    /// Nothing the server fails to say may count as "nothing there": the core
    /// would clear the folder on the device or move on past a mail (#2006).
    #[tokio::test]
    async fn an_error_or_an_incomplete_answer_is_never_an_empty_folder() {
        type Answer = fn(&str) -> Value;
        let answers: [(&str, Answer); 4] = [
            ("no ids", |_| json!({ "total": 0 })),
            (
                "counted but not named",
                |_| json!({ "ids": [], "total": 3 }),
            ),
            ("no list", |method| match method {
                "Email/query" => json!({ "ids": ["e1"], "total": 1 }),
                _ => json!({ "state": "s2" }),
            }),
            ("one passed over", |method| match method {
                "Email/query" => json!({ "ids": ["e1", "e2"], "total": 2 }),
                _ => json!({ "state": "s2", "list": [email("e1", "m1")] }),
            }),
        ];
        for (name, answer) in answers {
            let (base_url, _) = fake_server(Arc::new(move |method, arguments| {
                match (method, arguments["ids"].as_array().map(Vec::len)) {
                    ("Email/get", Some(0)) => json!({ "state": "s1", "list": [] }),
                    _ => answer(method),
                }
            }))
            .await;
            let backend = JmapBackend::new(base_url, "u".into(), "p".into());
            let page = backend.headers("m1", None, 50).await;
            assert!(page.is_err(), "{name}: {page:?}");
        }

        let (base_url, _) = fake_server(Arc::new(|method, _| match method {
            "Email/changes" => json!({
                "newState": "s2", "hasMoreChanges": false,
                "created": ["e1", "e2"], "updated": [], "destroyed": []
            }),
            "Email/get" => json!({ "state": "s2", "list": [email("e1", "m1")] }),
            _ => json!({ "type": "unknownMethod" }),
        }))
        .await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let changes = backend.changes("m1", &sync_state("s1"), &[]).await;
        assert!(changes.is_err(), "{changes:?}");
    }

    #[tokio::test]
    async fn the_first_page_brings_the_state() {
        let (base_url, transcript) = fake_server(Arc::new(|method, _| match method {
            "Email/query" => json!({ "ids": ["e1"], "total": 1 }),
            "Email/get" => json!({ "state": "s9", "list": [email("e1", "m1")] }),
            _ => json!({ "type": "unknownMethod" }),
        }))
        .await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let page = backend.headers("m1", None, 50).await.expect("page");
        assert_eq!(page.sync_state.and_then(|s| s.state).as_deref(), Some("s9"));

        // The state comes BEFORE the query — otherwise whatever arrives in
        // between would be lost.
        let order: Vec<String> = transcript
            .lock()
            .unwrap()
            .iter()
            .map(|(m, _)| m.clone())
            .collect();
        assert_eq!(order, vec!["Email/get", "Email/query", "Email/get"]);

        let further = backend.headers("m1", Some("1"), 50).await.expect("page 2");
        assert!(
            further.sync_state.is_none(),
            "only the first page carries a state"
        );
    }

    /// A server that hands out at most three ids per request.
    async fn stingy_server(unstable: bool) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
        fake_server(Arc::new(move |method, arguments| match method {
            "Email/query" => {
                let start_at = arguments["position"].as_u64().unwrap();
                let ids: Vec<String> = (start_at..8).take(3).map(|n| format!("e{n}")).collect();
                let sync_state = if unstable {
                    format!("q{start_at}")
                } else {
                    "q".into()
                };
                json!({ "ids": ids, "queryState": sync_state })
            }
            _ => {
                let ids = arguments["ids"].as_array().unwrap();
                let list: Vec<Value> = ids
                    .iter()
                    .map(|id| email(id.as_str().unwrap(), "m1"))
                    .collect();
                json!({ "list": list })
            }
        }))
        .await
    }

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    async fn fetch_backfill(
        base_url: String,
        known: &[&str],
        refetch: &[&str],
    ) -> (Vec<String>, bool) {
        let batch = JmapBackend::new(base_url, "u".into(), "p".into())
            .backfill("m1", &set(known), &set(refetch), 2)
            .await
            .expect("backfill");
        let ids = batch.headers.into_iter().map(|header| header.id);
        (ids.collect(), batch.complete)
    }

    #[tokio::test]
    async fn backfill_fetches_the_newest_missing() {
        let (base_url, transcript) = stingy_server(false).await;
        // e0 is new since the sync and belongs to it; e2 is a gap.
        let (ids, complete) = fetch_backfill(base_url.clone(), &["e1", "e3"], &[]).await;
        assert_eq!((ids, complete), (vec!["e2".into(), "e4".into()], false));
        // Asked no further than needed.
        let requests = transcript.lock().unwrap().len();
        assert_eq!(requests, 3, "two Email/query and one Email/get");

        let (ids, complete) =
            fetch_backfill(base_url.clone(), &["e1", "e2", "e3", "e4", "e5"], &[]).await;
        assert_eq!((ids, complete), (vec!["e6".into(), "e7".into()], true));
        let (ids, _) = fetch_backfill(base_url, &["e1", "e2"], &["e2"]).await;
        assert_eq!(ids, ["e2", "e3"]);
    }

    #[tokio::test]
    async fn a_folder_in_motion_does_not_count_as_complete() {
        let (base_url, _) = stingy_server(true).await;
        let (ids, complete) = fetch_backfill(base_url, &["e1", "e2", "e3", "e4", "e5"], &[]).await;
        assert_eq!((ids, complete), (vec!["e6".into(), "e7".into()], false));
    }

    #[tokio::test]
    async fn the_structure_is_fetched_without_the_mails() {
        let (base_url, transcript) = fake_server(Arc::new(|_, _| {
            json!({ "list": [
                { "id": "a", "bodyStructure": { "type": "multipart/mixed", "subParts": [
                    { "type": "text/plain" },
                    { "type": "application/pdf", "name": "a.pdf", "disposition": "attachment" }
                ] } },
                { "id": "b", "bodyStructure": { "type": "text/plain" } }
            ], "notFound": ["c"] })
        }))
        .await;
        let ids = ["a", "b", "c"].map(str::to_owned);
        let findings = JmapBackend::new(base_url, "u".into(), "p".into())
            .has_attachments("m1", &ids)
            .await
            .expect("findings");
        assert_eq!(findings, [("a".to_owned(), true), ("b".to_owned(), false)]);
        let (method, request) = transcript.lock().unwrap()[0].clone();
        assert_eq!(method, "Email/get");
        assert_eq!(request["properties"], json!(["id", "bodyStructure"]));
        assert_eq!(request["ids"], json!(["a", "b", "c"]));
    }

    /// A server with a push stream: `/.well-known/jmap` names an
    /// `eventSourceUrl`, and whatever the test puts into the channel goes
    /// verbatim into the open stream. If the channel drops, the server hangs up.
    async fn fake_push_server() -> (
        String,
        tokio::sync::mpsc::UnboundedSender<&'static str>,
        Arc<Mutex<Vec<String>>>,
    ) {
        let http_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base_url = format!("http://{}", http_listener.local_addr().expect("address"));
        let (sender, recipients) = tokio::sync::mpsc::unbounded_channel::<&'static str>();
        let recipients = Arc::new(tokio::sync::Mutex::new(recipients));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let transcript = requests.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = http_listener.accept().await else {
                    return;
                };
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 4096];
                while !buffer.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buffer.extend_from_slice(&chunk[..n]);
                }
                let line = String::from_utf8_lossy(&buffer)
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                transcript.lock().unwrap().push(line.clone());
                if line.contains("/.well-known/jmap") {
                    let text = json!({
                        "apiUrl": "/api",
                        "eventSourceUrl": "/ereignisse?types={types}&closeafter={closeafter}&ping={ping}",
                        "primaryAccounts": { "urn:ietf:params:jmap:mail": "konto1" }
                    })
                    .to_string();
                    let _ = stream
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                                 Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
                                text.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                    continue;
                }
                let recipients = recipients.clone();
                tokio::spawn(async move {
                    let _ = stream
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                              Connection: close\r\n\r\n",
                        )
                        .await;
                    let mut recipients = recipients.lock().await;
                    while let Some(part) = recipients.recv().await {
                        if stream.write_all(part.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                });
            }
        });
        (base_url, sender, requests)
    }

    #[tokio::test]
    async fn push_rings_on_state_change_and_not_on_ping() {
        let (base_url, stream, requests) = fake_push_server().await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let mut notifier = backend
            .notifier("egal")
            .await
            .expect("notifier")
            .expect("server supports push");

        stream
            .send("event: ping\ndata: {\"interval\":30}\n\n")
            .unwrap();
        let notice = notifier
            .wait(std::time::Duration::from_millis(300))
            .await
            .expect("wait");
        assert_eq!(notice, Notice::Quiet, "a ping is not a change");

        // Two changes in one chunk, one of them with CRLF: rings
        // once, not twice.
        stream
            .send(
                "event: state\ndata: {\"@type\":\"StateChange\",\"changed\":{\"konto1\":{\"Email\":\"s2\"}}}\n\n\
                 event: state\r\ndata: {\"@type\":\"StateChange\"}\r\n\r\n",
            )
            .unwrap();
        let start = std::time::Instant::now();
        let notice = notifier
            .wait(std::time::Duration::from_secs(5))
            .await
            .expect("wait");
        assert_eq!(notice, Notice::Changed);
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
        let notice = notifier
            .wait(std::time::Duration::from_millis(200))
            .await
            .expect("wait");
        assert_eq!(notice, Notice::Quiet, "both changes in one ring");

        let events = requests
            .lock()
            .unwrap()
            .iter()
            .find(|z| z.contains("/ereignisse"))
            .cloned()
            .expect("push stream requested");
        assert!(
            events.contains("types=Email,Mailbox&closeafter=no&ping=30"),
            "{events}"
        );
    }

    #[tokio::test]
    async fn an_ended_push_stream_is_a_connection_error() {
        let (base_url, stream, _) = fake_push_server().await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let mut notifier = backend.notifier("egal").await.unwrap().unwrap();
        drop(stream);
        let error = notifier
            .wait(std::time::Duration::from_secs(5))
            .await
            .expect_err("end of stream");
        assert!(matches!(error, ProtocolError::Unreachable(_)), "{error:?}");
    }

    /// A server that keeps push subscriptions like Stalwart 1.2.4 does.
    fn push_script() -> (Script, Arc<Mutex<Vec<Value>>>) {
        let kept: Arc<Mutex<Vec<Value>>> = Arc::default();
        let store = kept.clone();
        let next = std::sync::atomic::AtomicU32::new(1);
        let script: Script = Arc::new(move |method, arguments| {
            // RFC 8620 §7.2: no accountId on these two methods.
            if arguments.get("accountId").is_some() {
                return json!({ "type": "invalidArguments" });
            }
            let mut kept = store.lock().unwrap();
            if method == "PushSubscription/get" {
                return json!({ "list": *kept, "notFound": [] });
            }
            let mut response = json!({});
            for id in arguments["destroy"].as_array().into_iter().flatten() {
                kept.retain(|entry| &entry["id"] != id);
            }
            for (name, new) in arguments["create"].as_object().into_iter().flatten() {
                if !new["url"].as_str().unwrap().starts_with("https://") {
                    response["notCreated"][name] = json!({
                        "type": "invalidProperties", "description": "URL scheme is not permitted"
                    });
                    continue;
                }
                let id = format!(
                    "s{}",
                    next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                );
                let mut entry = new.clone();
                entry["id"] = json!(id);
                entry["expires"] = json!("day 7");
                kept.push(entry);
                response["created"][name] = json!({ "id": id, "keys": null });
            }
            for (id, change) in arguments["update"].as_object().into_iter().flatten() {
                let Some(entry) = kept.iter_mut().find(|entry| entry["id"] == json!(id)) else {
                    response["notUpdated"][id] = json!({ "type": "notFound" });
                    continue;
                };
                if change.get("verificationCode") == Some(&json!("wrong")) {
                    response["notUpdated"][id] = json!({ "type": "invalidProperties" });
                    continue;
                }
                for (field, value) in change.as_object().unwrap() {
                    entry[field] = value.clone();
                }
                if change.get("expires") == Some(&Value::Null) {
                    entry["expires"] = json!("day 14");
                }
            }
            response
        });
        (script, kept)
    }

    fn target(url: &str) -> PushTarget {
        PushTarget {
            url: url.into(),
            p256dh: "cHVibGlj".into(),
            auth: "c2hhcmVk".into(),
        }
    }

    #[test]
    fn push_keys_are_padded() {
        // 65 bytes and 16 bytes, the sizes of p256dh and auth.
        for (key, expected) in [
            ("A".repeat(87), format!("{}=", "A".repeat(87))),
            ("A".repeat(22), format!("{}==", "A".repeat(22))),
            (
                format!("{}==", "A".repeat(22)),
                format!("{}==", "A".repeat(22)),
            ),
            ("AAAA".to_owned(), "AAAA".to_owned()),
        ] {
            assert_eq!(padded(&key), expected);
        }
    }

    #[tokio::test]
    async fn a_push_subscription_from_beginning_to_end() {
        let (script, kept) = push_script();
        let (address, _) = fake_server(script).await;
        let backend = JmapBackend::new(address, "b".into(), "x".into());
        let push = backend.push_subscriptions().expect("JMAP has push");
        // Another device of the same person, which nobody here may touch.
        kept.lock().unwrap().push(json!({
            "id": "tablet", "deviceClientId": "tablet", "verificationCode": "y"
        }));

        push.subscribe("phone", &target("https://push.example/a"))
            .await
            .expect("subscribe");
        let entry = kept.lock().unwrap()[1].clone();
        assert_eq!(entry["types"], json!(["EmailDelivery"]));
        assert_eq!(
            entry["keys"],
            json!({ "p256dh": "cHVibGlj", "auth": "c2hhcmVk" })
        );
        assert!(!push.renew("phone").await.expect("renew"), "not confirmed");

        assert!(push.confirm("s1", "wrong").await.is_err());
        assert!(push.confirm("s1", "right").await.expect("confirm"));
        assert!(!push.confirm("s0", "right").await.expect("replaced"));
        assert!(push.renew("phone").await.expect("renew"));
        assert_eq!(kept.lock().unwrap()[1]["expires"], "day 14");

        // A new address replaces the old one instead of ringing twice.
        push.subscribe("phone", &target("https://push.example/b"))
            .await
            .expect("again");
        let urls: Vec<Value> = kept
            .lock()
            .unwrap()
            .iter()
            .filter(|entry| entry["deviceClientId"] == "phone")
            .map(|entry| entry["url"].clone())
            .collect();
        assert_eq!(urls, ["https://push.example/b"]);

        push.unsubscribe("phone").await.expect("unsubscribe");
        push.unsubscribe("phone")
            .await
            .expect("nothing left is fine");
        let left = kept.lock().unwrap().clone();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0]["id"], "tablet");
    }

    /// Stalwart takes only https and no private addresses; the reason has to
    /// arrive.
    #[tokio::test]
    async fn a_refused_push_address_says_why() {
        let (script, _) = push_script();
        let (address, _) = fake_server(script).await;
        let backend = JmapBackend::new(address, "b".into(), "x".into());
        let refused = backend
            .push_subscriptions()
            .unwrap()
            .subscribe("phone", &target("http://push.example/a"))
            .await
            .expect_err("refused");
        assert!(
            refused.to_string().contains("URL scheme is not permitted"),
            "{refused}"
        );
    }

    #[tokio::test]
    async fn no_event_source_no_notifier() {
        let (base_url, _) = fake_server(Arc::new(|_, _| json!({}))).await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        assert!(backend.notifier("egal").await.expect("no error").is_none());
    }

    /// The folder tree: `Mailbox/get` asks for `parentId`, and the folder
    /// carries it as `parent` — `null` on the top level.
    #[tokio::test]
    async fn a_folder_below_another_names_it_as_parent() {
        let allowed = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (base_url, transcript) = fake_server({
            let allowed = allowed.clone();
            Arc::new(move |_, _| {
                if allowed.load(std::sync::atomic::Ordering::SeqCst) {
                    json!({ "created": { NEW: { "id": "m9" } } })
                } else {
                    json!({ "notCreated": { NEW: { "type": "forbidden" } } })
                }
            })
        })
        .await;
        let backend = JmapBackend::new(base_url, "a".into(), "b".into());
        let archive = Folder {
            path: "m7".into(),
            name: "Archiv".into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: Some("archive".into()),
            uidvalidity: None,
            highestmodseq: None,
        };
        backend
            .create_folder_below(&archive, "2024")
            .await
            .expect("create");
        {
            let transcript = transcript.lock().unwrap();
            let (method, request) = &transcript[0];
            assert_eq!(method, "Mailbox/set");
            let new = &request["create"][NEW];
            assert_eq!(new["name"], "2024");
            assert_eq!(new["parentId"], "m7");
        }
        allowed.store(false, std::sync::atomic::Ordering::SeqCst);
        let refused = backend.create_folder_below(&archive, "2024").await;
        assert!(
            matches!(refused, Err(ProtocolError::Unexpected(_))),
            "{refused:?}"
        );
    }

    #[tokio::test]
    async fn folders_carry_the_parent_id() {
        let (base_url, transcript) = fake_server(Arc::new(|_, _| {
            json!({ "list": [
                { "id": "m1", "name": "Posteingang", "parentId": null, "role": "inbox",
                  "totalEmails": 3, "unreadEmails": 1 },
                { "id": "m7", "name": "Archiv", "parentId": null, "role": "archive",
                  "totalEmails": 0, "unreadEmails": 0 },
                { "id": "m9", "name": "2025", "parentId": "m7", "role": null,
                  "totalEmails": 0, "unreadEmails": 0 },
                { "id": "m11", "name": "Q1", "parentId": "m9",
                  "totalEmails": 0, "unreadEmails": 0 }
            ]})
        }))
        .await;
        let backend = JmapBackend::new(base_url, "a".into(), "b".into());
        let folders = backend.folders().await.expect("folders");

        let parents: Vec<(&str, Option<&str>)> = folders
            .iter()
            .map(|folder| (folder.path.as_str(), folder.parent.as_deref()))
            .collect();
        assert_eq!(
            parents,
            [
                ("m1", None),
                ("m7", None),
                ("m9", Some("m7")),
                ("m11", Some("m9"))
            ]
        );
        let transcript = transcript.lock().unwrap();
        let (method, request) = &transcript[0];
        assert_eq!(method, "Mailbox/get");
        assert!(
            request["properties"]
                .as_array()
                .expect("properties")
                .contains(&json!("parentId"))
        );
    }

    #[test]
    fn the_headers_say_when_it_arrived_and_whether_a_program_sent_it() {
        let read = |auto_submitted: Value, received: Value| {
            let headers = to_headers(&json!({
                "id": "e1",
                "sentAt": "2026-12-14T10:00:00Z",
                "receivedAt": received,
                "header:Auto-Submitted:asText": auto_submitted,
            }))
            .expect("headers");
            assert_eq!(headers.sent_at, 1_797_242_400_000);
            (headers.received_at, headers.auto_submitted)
        };
        let received = || json!("2026-12-15T10:30:00Z");
        assert_eq!(
            read(json!("Auto-Replied (vacation)"), received()),
            (Some(1_797_330_600_000), "auto-replied".to_owned())
        );
        assert_eq!(
            read(Value::Null, received()),
            (Some(1_797_330_600_000), "no".to_owned())
        );
        // Not guessed from `sentAt`.
        assert_eq!(read(Value::Null, Value::Null), (None, "no".to_owned()));
        assert!(HEADER_PROPERTIES.contains(&"header:Auto-Submitted:asText"));
    }
}
