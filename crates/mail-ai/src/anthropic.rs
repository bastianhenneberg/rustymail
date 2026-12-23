//! Die Messages-API von Anthropic, direkt über reqwest (kein SDK, Bastian,
//! 22.12.2026). Gebaut nach der Doku zur API-Version `2026-10-21`:
//! `POST /v1/messages` mit `x-api-key`, `anthropic-version`, Antwortform
//! über `output_config.format` (`json_schema`) und Denktiefe über
//! `output_config.effort`. Kein `temperature` (ab 2026-10-21 ein 400), kein
//! `thinking` (bei Sonnet 5.5 schaltet `disabled` nichts ab, sondern ist ein
//! 400; weggelassen denkt es adaptiv).
//!
//! Die Typen der Anfrage und Antwort bleiben in dieser Datei.
//!
//! **Der Schlüssel** steht nur im Kopf `x-api-key`, als vertraulich markiert
//! (`HeaderValue::set_sensitive`). [`Anthropic`] hat eine eigene
//! Debug-Ausgabe ohne ihn, und kein Fehlertext und kein Protokoll nennt ihn;
//! `tests/anthropic.rs` hält das fest.
//!
//! **Kein Wiederholen.** Ein 429 kommt mit der Wartezeit aus `retry-after`
//! als Fehler zur Oberfläche; der Mensch drückt erneut.
//!
//! **Fallbacks bei Ablehnung** (Beta `server-side-fallback-2026-07-01`)
//! bleiben aus: Sie wiederholen bei `claude-sonnet-5-5` nur die Kategorien
//! `cyber` und `frontier_llm` — beim Zusammenfassen von Mails die
//! unwahrscheinlichsten — auf einem anderen Modell, kosten einen Beta-Kopf,
//! und für Haiku 5.5 gibt es sie gar nicht. Eine Ablehnung wird stattdessen
//! der klare Fehler „Das Modell hat abgelehnt“, und der Mensch sieht ihn.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use mail_assistant::{Action, ActionKind, MailContent, Suggestion};
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue, RETRY_AFTER};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};

use crate::{AssistantError, Source, client, prepare};

/// Die Adresse der API.
const API: &str = "https://api.anthropic.com";

/// Die API-Version, nach deren Doku die Anfrage gebaut ist.
const API_VERSION: &str = "2026-10-21";

/// Bis die ganze Antwort da ist. Ohne Streaming muss die Frist eine volle
/// Antwort abdecken; [`HOECHSTENS_TOKEN`] bei grob 100 Token je Sekunde
/// sind rund 160 Sekunden. Länger wartet niemand vor einem Knopf.
const TIMEOUT: Duration = Duration::from_secs(180);

/// `max_tokens` — eine Obergrenze, keine Vorgabe: Bezahlt wird, was das
/// Modell schreibt. Denken zählt mit; zu knapp schnitte es die Antwort ab.
/// 16.000 ist die Empfehlung ohne Streaming.
const MAX_TOKENS: u32 = 16_000;

/// Eine Quelle, die Claude über die Messages-API fragt.
pub struct Anthropic {
    client: reqwest::Client,
    address: Url,
    model: String,
}

/// Ohne Schlüssel: Der steckt nur in den Kopfzeilen des Klienten.
impl fmt::Debug for Anthropic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Anthropic")
            .field("adresse", &self.address.as_str())
            .field("modell", &self.model)
            .finish_non_exhaustive()
    }
}

// --- Die Anfrage, wie die API sie erwartet --------------------------------

#[derive(Serialize)]
struct Request<'a> {
    model: &'a str,
    max_tokens: u32,
    system: &'a str,
    messages: [Message<'a>; 1],
    output_config: OutputConfig,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Serialize)]
struct OutputConfig {
    format: Format,
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<&'static str>,
}

#[derive(Serialize)]
struct Format {
    #[serde(rename = "type")]
    kind: &'static str,
    schema: serde_json::Value,
}

// --- Die Antwort ----------------------------------------------------------

#[derive(Deserialize)]
struct Response {
    #[serde(default)]
    content: Vec<Block>,
    #[serde(default)]
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Deserialize)]
struct ErrorBody {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    details: Option<ErrorDetails>,
}

#[derive(Deserialize)]
struct ErrorDetails {
    #[serde(default)]
    error_code: Option<String>,
}

impl Anthropic {
    /// Bastians Wahl vom 22.12.2026, in den Einstellungen änderbar.
    pub const DEFAULT_MODEL: &'static str = "claude-sonnet-5-5";

    pub fn new(key: &str, model: &str) -> Result<Self, AssistantError> {
        Self::build(key, model, API)
    }

    /// Wie [`neu`](Self::neu), gegen eine andere Adresse — für Attrappen in
    /// Tests. `http` nur auf diesem Rechner, sonst ginge der Schlüssel
    /// unverschlüsselt hinaus.
    pub fn with_address(key: &str, model: &str, address: &str) -> Result<Self, AssistantError> {
        let allowed = address.starts_with("https://")
            || ["http://127.0.0.1:", "http://[::1]:", "http://localhost:"]
                .iter()
                .any(|local| address.starts_with(local));
        if !allowed {
            return Err(AssistantError::Setup {
                reason: "unverschlüsselt nur zu diesem Rechner".into(),
            });
        }
        Self::build(key, model, address)
    }

    fn build(key: &str, model: &str, address: &str) -> Result<Self, AssistantError> {
        let key = key.trim();
        if key.is_empty() {
            return Err(AssistantError::MissingKey);
        }
        // Der Fehler von `from_str` nennt den Wert nicht, aber sicher ist
        // sicher: eigener Text.
        let mut value = HeaderValue::from_str(key).map_err(|_| AssistantError::Setup {
            reason: "der API-Schlüssel enthält Zeichen, die in keine Kopfzeile passen".into(),
        })?;
        value.set_sensitive(true);
        let mut header_fields = HeaderMap::new();
        header_fields.insert("x-api-key", value);
        header_fields.insert("anthropic-version", HeaderValue::from_static(API_VERSION));
        let address = Url::parse(address).map_err(|_| AssistantError::Setup {
            reason: "die Adresse der API ist ungültig".into(),
        })?;
        let client_builder = reqwest::Client::builder()
            .default_headers(header_fields)
            .connect_timeout(client::CONNECT_TIMEOUT)
            .timeout(TIMEOUT)
            // Eine Weiterleitung nähme den Schlüssel mit zu einer anderen
            // Adresse. Die API leitet nicht weiter.
            .redirect(reqwest::redirect::Policy::none());
        Ok(Self {
            client: client::client(client_builder)?,
            address,
            model: model.to_owned(),
        })
    }

    fn error_from_status(
        &self,
        status: StatusCode,
        header_fields: &HeaderMap,
        payload: &[u8],
    ) -> AssistantError {
        // Nur Art und Code werden gelesen, nie die Meldung: Sie ist für
        // Menschen und könnte sich ändern (und Teile der Anfrage zitieren).
        let contents = serde_json::from_slice::<ErrorEnvelope>(payload)
            .ok()
            .map(|h| h.error);
        let kind = contents
            .as_ref()
            .map(|i| i.kind.as_str())
            .unwrap_or_default();
        let code = contents
            .as_ref()
            .and_then(|i| i.details.as_ref())
            .and_then(|d| d.error_code.as_deref())
            .unwrap_or_default();
        match (status.as_u16(), kind) {
            (401, _) | (_, "authentication_error") => AssistantError::KeyRejected,
            (402, _) | (_, "billing_error") => AssistantError::NoCredit,
            (429, _) if code.ends_with("spend_limit_reached") => AssistantError::NoCredit,
            (429, _) => AssistantError::TooManyRequests {
                retry_after_s: header_fields
                    .get(RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|text| text.trim().parse::<u64>().ok()),
            },
            (404, _) => AssistantError::ModelNotFound {
                model: self.model.clone(),
            },
            (status, _) => AssistantError::Service { status },
        }
    }

    fn network_error(error: &reqwest::Error) -> AssistantError {
        // Der Text eines reqwest-Fehlers nennt die Adresse, nie Kopfzeilen;
        // wir nehmen ihn trotzdem nicht, damit nichts Fremdes durchrutscht.
        if error.is_timeout() {
            AssistantError::Timeout {
                seconds: TIMEOUT.as_secs(),
            }
        } else {
            AssistantError::Network {
                reason: "Anthropic ist nicht erreichbar".into(),
            }
        }
    }
}

#[async_trait]
impl Source for Anthropic {
    async fn run(&self, action: &Action, mail: &MailContent) -> Result<Suggestion, AssistantError> {
        let request = prepare(action, mail)?;
        // Zusammenfassen und Einsortieren sind kurz und klar umrissen: `low`
        // überspringt das Denken bei einfachen Fällen und hält die Wartezeit
        // nach dem Knopfdruck klein. Eine Antwort schreibt sich für einen
        // Menschen, da gilt die Vorgabe des Modells (Sonnet 5.5: `high`).
        let effort = match request.kind {
            ActionKind::Summarize | ActionKind::Folder => Some("low"),
            ActionKind::Reply => None,
        };
        let payload = Request {
            model: &self.model,
            max_tokens: MAX_TOKENS,
            system: &request.system,
            messages: [Message {
                role: "user",
                content: &request.user,
            }],
            output_config: OutputConfig {
                format: Format {
                    kind: "json_schema",
                    schema: request.schema,
                },
                effort,
            },
        };
        let payload = serde_json::to_vec(&payload).map_err(|_| AssistantError::Setup {
            reason: "die Anfrage ließ sich nicht schreiben".into(),
        })?;

        tracing::debug!(model = %self.model, kind = ?action.kind(), "Anfrage an Anthropic");
        let destination = self
            .address
            .join("v1/messages")
            .map_err(|_| AssistantError::Setup {
                reason: "die Adresse der API ist ungültig".into(),
            })?;
        let response = self
            .client
            .post(destination)
            .header(CONTENT_TYPE, "application/json")
            .body(payload)
            .send()
            .await
            .map_err(|error| Self::network_error(&error))?;
        let status = response.status();
        let header_fields = response.headers().clone();
        let contents = response
            .bytes()
            .await
            .map_err(|error| Self::network_error(&error))?;
        if !status.is_success() {
            let error = self.error_from_status(status, &header_fields, &contents);
            tracing::debug!(status = status.as_u16(), "Anthropic hat abgewiesen");
            return Err(error);
        }

        let response: Response =
            serde_json::from_slice(&contents).map_err(|_| AssistantError::Unusable {
                reason: "die Antwort von Anthropic ist nicht lesbar".into(),
            })?;
        match response.stop_reason.as_deref() {
            Some("end_turn") => {}
            Some("refusal") => return Err(AssistantError::Refused),
            Some("max_tokens") => return Err(AssistantError::Truncated),
            _ => {
                return Err(AssistantError::Unusable {
                    reason: "das Modell hat unerwartet aufgehört".into(),
                });
            }
        }
        // Denkblöcke (bei Sonnet 5.5 standardmäßig leer) zählen nicht.
        let text: String = response
            .content
            .iter()
            .filter(|block| block.kind == "text")
            .map(|block| block.text.as_str())
            .collect();
        Ok(mail_assistant::validate(action, &text)?)
    }
}
