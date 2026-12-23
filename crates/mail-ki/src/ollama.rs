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

use crate::{Assistentfehler, Quelle, klient, vorbereiten};

/// Ein lokales Modell auf einer geteilten Grafikkarte ist langsam, und beim
/// ersten Aufruf nach einer Pause lädt Ollama es erst in den Speicher.
const FRIST: Duration = Duration::from_secs(300);

/// Was die Einstellung zu einer Ollama-Adresse sagt. Ein Hinweis, keine
/// Sperre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adresshinweis {
    /// `http://` zu einem anderen Rechner.
    Unverschluesselt,
    /// `http://` zu einer Adresse aus 100.64.0.0/10, wie sie NetBird und
    /// Tailscale vergeben: vermutlich über ein VPN, das den Weg verschlüsselt.
    UnverschluesseltVermutlichVpn,
}

impl std::fmt::Display for Adresshinweis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unverschluesselt => {
                "Unverschlüsselt: Der Mailtext geht lesbar durchs Netz. Im VPN (z. B. NetBird/WireGuard) verschlüsselt das VPN."
            }
            Self::UnverschluesseltVermutlichVpn => {
                "Unverschlüsselt, aber vermutlich über VPN (Adresse aus 100.64.0.0/10): Das VPN verschlüsselt den Weg."
            }
        })
    }
}

/// Eine geprüfte Ollama-Adresse, so wie sie gespeichert wird, mit dem
/// Hinweis für die Einstellung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ollamaadresse {
    /// Ohne `/` am Ende, z. B. `http://127.0.0.1:11434`.
    pub adresse: String,
    pub hinweis: Option<Adresshinweis>,
}

/// Prüft eine Adresse für Ollama: `http` oder `https`, ein Rechner, ohne
/// Anmeldedaten, Pfad, Abfrage oder Anker. Jeder Rechner ist erlaubt.
pub fn ollama_adresse_pruefen(adresse: &str) -> Result<Ollamaadresse, Assistentfehler> {
    let (url, _) = pruefen(adresse)?;
    let hinweis = hinweis(&url);
    Ok(Ollamaadresse {
        adresse: url.as_str().trim_end_matches('/').to_owned(),
        hinweis,
    })
}

fn hinweis(url: &Url) -> Option<Adresshinweis> {
    if url.scheme() == "https" {
        return None;
    }
    if localhost(url) {
        return None;
    }
    match ip(url) {
        Some(ip) if ip.is_loopback() => None,
        Some(IpAddr::V4(ip)) if vpn(ip) => Some(Adresshinweis::UnverschluesseltVermutlichVpn),
        _ => Some(Adresshinweis::Unverschluesselt),
    }
}

fn localhost(url: &Url) -> bool {
    url.host_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("localhost"))
}

/// Die IP-Adresse, wenn der Rechner als IP angegeben ist (IPv6 in `[…]`).
fn ip(url: &Url) -> Option<IpAddr> {
    let rechner = url.host_str()?;
    rechner
        .trim_start_matches('[')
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
fn pruefen(adresse: &str) -> Result<(Url, Option<SocketAddr>), Assistentfehler> {
    let ungueltig = || Assistentfehler::AdresseUngueltig {
        adresse: adresse.trim().to_owned(),
    };
    let url = Url::parse(adresse.trim()).map_err(|_| ungueltig())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none_or(str::is_empty)
        || !url.username().is_empty()
        || url.password().is_some()
        || !matches!(url.path(), "" | "/")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(ungueltig());
    }
    let port = url.port_or_known_default().ok_or_else(ungueltig)?;
    // `localhost` wird nicht nachgeschlagen, sondern fest auf 127.0.0.1
    // gelegt: Ein Eintrag in /etc/hosts lenkt ihn sonst um.
    let fest = localhost(&url).then(|| SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
    Ok((url, fest))
}

/// Eine Quelle, die ein laufendes Ollama fragt.
pub struct Ollama {
    klient: reqwest::Client,
    adresse: Url,
    modell: String,
}

#[derive(Deserialize)]
struct Chatantwort {
    message: Chatnachricht,
    #[serde(default)]
    done_reason: Option<String>,
}

#[derive(Deserialize)]
struct Chatnachricht {
    #[serde(default)]
    content: String,
}

#[derive(Deserialize)]
struct Modellliste {
    models: Vec<Modelleintrag>,
}

#[derive(Deserialize)]
struct Modelleintrag {
    name: String,
}

#[derive(Deserialize)]
struct Fehlerantwort {
    #[serde(default)]
    error: String,
}

impl Ollama {
    pub fn neu(adresse: &str, modell: &str) -> Result<Self, Assistentfehler> {
        let (url, fest) = pruefen(adresse)?;
        let mut bauer = reqwest::Client::builder()
            .connect_timeout(klient::VERBINDEN)
            .timeout(FRIST)
            // Eine Weiterleitung könnte von https auf http führen und den
            // Mailtext offen weiterschicken. Ollama leitet nicht weiter.
            .redirect(reqwest::redirect::Policy::none());
        if let (Some(name), Some(ziel)) = (url.host_str(), fest) {
            // Zu diesem Rechner nie über einen Proxy aus der Umgebung.
            bauer = bauer.resolve(name, ziel).no_proxy();
        }
        Ok(Self {
            klient: klient::klient(bauer)?,
            adresse: url,
            modell: modell.to_owned(),
        })
    }

    /// Die Modelle, die dieses Ollama kennt (`/api/tags`), nach Namen. Für
    /// die Auswahl in den Einstellungen.
    pub async fn modelle(&self) -> Result<Vec<String>, Assistentfehler> {
        let antwort = self
            .klient
            .get(self.pfad("api/tags"))
            .send()
            .await
            .map_err(|fehler| self.netzfehler(&fehler))?;
        let status = antwort.status();
        if !status.is_success() {
            return Err(Assistentfehler::Dienst {
                status: status.as_u16(),
            });
        }
        let liste: Modellliste =
            antwort
                .json()
                .await
                .map_err(|_| Assistentfehler::Unbrauchbar {
                    grund: "die Modellliste von Ollama ist nicht lesbar".into(),
                })?;
        let mut namen: Vec<String> = liste
            .models
            .into_iter()
            .map(|eintrag| eintrag.name)
            .collect();
        namen.sort();
        Ok(namen)
    }

    fn pfad(&self, pfad: &str) -> Url {
        // `join` ersetzt nur den (leeren) Pfad der geprüften Adresse.
        self.adresse
            .join(pfad)
            .unwrap_or_else(|_| self.adresse.clone())
    }

    fn adresse_gezeigt(&self) -> String {
        self.adresse.as_str().trim_end_matches('/').to_owned()
    }

    fn netzfehler(&self, fehler: &reqwest::Error) -> Assistentfehler {
        if fehler.is_timeout() {
            Assistentfehler::Zeitueberschreitung {
                sekunden: FRIST.as_secs(),
            }
        } else if fehler.is_connect() {
            Assistentfehler::OllamaNichtErreichbar {
                adresse: self.adresse_gezeigt(),
            }
        } else {
            Assistentfehler::Netz {
                grund: format!("Ollama unter {}", self.adresse_gezeigt()),
            }
        }
    }
}

#[async_trait]
impl Quelle for Ollama {
    async fn bearbeiten(
        &self,
        auftrag: &Action,
        mail: &MailContent,
    ) -> Result<Suggestion, Assistentfehler> {
        let anfrage = vorbereiten(auftrag, mail)?;
        let koerper = json!({
            "model": self.modell,
            "messages": [
                { "role": "system", "content": anfrage.system },
                { "role": "user", "content": anfrage.user },
            ],
            "format": anfrage.schema,
            "stream": false,
        });
        tracing::debug!(modell = %self.modell, art = ?auftrag.kind(), "Anfrage an Ollama");
        let antwort = self
            .klient
            .post(self.pfad("api/chat"))
            .header(CONTENT_TYPE, "application/json")
            .body(koerper.to_string())
            .send()
            .await
            .map_err(|fehler| self.netzfehler(&fehler))?;

        let status = antwort.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            // Ollama sagt `{"error":"model 'x' not found"}` (gemessen mit
            // 0.20.6). Ein anderer 404 ist ein anderer Dienst auf dem Port.
            let text = antwort
                .json::<Fehlerantwort>()
                .await
                .map(|f| f.error)
                .unwrap_or_default();
            return Err(if text.contains("not found") && text.contains("model") {
                Assistentfehler::ModellNichtGeladen {
                    modell: self.modell.clone(),
                }
            } else {
                Assistentfehler::Dienst { status: 404 }
            });
        }
        if !status.is_success() {
            return Err(Assistentfehler::Dienst {
                status: status.as_u16(),
            });
        }
        let antwort: Chatantwort = antwort.json().await.map_err(|fehler| {
            if fehler.is_timeout() {
                self.netzfehler(&fehler)
            } else {
                Assistentfehler::Unbrauchbar {
                    grund: "die Antwort von Ollama ist nicht lesbar".into(),
                }
            }
        })?;
        match antwort.done_reason.as_deref() {
            Some("stop") | None => {}
            Some("length") => return Err(Assistentfehler::Abgebrochen),
            Some(_) => {
                return Err(Assistentfehler::Unbrauchbar {
                    grund: "das Modell hat unerwartet aufgehört".into(),
                });
            }
        }
        Ok(mail_assistant::validate(auftrag, &antwort.message.content)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hinweis_zu(adresse: &str) -> Option<Adresshinweis> {
        ollama_adresse_pruefen(adresse).expect(adresse).hinweis
    }

    #[test]
    fn diesem_rechner_ohne_hinweis() {
        for (adresse, gespeichert) in [
            ("http://127.0.0.1:11434", "http://127.0.0.1:11434"),
            ("http://127.0.0.1:11434/", "http://127.0.0.1:11434"),
            (" http://localhost:11434 ", "http://localhost:11434"),
            ("http://LOCALHOST:8080", "http://localhost:8080"),
            ("http://[::1]:11434", "http://[::1]:11434"),
            ("http://127.0.0.2:11434", "http://127.0.0.2:11434"),
        ] {
            assert_eq!(
                ollama_adresse_pruefen(adresse),
                Ok(Ollamaadresse {
                    adresse: gespeichert.into(),
                    hinweis: None
                }),
                "{adresse}"
            );
        }
    }

    #[test]
    fn vpn_adresse_mit_vpn_hinweis() {
        for adresse in [
            "http://100.64.0.1:11434",
            "http://100.97.56.232:11434",
            "http://100.127.255.254",
        ] {
            assert_eq!(
                hinweis_zu(adresse),
                Some(Adresshinweis::UnverschluesseltVermutlichVpn),
                "{adresse}"
            );
        }
        // Knapp außerhalb von 100.64.0.0/10.
        for adresse in ["http://100.63.255.255:11434", "http://100.128.0.1:11434"] {
            assert_eq!(
                hinweis_zu(adresse),
                Some(Adresshinweis::Unverschluesselt),
                "{adresse}"
            );
        }
    }

    #[test]
    fn netz_und_internet_mit_http_bekommen_den_hinweis() {
        for adresse in [
            "http://192.168.178.5:11434",
            "http://10.0.0.1:11434",
            "http://ollama.example.org:11434",
            "http://203.0.113.7:11434",
            "http://localhost.example.org:11434",
            "http://[2001:db8::1]:11434",
        ] {
            assert_eq!(
                hinweis_zu(adresse),
                Some(Adresshinweis::Unverschluesselt),
                "{adresse}"
            );
        }
        assert_eq!(
            Adresshinweis::Unverschluesselt.to_string(),
            "Unverschlüsselt: Der Mailtext geht lesbar durchs Netz. Im VPN (z. B. NetBird/WireGuard) verschlüsselt das VPN."
        );
    }

    #[test]
    fn https_ohne_hinweis() {
        for adresse in [
            "https://ollama.example.org",
            "https://203.0.113.7:8443",
            "https://100.64.0.1",
        ] {
            assert_eq!(hinweis_zu(adresse), None, "{adresse}");
        }
        assert_eq!(
            ollama_adresse_pruefen("https://ollama.example.org:443/").map(|a| a.adresse),
            Ok("https://ollama.example.org".into())
        );
    }

    #[test]
    fn keine_adresse_wird_kein_ollama() {
        for kaputt in [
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
                    ollama_adresse_pruefen(kaputt),
                    Err(Assistentfehler::AdresseUngueltig { .. })
                ),
                "{kaputt}"
            );
        }
    }

    #[test]
    fn eine_fremde_adresse_baut_eine_quelle() {
        assert!(Ollama::neu("http://192.168.178.5:11434", "llama3.1:8b").is_ok());
        assert!(Ollama::neu("https://ollama.example.org", "llama3.1:8b").is_ok());
    }
}
