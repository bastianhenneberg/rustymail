//! Ein schon laufendes Ollama, auf diesem Rechner, im VPN, im Netz oder im
//! Internet — die Adresse gibt der Mensch ein, gesperrt wird keine
//! (Bastian, 22.12.2026: „Wir sperren nichts für die Nutzer.“).
//!
//! Die App startet Ollama nicht, installiert nichts und lädt kein Modell
//! herunter (`/api/pull` gibt es hier nicht). Gefragt wird über
//! `POST /api/chat` mit dem Schema im Feld `format` — Ollama erzwingt damit
//! die Form beim Erzeugen. Die Modelle für die Einstellungen kommen aus
//! `GET /api/tags` (API-Beschreibung: docs/api.md im Ollama-Repo).
//!
//! **Verschlüsselung.** Ollama selbst spricht kein TLS. `https://` wird voll
//! unterstützt (rustls mit ring, Zertifikat geprüft, ohne Schalter zum
//! Abschalten) — für ein Ollama hinter einem Reverse-Proxy. Bei `http://`
//! außerhalb dieses Rechners zeigt die Einstellung einen sachlichen
//! [`Adresshinweis`], keine Sperre. Ein eigenes Verschlüsseln oberhalb von
//! HTTP gibt es nicht: Der Weg ist https über einen Proxy oder ein VPN.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use async_trait::async_trait;
use mail_assistant::{Action, MailContent, Suggestion};
use reqwest::Url;
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use serde_json::json;

use crate::{AssistantError, Source, client, prepare};

/// Ein lokales Modell auf einer geteilten Grafikkarte ist langsam, und beim
/// ersten Aufruf nach einer Pause lädt Ollama es erst in den Speicher.
const TIMEOUT: Duration = Duration::from_secs(300);

/// Was die Einstellung zu einer Ollama-Adresse sagt. Ein Hinweis, keine
/// Sperre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressHint {
    /// `http://` zu einem anderen Rechner.
    Unencrypted,
    /// `http://` zu einer Adresse aus 100.64.0.0/10, wie sie NetBird und
    /// Tailscale vergeben: vermutlich über ein VPN, das den Weg verschlüsselt.
    UnencryptedProbablyVpn,
}

impl std::fmt::Display for AddressHint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unencrypted => {
                "Unverschlüsselt: Der Mailtext geht lesbar durchs Netz. Im VPN (z. B. NetBird/WireGuard) verschlüsselt das VPN."
            }
            Self::UnencryptedProbablyVpn => {
                "Unverschlüsselt, aber vermutlich über VPN (Adresse aus 100.64.0.0/10): Das VPN verschlüsselt den Weg."
            }
        })
    }
}

/// Eine geprüfte Ollama-Adresse, so wie sie gespeichert wird, mit dem
/// Hinweis für die Einstellung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OllamaAddress {
    /// Ohne `/` am Ende, z. B. `http://127.0.0.1:11434`.
    pub address: String,
    pub hint: Option<AddressHint>,
}

/// Prüft eine Adresse für Ollama: `http` oder `https`, ein Rechner, ohne
/// Anmeldedaten, Pfad, Abfrage oder Anker. Jeder Rechner ist erlaubt.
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

/// Die IP-Adresse, wenn der Rechner als IP angegeben ist (IPv6 in `[…]`).
fn ip(url: &Url) -> Option<IpAddr> {
    let host = url.host_str()?;
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

/// 100.64.0.0/10 (RFC 6598), von NetBird und Tailscale genutzt.
fn vpn(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}

/// Gibt die Adresse zurück und, für `localhost`, das feste Ziel 127.0.0.1.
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
    // `localhost` wird nicht nachgeschlagen, sondern fest auf 127.0.0.1
    // gelegt: Ein Eintrag in /etc/hosts lenkt ihn sonst um.
    let fixed = localhost(&url).then(|| SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
    Ok((url, fixed))
}

/// Eine Quelle, die ein laufendes Ollama fragt.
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
            // Eine Weiterleitung könnte von https auf http führen und den
            // Mailtext offen weiterschicken. Ollama leitet nicht weiter.
            .redirect(reqwest::redirect::Policy::none());
        if let (Some(name), Some(destination)) = (url.host_str(), fixed) {
            // Zu diesem Rechner nie über einen Proxy aus der Umgebung.
            client_builder = client_builder.resolve(name, destination).no_proxy();
        }
        Ok(Self {
            client: client::client(client_builder)?,
            address: url,
            model: model.to_owned(),
        })
    }

    /// Die Modelle, die dieses Ollama kennt (`/api/tags`), nach Namen. Für
    /// die Auswahl in den Einstellungen.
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
                reason: "die Modellliste von Ollama ist nicht lesbar".into(),
            })?;
        let mut names: Vec<String> = list.models.into_iter().map(|entry| entry.name).collect();
        names.sort();
        Ok(names)
    }

    fn target_path(&self, target_path: &str) -> Url {
        // `join` ersetzt nur den (leeren) Pfad der geprüften Adresse.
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
                reason: format!("Ollama unter {}", self.display_address()),
            }
        }
    }
}

#[async_trait]
impl Source for Ollama {
    async fn run(&self, action: &Action, mail: &MailContent) -> Result<Suggestion, AssistantError> {
        let request = prepare(action, mail)?;
        let payload = json!({
            "model": self.model,
            "messages": [
                { "role": "system", "content": request.system },
                { "role": "user", "content": request.user },
            ],
            "format": request.schema,
            "stream": false,
        });
        tracing::debug!(model = %self.model, kind = ?action.kind(), "Anfrage an Ollama");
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
            // Ollama sagt `{"error":"model 'x' not found"}` (gemessen mit
            // 0.20.6). Ein anderer 404 ist ein anderer Dienst auf dem Port.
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
                    reason: "die Antwort von Ollama ist nicht lesbar".into(),
                }
            }
        })?;
        match response.done_reason.as_deref() {
            Some("stop") | None => {}
            Some("length") => return Err(AssistantError::Truncated),
            Some(_) => {
                return Err(AssistantError::Unusable {
                    reason: "das Modell hat unerwartet aufgehört".into(),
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
        // Knapp außerhalb von 100.64.0.0/10.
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
