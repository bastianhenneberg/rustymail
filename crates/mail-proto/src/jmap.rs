//! JMAP (RFC 8620/8621) — die zweite Erfüllung desselben Vertrags.
//!
//! Von Hand gesprochen statt über `jmap-client`: Dessen Vorgabe zieht
//! `aws-lc-rs` als Krypto-Anbieter, und rustls hätte damit zwei zur Auswahl.
//! Was ein Mail-Client braucht, sind ausserdem vier Methodenaufrufe —
//! `Mailbox/get`, `Email/query`, `Email/get`, `Email/set` — und die sind in
//! JSON überschaubarer als eine fremde API.
//!
//! **Die drei Stellen, an denen JMAP nicht „IMAP mit JSON" ist:**
//!
//! 1. **Keine UIDs.** `Email/id` ist eine Zeichenkette und gilt über Ordner
//!    hinweg. Deshalb heisst die Kennung im Vertrag `kennung: String` und
//!    nicht `uid: u32` — eine für JMAP erfundene Zahl wäre eine Lüge, die
//!    beim zweiten Abgleich auffliegt.
//! 2. **Ordner sind Zugehörigkeiten.** Eine Nachricht kann in mehreren
//!    `mailboxIds` liegen. „Verschieben" heisst hier: die Menge ersetzen.
//! 3. **Der Server kennt Gespräche selbst** (`threadId`). Die eigene
//!    Zusammenfassung über References bleibt trotzdem — für IMAP, und damit
//!    beide Seiten zum selben Ergebnis kommen.

use std::collections::HashSet;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::attachment;
use crate::timestamp;
use crate::{
    AccountBackend, Address, Backfill, Changes, Flag, Folder, Headers, IdList, Location, Lookup,
    Notice, Notifier, Page, ProtocolError, RawLookup, Result, ServerHit, ServerSearch, SyncState,
    missing_ids,
};

/// Was aus dem Sitzungsdokument gebraucht wird.
#[derive(Debug, Clone)]
struct ServerSession {
    api_url: String,
    download_template: String,
    upload_template: String,
    account_id: String,
    /// Ob der Server Senden über JMAP anbietet. Nicht jeder tut es —
    /// manche lesen nur und erwarten SMTP für den Versand.
    can_send: bool,
    /// `eventSourceUrl` (RFC 8620 §7.3): die Vorlage für den Push-Strom.
    /// Ohne sie bleibt nur der Takt.
    event_source_template: Option<String>,
}

/// Was eine Zeile der Gesprächsliste von einer Email braucht.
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
];

/// Höchstens so viele Runden `Email/changes` (je bis zu 500 Änderungen) —
/// danach ist der volle Abgleich billiger als das Nachlaufen.
const MAX_CHANGES_ROUNDS: usize = 4;

/// Mehr geänderte Emails als das holt der Änderungsweg nicht einzeln: Viele
/// Server begrenzen `Email/get` (`maxObjectsInGet`, oft 500).
const MAX_CHANGES: usize = 500;

/// So viele Emails je `Email/get`: Das muss jeder Server können (RFC 8620,
/// Abschnitt 2, empfiehlt mindestens 500 für `maxObjectsInGet`).
const PER_REQUEST: usize = 500;

/// So oft fängt `kennungen` von vorn an, wenn die Mail, an der es
/// weiterblättert, gerade verschwindet.
const IDS_ATTEMPTS: usize = 5;

const READ_CAPABILITIES: &[&str] = &["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"];
const SEND_CAPABILITIES: &[&str] = &[
    "urn:ietf:params:jmap:core",
    "urn:ietf:params:jmap:mail",
    "urn:ietf:params:jmap:submission",
];

/// So viele der neuesten Nachrichten sieht `nach_message_id` an.
const MAX_MESSAGE_ID_SCAN: usize = 200;

pub struct JmapBackend {
    /// Grundadresse des Servers, z. B. `https://mail.beispiel.de`.
    base_url: String,
    username: String,
    secret: String,
    /// Scheitert der Bau (TLS nicht einrichtbar), meldet das der erste
    /// Aufruf — `neu` bleibt unfehlbar wie bei IMAP.
    client: std::result::Result<reqwest::Client, String>,
    session: tokio::sync::OnceCell<ServerSession>,
}

impl JmapBackend {
    pub fn new(base_url: String, username: String, secret: String) -> Self {
        // Muss VOR dem Bau des HTTP-Klienten passieren: reqwest greift beim
        // ersten Aufruf auf den Anbieter des Prozesses zu.
        crate::tls::ensure_crypto_provider();
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            username,
            secret,
            client: crate::tls::http_client(
                crate::tls::Trust::Platform,
                reqwest::Client::builder(),
            ),
            session: tokio::sync::OnceCell::new(),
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
                let response = self
                    .client()?
                    .get(&address)
                    .basic_auth(&self.username, Some(&self.secret))
                    .send()
                    .await
                    .map_err(|error| {
                        ProtocolError::Unreachable(format!(
                            "{address}: {}",
                            crate::tls::with_causes(&error)
                        ))
                    })?;

                if response.status() == reqwest::StatusCode::UNAUTHORIZED {
                    return Err(ProtocolError::LoginRejected(
                        "JMAP-Sitzung abgelehnt".to_owned(),
                    ));
                }

                let document: Value = response.json().await.map_err(|error| {
                    ProtocolError::Unexpected(format!("Sitzungsdokument: {error}"))
                })?;

                // Das Konto für Mail steht in `primaryAccounts` — NICHT
                // einfach das erste aus `accounts`: Dort stehen auch geteilte
                // Postfächer und Kalender-Konten.
                let account_id = document
                    .pointer("/primaryAccounts/urn:ietf:params:jmap:mail")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        ProtocolError::Unexpected("kein Mail-Konto im Sitzungsdokument".to_owned())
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

                Ok(ServerSession {
                    api_url,
                    download_template,
                    upload_template,
                    account_id,
                    can_send,
                    event_source_template,
                })
            })
            .await
    }

    /// Die Adressen im Sitzungsdokument dürfen relativ sein.
    fn complete_url(&self, address: &str) -> String {
        if address.starts_with("http://") || address.starts_with("https://") {
            address.to_owned()
        } else {
            format!("{}{}", self.base_url, address)
        }
    }

    /// Ein Methodenaufruf, eine Antwort.
    async fn call(&self, method: &str, arguments: Value) -> Result<Value> {
        self.call_with(READ_CAPABILITIES, method, arguments).await
    }

    /// Wie `aufrufen`, mit eigener Liste der benutzten Fähigkeiten. Die
    /// Senden-Fähigkeit steht nicht in jedem Aufruf: Ein Server, der sie
    /// nicht kennt, lehnt sonst auch das Lesen ab.
    async fn call_with(&self, using: &[&str], method: &str, arguments: Value) -> Result<Value> {
        let session = self.session().await?;

        let body = json!({
            "using": using,
            "methodCalls": [[method, arguments, "0"]]
        });

        let response = self
            .client()?
            .post(&session.api_url)
            .basic_auth(&self.username, Some(&self.secret))
            .json(&body)
            .send()
            .await
            .map_err(|error| ProtocolError::Unreachable(crate::tls::with_causes(&error)))?;

        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ProtocolError::LoginRejected(
                "JMAP-Aufruf abgelehnt".to_owned(),
            ));
        }

        let document: Value = response
            .json()
            .await
            .map_err(|error| ProtocolError::Unexpected(error.to_string()))?;

        let first = document
            .pointer("/methodResponses/0")
            .ok_or_else(|| ProtocolError::Unexpected(format!("keine Antwort auf {method}")))?;

        // Ein Fehler kommt als eigene „Methode" zurück, nicht als
        // HTTP-Status. Wer nur den Status prüft, hält eine Fehlermeldung für
        // ein Ergebnis und arbeitet mit einer leeren Liste weiter.
        let name = first.get(0).and_then(Value::as_str).unwrap_or_default();
        if name == "error" {
            let kind = first
                .pointer("/1/type")
                .and_then(Value::as_str)
                .unwrap_or("unbekannt");
            return Err(ProtocolError::Unexpected(format!("{method}: {kind}")));
        }

        first
            .get(1)
            .cloned()
            .ok_or_else(|| ProtocolError::Unexpected(format!("leere Antwort auf {method}")))
    }

    async fn account_id(&self) -> Result<String> {
        Ok(self.session().await?.account_id.clone())
    }

    /// Lädt eine Rohfassung hoch und gibt die Blob-Kennung zurück.
    async fn upload(&self, raw: &[u8]) -> Result<String> {
        let session = self.session().await?;
        if session.upload_template.is_empty() {
            return Err(ProtocolError::Unexpected(
                "Server nennt keine Adresse zum Hochladen".to_owned(),
            ));
        }
        let address = session
            .upload_template
            .replace("{accountId}", &session.account_id);
        let response = self
            .client()?
            .post(&address)
            .basic_auth(&self.username, Some(&self.secret))
            .header(reqwest::header::CONTENT_TYPE, "message/rfc822")
            .body(raw.to_vec())
            .send()
            .await
            .map_err(|error| ProtocolError::Unreachable(crate::tls::with_causes(&error)))?;
        if !response.status().is_success() {
            return Err(ProtocolError::Unexpected(format!(
                "Hochladen abgelehnt: {}",
                response.status()
            )));
        }
        let document: Value = response
            .json()
            .await
            .map_err(|error| ProtocolError::Unexpected(error.to_string()))?;
        document
            .get("blobId")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| ProtocolError::Unexpected("Hochladen ohne blobId".to_owned()))
    }

    /// Legt eine hochgeladene Nachricht in einen Ordner und gibt ihre
    /// Kennung zurück.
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
                    "emails": { "neu": {
                        "blobId": blob,
                        "mailboxIds": { folders: true },
                        "keywords": words,
                        // Das Datum MUSS mit, aus demselben Grund wie bei IMAP
                        // APPEND: sonst trägt die Kopie den Zeitpunkt des
                        // Einlegens.
                        "receivedAt": timestamp::to_rfc3339(received_at),
                    }}
                }),
            )
            .await?;
        if let Some(error) = response.pointer("/notCreated/neu") {
            return Err(ProtocolError::Unexpected(format!(
                "Email/import abgelehnt: {}",
                error
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("unbekannt")
            )));
        }
        response
            .pointer("/created/neu/id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| ProtocolError::Unexpected("Email/import ohne Kennung".to_owned()))
    }

    /// Der `state` der Email-Objekte, ohne eine einzige zu holen.
    async fn email_state(&self, account: &str) -> Result<Option<String>> {
        let empty = self
            .call("Email/get", json!({ "accountId": account, "ids": [] }))
            .await?;
        Ok(empty
            .get("state")
            .and_then(Value::as_str)
            .map(str::to_owned))
    }

    /// Alle angelegten oder geänderten Emails des Kontos seit `zustand`.
    /// `None`: Der Server reicht nicht so weit zurück, oder es ist so viel,
    /// dass ganz durchzublättern billiger ist.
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
                .ok_or_else(|| ProtocolError::Unexpected("Email/changes ohne newState".into()))?
                .to_owned();
            if response.get("hasMoreChanges").and_then(Value::as_bool) != Some(true) {
                ids.sort();
                ids.dedup();
                return Ok(Some(Changed { ids, state: since }));
            }
        }
        Ok(None)
    }

    /// Lädt eine Rohfassung herunter.
    async fn download_blob(&self, account: &str, blob_id: &str) -> Result<Vec<u8>> {
        let address = self
            .session()
            .await?
            .download_template
            .replace("{accountId}", account)
            .replace("{blobId}", blob_id)
            .replace("{name}", "nachricht.eml")
            .replace("{type}", "message/rfc822");
        let response = self
            .client()?
            .get(&address)
            .basic_auth(&self.username, Some(&self.secret))
            .send()
            .await
            .map_err(|error| ProtocolError::Unreachable(crate::tls::with_causes(&error)))?;
        // Ohne diese Frage gilt die Fehlerseite des Servers als Mail.
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ProtocolError::LoginRejected(
                "Herunterladen abgelehnt".to_owned(),
            ));
        }
        if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(ProtocolError::Unreachable(format!(
                "Herunterladen: {status}"
            )));
        }
        if !status.is_success() {
            return Err(ProtocolError::Unexpected(format!(
                "Herunterladen: {status}"
            )));
        }
        Ok(response
            .bytes()
            .await
            .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
            .to_vec())
    }

    /// Die Kennung des Ordners mit einer Rolle (`drafts`, `sent` …).
    async fn folder_with_role(&self, role: &str) -> Result<Option<String>> {
        Ok(self
            .folders()
            .await?
            .into_iter()
            .find(|folders| folders.role.as_deref() == Some(role))
            .map(|folders| folders.path))
    }

    /// Die Identität, unter der gesendet wird: die mit der Absenderadresse,
    /// sonst die erste. Ohne Identität nimmt der Server keine Einlieferung an.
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
                ProtocolError::Unexpected("der Server kennt keine Absender-Identität".to_owned())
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
                    "properties": ["id", "name", "role", "totalEmails", "unreadEmails"]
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
                    // Der Pfad ist die Mailbox-Id: Sie bleibt gleich, wenn
                    // jemand den Ordner umbenennt. Der Name ist nur zum
                    // Anzeigen da.
                    path: id,
                    name,
                    delimiter: '/',
                    total: entry
                        .get("totalEmails")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32,
                    unread: entry
                        .get("unreadEmails")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32,
                    // JMAP-Rollen heissen wie die SPECIAL-USE-Merkmale,
                    // nur klein — „sent", „drafts", „trash", „junk".
                    role: entry.get("role").and_then(Value::as_str).map(str::to_owned),
                    uidvalidity: None,
                    highestmodseq: None,
                })
            })
            .collect())
    }

    async fn headers(&self, path: &str, cursor: Option<&str>, count: u32) -> Result<Page> {
        let account = self.account_id().await?;
        let begin: u64 = cursor.and_then(|value| value.parse().ok()).unwrap_or(0);

        // Den `state` VOR dem Lesen nehmen. Was zwischen ihm und der Abfrage
        // geschieht, meldet `Email/changes` beim nächsten Mal noch einmal —
        // doppelt eingeordnet schadet nicht, verschluckt schon.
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

        let ids: Vec<Value> = found
            .get("ids")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        if ids.is_empty() {
            return Ok(Page {
                headers: Vec::new(),
                next_cursor: None,
                uidvalidity: None,
                sync_state,
            });
        }

        let total = found.get("total").and_then(Value::as_u64).unwrap_or(0);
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

        let list = messages
            .get("list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        Ok(Page {
            headers: list.iter().filter_map(to_headers).collect(),
            next_cursor,
            uidvalidity: None,
            sync_state,
        })
    }

    /// Nur die Kennungen, neueste zuerst, so weit, bis genug fehlt. Gefragt
    /// wird gleich nach einer mehr, als bekannt sind und geholt werden
    /// sollen: Ohne Lücken reicht damit eine Anfrage. Gibt der Server weniger
    /// heraus, geht es dahinter weiter.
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
            // Ändert sich der Ordner zwischen zwei Anfragen, verschieben sich
            // die Stellen, und eine Mail kann dazwischen durchrutschen.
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
            // Am Ende ist erst, wer eine leere Seite bekommt: Wie viele der
            // Server höchstens herausgibt, muss er nicht sagen.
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

    /// Blättert mit `anchor` statt nach Stelle: Verschwindet unterwegs eine
    /// Mail, rücken die Stellen auf, und eine andere rutschte ungesehen durch.
    async fn ids(&self, path: &str) -> Result<IdList> {
        let account = self.account_id().await?;
        // Vor dem Blättern: Was währenddessen kommt, meldet `neue_kennungen`.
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
                // Am Ende ist erst, wer eine leere Seite bekommt: Wie viele
                // der Server höchstens herausgibt, muss er nicht sagen.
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
                        "Der Server blättert nicht weiter".to_owned(),
                    ));
                }
            }
        }
        Err(ProtocolError::Unexpected(
            "Der Ordner ändert sich zu schnell zum Durchblättern".to_owned(),
        ))
    }

    /// `Email/changes` gilt für das ganze Konto: Welche der geänderten Emails
    /// im Ordner liegen, sagt erst `Email/get`. Ohne Änderung bleibt es bei
    /// einer Anfrage.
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
        let blob_id = entry
            .get("blobId")
            .and_then(Value::as_str)
            .ok_or_else(|| ProtocolError::Unexpected(format!("kein Blob zu {}", location.id)))?;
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

    /// Der Änderungsweg für JMAP: `Email/changes` seit dem gemerkten `state`.
    ///
    /// `Email/changes` gilt für das ganze Konto, nicht für eine Mailbox.
    /// Deshalb holt `Email/get` die geänderten Emails mit `mailboxIds`: Liegt
    /// eine noch in diesem Ordner, wird sie (mit ihren Flaggen) neu
    /// eingeordnet; liegt sie nicht mehr darin, ist sie hier entfernt.
    /// `Email/queryChanges` wäre ordnerbezogen, meldet aber keine
    /// Flaggenänderungen — `keywords` ist weder Filter noch Sortierung.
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
        let mut round = 0;
        loop {
            if round == MAX_CHANGES_ROUNDS {
                return Ok(None);
            }
            round += 1;

            let response = match self
                .call(
                    "Email/changes",
                    json!({ "accountId": account, "sinceState": since, "maxChanges": 500 }),
                )
                .await
            {
                Ok(response) => response,
                // Der Server führt das Protokoll nicht so weit zurück (oder
                // gar nicht). Kein Fehler — nur kein Abkürzungsweg.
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

            since = response
                .get("newState")
                .and_then(Value::as_str)
                .ok_or_else(|| ProtocolError::Unexpected("Email/changes ohne newState".into()))?
                .to_owned();

            let has_more = response
                .get("hasMoreChanges")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !has_more {
                break;
            }
        }

        changed.sort();
        changed.dedup();
        if changed.len() > MAX_CHANGES {
            return Ok(None);
        }

        let mut headers = Vec::new();
        if !changed.is_empty() {
            let mut properties = HEADER_PROPERTIES.to_vec();
            properties.push("mailboxIds");
            let messages = self
                .call(
                    "Email/get",
                    json!({
                        "accountId": account,
                        "ids": changed,
                        "properties": properties
                    }),
                )
                .await?;

            for entry in messages
                .get("list")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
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
            // Zwischen `changes` und `get` gelöscht.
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
            .ok_or_else(|| ProtocolError::Unexpected(format!("kein Blob zu {id}")))?;

        self.download_blob(&account, blob_id).await
    }

    async fn set_flags(&self, _path: &str, id: &str, add: &[Flag], remove: &[Flag]) -> Result<()> {
        let account = self.account_id().await?;

        // JMAP setzt einzelne Schlüsselwörter über Pfadangaben:
        // `keywords/$seen: true` statt einer ganzen Menge. Das ist die
        // Form, die nebenläufige Änderungen anderer Geräte nicht wegwirft.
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

        // Die Zugehörigkeit wird ERSETZT, nicht verschoben: Eine Nachricht
        // kann in JMAP in mehreren Ordnern liegen, und „eine Zugehörigkeit
        // weg, eine dazu" wäre bei einer Wiederholung nicht dasselbe.
        let response = self
            .call(
                "Email/set",
                json!({
                    "accountId": account,
                    "update": { id: { "mailboxIds": { destination: true } } }
                }),
            )
            .await?;

        check_not_updated(&response, id)
    }

    async fn append(&self, path: &str, raw: &[u8], received_at: i64, flags: &[Flag]) -> Result<()> {
        let words: Vec<String> = flags.iter().map(to_keyword).collect();
        self.import_message(path, raw, received_at, &words)
            .await
            .map(|_| ())
    }

    /// JMAP nennt die Kennung gleich beim Einlegen — kein Suchen nötig.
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

    /// Über die neuesten Nachrichten des Ordners und nicht über den Filter
    /// `header`: Den muss ein Server nicht können (RFC 8621 §4.4.1). Gesucht
    /// wird nur eine eben erst eingelegte Nachricht. Hat der Ordner mehr als
    /// `NACH_MESSAGE_ID_HOECHSTENS`, ist „nicht gefunden" unklar.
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

    /// EIN `Email/query` über alle Mailboxen mit `filter.text`, dann
    /// `Email/get` mit `mailboxIds`: Eine Email gehört zu jedem ihrer
    /// Ordner, der in `pfade` steht. Mailboxen sucht JMAP nicht einzeln ab,
    /// abgelehnt werden kann deshalb nur alles oder nichts — dann ist es ein
    /// Fehler.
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
                    .unwrap_or("unbekannt")
                    .to_owned()
            });
        match error.as_deref() {
            // Schon weg ist auch weg.
            None | Some("notFound") => Ok(true),
            Some(kind) => Err(ProtocolError::Unexpected(format!(
                "{} nicht gelöscht: {kind}",
                location.id
            ))),
        }
    }

    async fn create_drafts_folder(&self) -> Result<String> {
        let account = self.account_id().await?;
        let response = self
            .call(
                "Mailbox/set",
                json!({
                    "accountId": account,
                    "create": { "neu": { "name": "Drafts", "role": "drafts" } }
                }),
            )
            .await?;
        response
            .pointer("/created/neu/id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                ProtocolError::Unexpected("Der Entwürfe-Ordner ließ sich nicht anlegen".to_owned())
            })
    }

    /// JMAP kennt keine PERMANENTFLAGS: Schlüsselwörter sind Teil des
    /// Protokolls (RFC 8621, 4.1.1), jede Mailbox trägt sie.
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
                json!({ "accountId": account, "create": { "neu": { "name": name } } }),
            )
            .await?;
        response
            .pointer("/created/neu/id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                ProtocolError::Unexpected(format!("Der Ordner „{name}“ ließ sich nicht anlegen"))
            })
    }

    /// Senden heisst bei JMAP: die Nachricht erst als Entwurf einlegen, dann
    /// einliefern. Der Entwurf wird nach geglückter Einlieferung vom Server
    /// selbst gelöscht (`onSuccessDestroyEmail`) — die Kopie in „Gesendet"
    /// legt der Kern danach getrennt ab, mit Blindkopie-Zeile, die hier
    /// fehlen muss.
    async fn send(&self, raw: &[u8], sender: &str, recipients: &[String]) -> Result<()> {
        if !self.session().await?.can_send {
            return Err(ProtocolError::Unexpected(
                "dieser Server bietet Senden über JMAP nicht an".to_owned(),
            ));
        }
        let account = self.account_id().await?;
        let identity = self.identity(sender).await?;

        let target_folder = match self.folder_with_role("drafts").await? {
            Some(folders) => folders,
            None => self.folder_with_role("sent").await?.ok_or_else(|| {
                ProtocolError::Unexpected(
                    "weder Entwürfe- noch Gesendet-Ordner zum Einliefern".to_owned(),
                )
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
                        // Der Umschlag ausdrücklich: Ohne ihn liest der
                        // Server die Empfänger aus den Kopfzeilen — und dort
                        // steht die Blindkopie nicht.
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
                    .unwrap_or("unbekannt");
                let description = error
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                ProtocolError::Unexpected(format!("Einlieferung abgelehnt: {kind} {description}"))
            }),
            Err(_) => None,
        };
        if response.is_err() || error.is_some() {
            // Den Entwurf nicht liegen lassen: Sonst steht nach jedem
            // gescheiterten Versuch eine Kopie mehr in den Entwürfen.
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

    async fn notifier(&self, _path: &str) -> Result<Option<Box<dyn Notifier>>> {
        let Some(template) = self.session().await?.event_source_template.clone() else {
            tracing::info!(base_url = %self.base_url, "JMAP-Server ohne eventSourceUrl — es bleibt der Takt");
            return Ok(None);
        };
        // Nur Email und Mailbox: Das sind die Typen, nach denen ein Abgleich
        // fragt. `closeafter=no` hält den Strom offen; `ping` lässt den
        // Server ein Lebenszeichen schicken, an dessen Ausbleiben eine tote
        // Verbindung zu erkennen ist.
        let address = template
            .replace("{types}", "Email,Mailbox")
            .replace("{closeafter}", "no")
            .replace("{ping}", &PING.as_secs().to_string());
        let response = self
            .client()?
            .get(&address)
            .basic_auth(&self.username, Some(&self.secret))
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .send()
            .await
            .map_err(|error| ProtocolError::Unreachable(format!("Push: {error}")))?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ProtocolError::LoginRejected(
                "JMAP-Push abgelehnt".to_owned(),
            ));
        }
        if !response.status().is_success() {
            return Err(ProtocolError::Unreachable(format!(
                "Push: HTTP {}",
                response.status()
            )));
        }
        tracing::debug!(base_url = %self.base_url, "JMAP-Klingel steht");
        Ok(Some(Box::new(JmapNotifier {
            response,
            buffer: Vec::new(),
            last_activity: tokio::time::Instant::now(),
        })))
    }

    async fn check_connection(&self) -> Result<()> {
        self.folders().await?;
        // Kein Fehler, wenn der Server JMAP-Senden nicht anbietet: Dann
        // scheitert erst das Senden, mit einer klaren Meldung. Hier wird nur
        // protokolliert.
        if !self.session().await?.can_send {
            tracing::warn!("JMAP-Server bietet kein Senden an");
        }
        Ok(())
    }
}

/// Wie oft der Server ein Lebenszeichen in den Push-Strom schreiben soll.
const PING: std::time::Duration = std::time::Duration::from_secs(30);

/// Kommt so lange gar nichts — nicht einmal ein Ping —, gilt der Strom als
/// tot. Zwei Pings und etwas Luft: Ein einzelner verspäteter soll nicht
/// gleich eine neue Verbindung kosten.
const DEAD_AFTER_SILENCE: std::time::Duration = std::time::Duration::from_secs(75);

/// JMAP-Push über Server-Sent Events, von Hand gelesen: Das Format sind
/// Zeilen `event:` und `data:`, getrennt durch eine Leerzeile — dafür keine
/// eigene Abhängigkeit.
pub struct JmapNotifier {
    response: reqwest::Response,
    /// Was vom Strom gelesen, aber noch keine vollständige Nachricht ist.
    buffer: Vec<u8>,
    /// Wann zuletzt irgendetwas kam.
    last_activity: tokio::time::Instant,
}

/// Eine vollständige SSE-Nachricht vorn aus dem Puffer, falls schon da.
/// Gibt den Ereignisnamen zurück (`message`, wenn keiner angegeben ist).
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
    // Nur Kommentare (`: …`) oder leer: keine Nachricht, aber verbraucht.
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
            // Erst, was schon im Puffer liegt. Kamen mehrere Änderungen
            // auf einmal, läutet es EINMAL — ein Abgleich holt sie alle.
            let mut changed = false;
            while let Some(name) = sse_message(&mut self.buffer) {
                // `state` ist die Zustandsänderung (RFC 8620 §7.3); ein
                // Server, der den Namen weglässt, schickt sie als `message`.
                // `ping` und Kommentare sind nur Lebenszeichen.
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
                        "der Server hat den Push-Strom beendet".to_owned(),
                    ));
                }
                Ok(Err(error)) => {
                    return Err(ProtocolError::Unreachable(format!("Push: {error}")));
                }
                Err(_) if tokio::time::Instant::now() >= dead_at => {
                    return Err(ProtocolError::Unreachable(
                        "Push-Strom ohne Lebenszeichen".to_owned(),
                    ));
                }
                Err(_) => return Ok(Notice::Quiet),
            }
        }
    }
}

/// `Email/set` meldet Fehlschläge je Kennung in `notUpdated` — mit HTTP 200.
/// Ein Schlüssel als Teil eines JSON-Zeigers (RFC 6901): `~` und `/`
/// müssen maskiert werden. Mailbox-Ids sind meist harmlos, aber nicht
/// zugesichert.
/// Was `Email/changes` gemeldet hat.
struct Changed {
    ids: Vec<String>,
    /// Bis hierhin reicht es.
    state: String,
}

/// Ein Feld, das eine Liste sein MUSS. Fehlt es, ist das ein Fehler und keine
/// leere Liste.
fn list(response: &Value, field: &str) -> Result<Vec<Value>> {
    response
        .get(field)
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| ProtocolError::Unexpected(format!("Antwort ohne `{field}`")))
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
            .unwrap_or("unbekannt");
        return Err(ProtocolError::Unexpected(format!(
            "{id} nicht geändert: {kind}"
        )));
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

    let timestamp_text = entry
        .get("sentAt")
        .and_then(Value::as_str)
        .or_else(|| entry.get("receivedAt").and_then(Value::as_str))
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
        size: entry.get("size").and_then(Value::as_u64).unwrap_or(0) as u32,
        flags: entry
            .get("keywords")
            .and_then(Value::as_object)
            .map(|wörter| wörter.keys().map(|word| from_keyword(word)).collect())
            .unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    type Script = Arc<dyn Fn(&str, &Value) -> Value + Send + Sync>;

    /// Ein JMAP-Server zum Anfassen: beantwortet jeden Methodenaufruf mit dem,
    /// was das Drehbuch sagt, und schreibt mit, was gefragt wurde. Kein
    /// Stalwart nötig, und die Grenzfälle (`cannotCalculateChanges`,
    /// `hasMoreChanges`) lassen sich gezielt auslösen — was ein echter Server
    /// nur selten tut.
    async fn fake_server(script: Script) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
        let http_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binden");
        let base_url = format!("http://{}", http_listener.local_addr().expect("Adresse"));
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
                // Kopf lesen, dann so viel Rumpf, wie Content-Length sagt.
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
                        serde_json::from_slice(&buffer[header_end..]).expect("JSON-Rumpf");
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
            "id": id, "subject": format!("Betreff {id}"), "from": [{ "email": "a@b.de" }],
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
                .expect("da")
        );
        assert!(
            backend
                .delete_permanently("d", &place("weg"))
                .await
                .expect("weg")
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
                // In zwei gesuchten Mailboxen: zwei Funde.
                {
                    "id": "e1", "subject": "Grüße",
                    "from": [{ "name": "Eva Klein", "email": "a@b.de" }],
                    "to": [{ "name": "Max Muster", "email": "m@b.de" }, { "name": null, "email": "e@b.de" }],
                    "cc": null,
                    "receivedAt": "2026-12-14T10:00:00Z", "size": 10, "keywords": {},
                    "mailboxIds": { "eingang": true, "archiv": true }
                },
                // Nur in einer Mailbox, nach der niemand gefragt hat.
                email("e2", "fremd")
            ]}),
        }))
        .await;
        let backend = JmapBackend::new(base_url, "a".into(), "b".into());
        let result = backend
            .search(&["eingang".into(), "archiv".into()], "  Grüße Müller ", 25)
            .await
            .expect("suchen");

        let transcript = transcript.lock().unwrap();
        let (method, request) = &transcript[0];
        assert_eq!(method, "Email/query");
        // Eingabe wie getippt (ohne Rand), keine Faltung, kein `inMailbox`.
        assert_eq!(request["filter"], json!({ "text": "Grüße Müller" }));
        assert_eq!(request["limit"], json!(25));
        assert_eq!(request["sort"][0]["property"], json!("receivedAt"));
        let (method, request) = &transcript[1];
        assert_eq!(method, "Email/get");
        assert_eq!(request["ids"], json!(["e1", "e2"]));
        assert!(
            request["properties"]
                .as_array()
                .expect("Eigenschaften")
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
        assert_eq!(header.from, "a@b.de");
        let to: Vec<_> = header
            .to
            .iter()
            .map(|p| (p.name.as_deref(), p.address.as_str()))
            .collect();
        assert_eq!(to, [(Some("Max Muster"), "m@b.de"), (None, "e@b.de")]);
        assert_eq!(header.cc, []);
        for field in ["to", "cc"] {
            assert!(
                request["properties"]
                    .as_array()
                    .expect("Liste")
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
            .expect("leer");
        assert!(result.hits.is_empty());
        assert!(transcript.lock().unwrap().is_empty());
        // Kein Treffer: kein Email/get hinterher.
        let result = backend
            .search(&["eingang".into()], "nichts", 25)
            .await
            .expect("keins");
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
            .expect("suchen")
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
            .expect("Ergebnis");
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
            .expect("kein Fehler");
        assert!(result.is_none(), "muss auf den vollen Weg zurückfallen");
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
            .expect("Ergebnis")
            .expect("Änderungsweg");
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
            .expect("Ergebnis")
            .expect("Änderungsweg");

        let mut in_folder: Vec<_> = result.headers.iter().map(|k| k.id.as_str()).collect();
        in_folder.sort();
        assert_eq!(in_folder, vec!["gelesen", "neu"]);
        assert!(result.headers.iter().all(|k| k.flags.contains(&Flag::Seen)));
        let mut removed = result.removed.clone();
        removed.sort();
        assert_eq!(removed, vec!["verschoben", "verschwunden", "weg"]);
        assert_eq!(result.sync_state.state.as_deref(), Some("s3"));

        // Email/get fragt nur nach den Geänderten — und nach `mailboxIds`.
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

    #[tokio::test]
    async fn the_first_page_brings_the_state() {
        let (base_url, transcript) = fake_server(Arc::new(|method, _| match method {
            "Email/query" => json!({ "ids": ["e1"], "total": 1 }),
            "Email/get" => json!({ "state": "s9", "list": [email("e1", "m1")] }),
            _ => json!({ "type": "unknownMethod" }),
        }))
        .await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        let page = backend.headers("m1", None, 50).await.expect("Seite");
        assert_eq!(page.sync_state.and_then(|s| s.state).as_deref(), Some("s9"));

        // Der Zustand kommt VOR der Abfrage — sonst ginge verloren, was
        // dazwischen ankommt.
        let order: Vec<String> = transcript
            .lock()
            .unwrap()
            .iter()
            .map(|(m, _)| m.clone())
            .collect();
        assert_eq!(order, vec!["Email/get", "Email/query", "Email/get"]);

        let further = backend.headers("m1", Some("1"), 50).await.expect("Seite 2");
        assert!(
            further.sync_state.is_none(),
            "nur die erste Seite trägt einen Stand"
        );
    }

    /// Ein Server, der höchstens drei Kennungen je Anfrage herausgibt.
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
            .expect("Nachschub");
        let ids = batch.headers.into_iter().map(|header| header.id);
        (ids.collect(), batch.complete)
    }

    #[tokio::test]
    async fn backfill_fetches_the_newest_missing() {
        let (base_url, transcript) = stingy_server(false).await;
        // e0 ist neu seit dem Abgleich und gehört ihm; e2 ist eine Lücke.
        let (ids, complete) = fetch_backfill(base_url.clone(), &["e1", "e3"], &[]).await;
        assert_eq!((ids, complete), (vec!["e2".into(), "e4".into()], false));
        // Nicht weiter gefragt als nötig.
        let requests = transcript.lock().unwrap().len();
        assert_eq!(requests, 3, "zwei Email/query und ein Email/get");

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
            .expect("Befunde");
        assert_eq!(findings, [("a".to_owned(), true), ("b".to_owned(), false)]);
        let (method, request) = transcript.lock().unwrap()[0].clone();
        assert_eq!(method, "Email/get");
        assert_eq!(request["properties"], json!(["id", "bodyStructure"]));
        assert_eq!(request["ids"], json!(["a", "b", "c"]));
    }

    /// Ein Server mit Push-Strom: `/.well-known/jmap` nennt eine
    /// `eventSourceUrl`, und was der Test in den Kanal legt, geht wörtlich in
    /// den offenen Strom. Fällt der Kanal, legt der Server auf.
    async fn fake_push_server() -> (
        String,
        tokio::sync::mpsc::UnboundedSender<&'static str>,
        Arc<Mutex<Vec<String>>>,
    ) {
        let http_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binden");
        let base_url = format!("http://{}", http_listener.local_addr().expect("Adresse"));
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
            .expect("Klingel")
            .expect("Server kann Push");

        stream
            .send("event: ping\ndata: {\"interval\":30}\n\n")
            .unwrap();
        let notice = notifier
            .wait(std::time::Duration::from_millis(300))
            .await
            .expect("warten");
        assert_eq!(notice, Notice::Quiet, "ein Ping ist keine Änderung");

        // Zwei Änderungen in einem Stück, eine davon mit CRLF: läutet
        // einmal, nicht zweimal.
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
            .expect("warten");
        assert_eq!(notice, Notice::Changed);
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
        let notice = notifier
            .wait(std::time::Duration::from_millis(200))
            .await
            .expect("warten");
        assert_eq!(notice, Notice::Quiet, "beide Änderungen in einem Läuten");

        let events = requests
            .lock()
            .unwrap()
            .iter()
            .find(|z| z.contains("/ereignisse"))
            .cloned()
            .expect("Push-Strom angefragt");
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
            .expect_err("Ende des Stroms");
        assert!(matches!(error, ProtocolError::Unreachable(_)), "{error:?}");
    }

    #[tokio::test]
    async fn no_event_source_no_notifier() {
        let (base_url, _) = fake_server(Arc::new(|_, _| json!({}))).await;
        let backend = JmapBackend::new(base_url, "u".into(), "p".into());
        assert!(
            backend
                .notifier("egal")
                .await
                .expect("kein Fehler")
                .is_none()
        );
    }
}
