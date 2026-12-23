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
        tracing::debug!(model = %self.model, kind = ?action.kind(), "Request to Ollama");
        let response = self
            .client
            .post(self.target_path("api/chat"))
            .header(CONTENT_TYPE, "application/json")
            .body(payload.to_string())
            .send()
            .await
            .map_err(|error| self.network_error(&error))?;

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
