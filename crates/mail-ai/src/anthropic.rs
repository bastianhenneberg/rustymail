//! Anthropic's Messages API, directly over reqwest (no SDK, Bastian,
//! 22.12.2026). Built from the docs for API version `2026-10-21`:
//! `POST /v1/messages` with `x-api-key`, `anthropic-version`, response shape
//! via `output_config.format` (`json_schema`) and thinking depth via
//! `output_config.effort`. No `temperature` (a 400 since 2026-10-21), no
//! `thinking` (on Sonnet 5.5 `disabled` turns nothing off but is a 400;
//! left out, it thinks adaptively).
//!
//! The request and response types stay in this file.
//!
//! **The key** is only in the `x-api-key` header, marked as sensitive
//! (`HeaderValue::set_sensitive`). [`Anthropic`] has its own Debug output
//! without it, and no error text and no log names it; `tests/anthropic.rs`
//! pins that down.
//!
//! **No retrying.** A 429 reaches the UI as an error with the wait time from
//! `retry-after`; the person presses again.
//!
//! **Fallbacks on refusal** (beta `server-side-fallback-2026-07-01`) stay
//! off: for `claude-sonnet-5-5` they only retry the categories `cyber` and
//! `frontier_llm` — the least likely ones when summarizing mail — on another
//! model, cost a beta header, and for Haiku 5.5 they do not exist at all. A
//! refusal instead becomes the clear error "Das Modell hat abgelehnt" (the
//! model refused), and the person sees it.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use mail_assistant::{Action, ActionKind, MailContent, Suggestion};
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue, RETRY_AFTER};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};

use crate::{AssistantError, Source, client, prepare};

/// The API address.
const API: &str = "https://api.anthropic.com";

/// The API version whose docs the request is built from.
const API_VERSION: &str = "2026-10-21";

/// Until the whole response is there. Without streaming the timeout has to
/// cover a full response; [`MAX_TOKENS`] at roughly 100 tokens per second is
/// about 160 seconds. Nobody waits longer in front of a button.
const TIMEOUT: Duration = Duration::from_secs(180);

/// `max_tokens` — an upper bound, not a target: you pay for what the model
/// writes. Thinking counts too; too tight a limit would cut the response off.
/// 16,000 is the recommendation without streaming.
const MAX_TOKENS: u32 = 16_000;

/// A source that asks Claude via the Messages API.
pub struct Anthropic {
    client: reqwest::Client,
    address: Url,
    model: String,
}

/// Without the key: it lives only in the client's headers.
impl fmt::Debug for Anthropic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Anthropic")
            .field("adresse", &self.address.as_str())
            .field("modell", &self.model)
            .finish_non_exhaustive()
    }
}

// --- The request, as the API expects it -----------------------------------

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

// --- The response ---------------------------------------------------------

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
    /// Bastian's choice of 22.12.2026, changeable in the settings.
    pub const DEFAULT_MODEL: &'static str = "claude-sonnet-5-5";

    pub fn new(key: &str, model: &str) -> Result<Self, AssistantError> {
        Self::build(key, model, API)
    }

    /// Like [`new`](Self::new), against another address — for fakes in
    /// tests. `http` only on this machine, otherwise the key would go out
    /// unencrypted.
    pub fn with_address(key: &str, model: &str, address: &str) -> Result<Self, AssistantError> {
        let allowed = address.starts_with("https://")
            || ["http://127.0.0.1:", "http://[::1]:", "http://localhost:"]
                .iter()
                .any(|local| address.starts_with(local));
        if !allowed {
            return Err(AssistantError::Setup {
                reason: mail_texts::ai_unencrypted_only_to_this_computer().into(),
            });
        }
        Self::build(key, model, address)
    }

    fn build(key: &str, model: &str, address: &str) -> Result<Self, AssistantError> {
        let key = key.trim();
        if key.is_empty() {
            return Err(AssistantError::MissingKey);
        }
        // The error from `from_str` does not name the value, but better safe
        // than sorry: our own text.
        let mut value = HeaderValue::from_str(key).map_err(|_| AssistantError::Setup {
            reason: mail_texts::ai_key_bad_characters().into(),
        })?;
        value.set_sensitive(true);
        let mut header_fields = HeaderMap::new();
        header_fields.insert("x-api-key", value);
        header_fields.insert("anthropic-version", HeaderValue::from_static(API_VERSION));
        let address = Url::parse(address).map_err(|_| AssistantError::Setup {
            reason: mail_texts::ai_api_address_invalid().into(),
        })?;
        let client_builder = reqwest::Client::builder()
            .default_headers(header_fields)
            .connect_timeout(client::CONNECT_TIMEOUT)
            .timeout(TIMEOUT)
            // A redirect would take the key along to another address. The
            // API does not redirect.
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
        // Only type and code are read, never the message: it is meant for
        // humans and could change (and quote parts of the request).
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
        // The text of a reqwest error names the address, never headers; we
        // still do not use it, so that nothing foreign slips through.
        if error.is_timeout() {
            AssistantError::Timeout {
                seconds: TIMEOUT.as_secs(),
            }
        } else {
            AssistantError::Network {
                reason: mail_texts::ai_anthropic_unreachable().into(),
            }
        }
    }
}

#[async_trait]
impl Source for Anthropic {
    async fn run(&self, action: &Action, mail: &MailContent) -> Result<Suggestion, AssistantError> {
        let request = prepare(action, mail)?;
        // Everything but a reply is short and clearly scoped: `low` skips
        // thinking in simple cases and keeps the wait after the button press
        // short. A reply is written for a human, so the model's default
        // applies (Sonnet 5.5: `high`).
        let effort = match request.kind {
            ActionKind::Summarize
            | ActionKind::Folder
            | ActionKind::Proofread
            | ActionKind::Rephrase => Some("low"),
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
            reason: mail_texts::ai_request_not_written().into(),
        })?;

        tracing::debug!(model = %self.model, kind = ?action.kind(), "Request to Anthropic");
        let destination = self
            .address
            .join("v1/messages")
            .map_err(|_| AssistantError::Setup {
                reason: mail_texts::ai_api_address_invalid().into(),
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
            tracing::debug!(status = status.as_u16(), "Anthropic rejected the request");
            return Err(error);
        }

        let response: Response =
            serde_json::from_slice(&contents).map_err(|_| AssistantError::Unusable {
                reason: mail_texts::ai_anthropic_unreadable().into(),
            })?;
        match response.stop_reason.as_deref() {
            Some("end_turn") => {}
            Some("refusal") => return Err(AssistantError::Refused),
            Some("max_tokens") => return Err(AssistantError::Truncated),
            _ => {
                return Err(AssistantError::Unusable {
                    reason: mail_texts::ai_model_stopped().into(),
                });
            }
        }
        // Thinking blocks (empty by default on Sonnet 5.5) do not count.
        let text: String = response
            .content
            .iter()
            .filter(|block| block.kind == "text")
            .map(|block| block.text.as_str())
            .collect();
        Ok(mail_assistant::validate(action, &text)?)
    }
}
