//! An already running Ollama, on this machine, in the VPN, on the local
//! network or on the internet — the person enters the address, none is
//! blocked (Bastian, 22.12.2026: "Wir sperren nichts für die Nutzer." — we
//! block nothing for users).
//!
//! The app does not start Ollama, installs nothing and downloads no model
//! (there is no `/api/pull` here). Requests go to `POST /api/chat` with the
//! schema in the `format` field — Ollama uses it to enforce the shape while
//! generating. The models for the settings come from `GET /api/tags` (API
//! description: docs/api.md in the Ollama repo).
//!
//! **Encryption.** Ollama itself speaks no TLS. `https://` is fully
//! supported (rustls with ring, certificate verified, no switch to turn that
//! off) — for an Ollama behind a reverse proxy. For `http://` outside this
//! machine the settings show a factual [`AddressHint`], not a block. There is
//! no custom encryption on top of HTTP: the way is https via a proxy or a
//! VPN.
//!
//! **Context size.** Without `num_ctx` Ollama takes its own default (4096
//! tokens), cuts whatever does not fit out of the prompt and still answers
//! with `done_reason: "stop"` (0.40.24 with qwen3:8b, 23.12.2026: 7,143
//! tokens in, `prompt_eval_count` 2,050, the beginning gone). So every
//! request says how much it needs ([`context_for`]) and forbids cutting
//! (`truncate`, and `shift` for the time while the answer is written). What
//! does not fit is refused by Ollama and becomes [`AssistantError::TooLong`].

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use async_trait::async_trait;
use mail_assistant::{Action, ActionKind, MailContent, Suggestion};
use reqwest::Url;
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use serde_json::json;

use crate::{AssistantError, Source, client, prepare};

/// A local model on a shared GPU is slow, and on the first call after a
/// pause Ollama first loads it into memory.
const TIMEOUT: Duration = Duration::from_secs(300);

/// The smallest context asked for. Every other size makes Ollama load the
/// model again, so sizes go in steps, and most mails need only this one.
const MIN_CONTEXT: u32 = 8_192;

/// The largest context asked for. Holds a thread of
/// [`mail_assistant::MAX_MAIL_TEXT_CHARS`] German characters (42,000 tokens
/// with qwen3:8b) and the answer. Costs memory, therefore not simply the
/// maximum of the model. If the model itself holds less, Ollama lowers it.
///
/// Do not lower it without a reason: slow but complete beats silently cut.
/// Measured on a shared GPU with about 7 GB free (23.12.2026), 8,192 against
/// this size: qwen3:8b loads in 3.1 s against 4.0 s and writes 100 against 22
/// tokens per second (Ollama lowers it to the model's 40,960); gemma3:12b
/// loads in 4.4 s against 4.6 s and writes 19 against 13. Only threads above
/// roughly 85,000 characters pay that; ordinary mails stay at 8,192.
const MAX_CONTEXT: u32 = 49_152;

/// Salutation, one paragraph, closing: what the prompts ask a reply to have.
const MIN_REPLY_PARTS: u32 = 3;

/// Room for the answer, including what the model thinks before it.
const ANSWER_TOKENS: usize = 4_096;

/// German mail text has 3.6 characters per token (qwen3:8b). An estimate:
/// if it is too low, Ollama refuses and names the exact number.
const CHARS_PER_TOKEN: usize = 3;

/// The smallest step that holds `tokens`, at most [`MAX_CONTEXT`].
fn context_for(tokens: usize) -> u32 {
    let mut context = MIN_CONTEXT;
    while context < MAX_CONTEXT && (context as usize) < tokens {
        context = (context * 2).min(MAX_CONTEXT);
    }
    context
}

/// Ollama's refusal of a prompt that does not fit, with the numbers if it
/// names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Refusal {
    /// (tokens of the prompt, tokens available)
    tokens: Option<(usize, usize)>,
}

/// Reads `request (7143 tokens) exceeds the available context size (4096
/// tokens), try increasing it` (0.40.24, both runners) and the wording
/// without numbers, `the prompt is longer than the context length …`.
fn refusal(error: &str) -> Option<Refusal> {
    if !error.contains("context") || !(error.contains("exceed") || error.contains("longer than")) {
        return None;
    }
    let mut numbers = error
        .split('(')
        .skip(1)
        .filter_map(|part| part.split_once(" tokens)")?.0.parse().ok());
    let tokens = numbers.next().zip(numbers.next());
    Some(Refusal { tokens })
}

/// "Too long", in characters, as for every other source. Ollama counts
/// tokens; the limit is converted with the density of this very text.
fn too_long(char_count: usize, refusal: Refusal) -> AssistantError {
    let limit = match refusal.tokens {
        Some((needed, available)) if needed > 0 => char_count * available / needed,
        _ => MAX_CONTEXT as usize * CHARS_PER_TOKEN,
    };
    AssistantError::TooLong {
        char_count,
        limit: limit.min(char_count.saturating_sub(1)),
    }
}

/// What the settings say about an Ollama address. A hint, not a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressHint {
    /// `http://` to another machine.
    Unencrypted,
    /// `http://` to an address from 100.64.0.0/10, as NetBird and Tailscale
    /// assign them: probably over a VPN that encrypts the path.
    UnencryptedProbablyVpn,
}

impl std::fmt::Display for AddressHint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unencrypted => mail_texts::ai_hint_unencrypted(),
            Self::UnencryptedProbablyVpn => mail_texts::ai_hint_unencrypted_probably_vpn(),
        })
    }
}

/// A validated Ollama address, as it is stored, with the hint for the
/// settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OllamaAddress {
    /// Without a trailing `/`, e.g. `http://127.0.0.1:11434`.
    pub address: String,
    pub hint: Option<AddressHint>,
}

/// Validates an address for Ollama: `http` or `https`, a host, without
/// credentials, path, query or fragment. Any host is allowed.
pub fn validate_ollama_address(address: &str) -> Result<OllamaAddress, AssistantError> {
    let (url, _) = validate(address)?;
    let hint = hint(&url);
    Ok(OllamaAddress {
        address: url.as_str().trim_end_matches('/').to_owned(),
        hint,
    })
}

fn hint(url: &Url) -> Option<AddressHint> {
    if url.scheme() == "https" {
        return None;
    }
    if localhost(url) {
        return None;
    }
    match ip(url) {
        Some(ip) if ip.is_loopback() => None,
        Some(IpAddr::V4(ip)) if vpn(ip) => Some(AddressHint::UnencryptedProbablyVpn),
        _ => Some(AddressHint::Unencrypted),
    }
}

fn localhost(url: &Url) -> bool {
    url.host_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("localhost"))
}

/// The IP address, if the host is given as an IP (IPv6 in `[…]`).
fn ip(url: &Url) -> Option<IpAddr> {
    let host = url.host_str()?;
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

/// 100.64.0.0/10 (RFC 6598), used by NetBird and Tailscale.
fn vpn(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}

/// Returns the address and, for `localhost`, the fixed target 127.0.0.1.
fn validate(address: &str) -> Result<(Url, Option<SocketAddr>), AssistantError> {
    let invalid = || AssistantError::InvalidAddress {
        address: address.trim().to_owned(),
    };
    let url = Url::parse(address.trim()).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none_or(str::is_empty)
        || !url.username().is_empty()
        || url.password().is_some()
        || !matches!(url.path(), "" | "/")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    let port = url.port_or_known_default().ok_or_else(invalid)?;
    // `localhost` is not looked up but pinned to 127.0.0.1: otherwise an
    // entry in /etc/hosts could redirect it.
    let fixed = localhost(&url).then(|| SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
    Ok((url, fixed))
}

/// A source that asks a running Ollama.
pub struct Ollama {
    client: reqwest::Client,
    address: Url,
    model: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    message: ChatMessage,
    #[serde(default)]
    done_reason: Option<String>,
}

#[derive(Deserialize)]
struct ChatMessage {
    #[serde(default)]
    content: String,
}

#[derive(Deserialize)]
struct ModelList {
    models: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    name: String,
}

#[derive(Deserialize)]
struct ErrorResponse {
    #[serde(default)]
    error: String,
}

impl Ollama {
    pub fn new(address: &str, model: &str) -> Result<Self, AssistantError> {
        let (url, fixed) = validate(address)?;
        let mut client_builder = reqwest::Client::builder()
            .connect_timeout(client::CONNECT_TIMEOUT)
            .timeout(TIMEOUT)
            // A redirect could lead from https to http and send the mail text
            // on in the clear. Ollama does not redirect.
            .redirect(reqwest::redirect::Policy::none());
        if let (Some(name), Some(destination)) = (url.host_str(), fixed) {
            // Never go to this machine through a proxy from the environment.
            client_builder = client_builder.resolve(name, destination).no_proxy();
        }
        Ok(Self {
            client: client::client(client_builder)?,
            address: url,
            model: model.to_owned(),
        })
    }

    /// The models this Ollama knows (`/api/tags`), by name. For the choice
    /// in the settings.
    pub async fn models(&self) -> Result<Vec<String>, AssistantError> {
        let response = self
            .client
            .get(self.target_path("api/tags"))
            .send()
            .await
            .map_err(|error| self.network_error(&error))?;
        let status = response.status();
        if !status.is_success() {
            return Err(AssistantError::Service {
                status: status.as_u16(),
            });
        }
        let list: ModelList = response
            .json()
            .await
            .map_err(|_| AssistantError::Unusable {
                reason: mail_texts::ai_ollama_models_unreadable().into(),
            })?;
        let mut names: Vec<String> = list.models.into_iter().map(|entry| entry.name).collect();
        names.sort();
        Ok(names)
    }

    fn target_path(&self, target_path: &str) -> Url {
        // `join` only replaces the (empty) path of the validated address.
        self.address
            .join(target_path)
            .unwrap_or_else(|_| self.address.clone())
    }

    fn display_address(&self) -> String {
        self.address.as_str().trim_end_matches('/').to_owned()
    }

    fn network_error(&self, error: &reqwest::Error) -> AssistantError {
        if error.is_timeout() {
            AssistantError::Timeout {
                seconds: TIMEOUT.as_secs(),
            }
        } else if error.is_connect() {
            AssistantError::OllamaUnreachable {
                address: self.display_address(),
            }
        } else {
            AssistantError::Network {
                reason: mail_texts::ai_ollama_at(self.display_address()),
            }
        }
    }
}

#[async_trait]
impl Source for Ollama {
    async fn run(&self, action: &Action, mail: &MailContent) -> Result<Suggestion, AssistantError> {
        let request = prepare(action, mail)?;
        let mut payload = json!({
            "model": self.model,
            "messages": [
                { "role": "system", "content": request.system },
                { "role": "user", "content": request.user },
            ],
            "format": request.schema,
            "stream": false,
            "truncate": false,
            "shift": false,
        });
        // Own text comes back line by line; thinking first makes one wait ten
        // times as long for the same corrections (qwen3:8b, 23.12.2026).
        // Choosing a folder gets no better by it either, only slower (5 s
        // instead of 0.3 s, same day).
        // Models that cannot think accept the switch (gemma3:12b, same day).
        if matches!(
            action.kind(),
            ActionKind::Proofread | ActionKind::Rephrase | ActionKind::Folder
        ) {
            payload["think"] = json!(false);
        }
        // Small models often close the list after the salutation, and what
        // comes back looks like a finished reply (qwen3:8b, 24.12.2026: 6 of
        // 33 replies). Ollama enforces the least number of entries while
        // generating; Anthropic's schema does not know it, hence only here.
        if action.kind() == ActionKind::Reply {
            let field = action.kind().field();
            payload["format"]["properties"][field]["minItems"] = json!(MIN_REPLY_PARTS);
        }
        let char_count = request.system.chars().count() + request.user.chars().count();
        let prompt_tokens = char_count / CHARS_PER_TOKEN;
        let answer_tokens = match action.kind() {
            // Own text comes back about as long as it went in.
            ActionKind::Proofread | ActionKind::Rephrase => ANSWER_TOKENS.max(prompt_tokens),
            _ => ANSWER_TOKENS,
        };
        let mut context = context_for(prompt_tokens + answer_tokens);
        let response = loop {
            payload["options"] = json!({ "num_ctx": context });
            tracing::debug!(model = %self.model, kind = ?action.kind(), context, "Request to Ollama");
            let response = self
                .client
                .post(self.target_path("api/chat"))
                .header(CONTENT_TYPE, "application/json")
                .body(payload.to_string())
                .send()
                .await
                .map_err(|error| self.network_error(&error))?;
            if response.status() != reqwest::StatusCode::BAD_REQUEST {
                break response;
            }
            let text = response
                .json::<ErrorResponse>()
                .await
                .map(|f| f.error)
                .unwrap_or_default();
            let Some(refusal) = refusal(&text) else {
                return Err(AssistantError::Service { status: 400 });
            };
            // Denser text than estimated: once more, with the number Ollama
            // named. Not a retry of a failure — nothing was computed yet. If
            // less is available than asked for, that is all the model holds.
            let larger = match refusal.tokens {
                Some((_, available)) if available < context as usize => context,
                Some((needed, _)) => context_for(needed + answer_tokens),
                None => MAX_CONTEXT,
            };
            if larger <= context {
                return Err(too_long(char_count, refusal));
            }
            context = larger;
        };

        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            // Ollama says `{"error":"model 'x' not found"}` (measured with
            // 0.20.6). Any other 404 is a different service on the port.
            let text = response
                .json::<ErrorResponse>()
                .await
                .map(|f| f.error)
                .unwrap_or_default();
            return Err(if text.contains("not found") && text.contains("model") {
                AssistantError::ModelNotLoaded {
                    model: self.model.clone(),
                }
            } else {
                AssistantError::Service { status: 404 }
            });
        }
        if !status.is_success() {
            return Err(AssistantError::Service {
                status: status.as_u16(),
            });
        }
        let response: ChatResponse = response.json().await.map_err(|error| {
            if error.is_timeout() {
                self.network_error(&error)
            } else {
                AssistantError::Unusable {
                    reason: mail_texts::ai_ollama_unreadable().into(),
                }
            }
        })?;
        match response.done_reason.as_deref() {
            Some("stop") | None => {}
            Some("length") => return Err(AssistantError::Truncated),
            Some(_) => {
                return Err(AssistantError::Unusable {
                    reason: mail_texts::ai_model_stopped().into(),
                });
            }
        }
        Ok(mail_assistant::validate(action, &response.message.content)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_grows_in_steps_up_to_the_limit() {
        for (tokens, context) in [
            (0, 8_192),
            (8_192, 8_192),
            (8_193, 16_384),
            (20_000, 32_768),
            (32_769, 49_152),
            (1_000_000, 49_152),
        ] {
            assert_eq!(context_for(tokens), context, "{tokens}");
        }
    }

    fn hint_for(address: &str) -> Option<AddressHint> {
        validate_ollama_address(address).expect(address).hint
    }

    #[test]
    fn this_machine_without_hint() {
        for (address, stored) in [
            ("http://127.0.0.1:11434", "http://127.0.0.1:11434"),
            ("http://127.0.0.1:11434/", "http://127.0.0.1:11434"),
            (" http://localhost:11434 ", "http://localhost:11434"),
            ("http://LOCALHOST:8080", "http://localhost:8080"),
            ("http://[::1]:11434", "http://[::1]:11434"),
            ("http://127.0.0.2:11434", "http://127.0.0.2:11434"),
        ] {
            assert_eq!(
                validate_ollama_address(address),
                Ok(OllamaAddress {
                    address: stored.into(),
                    hint: None
                }),
                "{address}"
            );
        }
    }

    #[test]
    fn vpn_address_with_vpn_hint() {
        for address in [
            "http://100.64.0.1:11434",
            "http://100.97.56.232:11434",
            "http://100.127.255.254",
        ] {
            assert_eq!(
                hint_for(address),
                Some(AddressHint::UnencryptedProbablyVpn),
                "{address}"
            );
        }
        // Just outside 100.64.0.0/10.
        for address in ["http://100.63.255.255:11434", "http://100.128.0.1:11434"] {
            assert_eq!(
                hint_for(address),
                Some(AddressHint::Unencrypted),
                "{address}"
            );
        }
    }

    #[test]
    fn lan_and_internet_over_http_get_the_hint() {
        for address in [
            "http://192.168.178.5:11434",
            "http://10.0.0.1:11434",
            "http://ollama.example.org:11434",
            "http://203.0.113.7:11434",
            "http://localhost.example.org:11434",
            "http://[2001:db8::1]:11434",
        ] {
            assert_eq!(
                hint_for(address),
                Some(AddressHint::Unencrypted),
                "{address}"
            );
        }
        assert_eq!(
            AddressHint::Unencrypted.to_string(),
            "Unverschlüsselt: Der Mailtext geht lesbar durchs Netz. Im VPN (z. B. NetBird/WireGuard) verschlüsselt das VPN."
        );
    }

    #[test]
    fn https_without_hint() {
        for address in [
            "https://ollama.example.org",
            "https://203.0.113.7:8443",
            "https://100.64.0.1",
        ] {
            assert_eq!(hint_for(address), None, "{address}");
        }
        assert_eq!(
            validate_ollama_address("https://ollama.example.org:443/").map(|a| a.address),
            Ok("https://ollama.example.org".into())
        );
    }

    #[test]
    fn invalid_address_builds_no_ollama() {
        for broken in [
            "http://ich:pw@127.0.0.1:11434",
            "http://127.0.0.1:11434/api",
            "http://127.0.0.1:11434/?x=1",
            "http://127.0.0.1:11434/#a",
            "ftp://127.0.0.1:11434",
            "127.0.0.1:11434",
            "http://",
            "",
        ] {
            assert!(
                matches!(
                    validate_ollama_address(broken),
                    Err(AssistantError::InvalidAddress { .. })
                ),
                "{broken}"
            );
        }
    }

    #[test]
    fn a_foreign_address_builds_a_source() {
        assert!(Ollama::new("http://192.168.178.5:11434", "llama3.1:8b").is_ok());
        assert!(Ollama::new("https://ollama.example.org", "llama3.1:8b").is_ok());
    }
}
