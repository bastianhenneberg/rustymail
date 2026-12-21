//! Die Anfragen an nanohive: HTTP mit JSON (`spec/openapi.json`).

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use mail_proto::tls::{Vertrauen, http_klient, mit_ursachen};
use reqwest::header::{AUTHORIZATION, HeaderValue};
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use thiserror::Error;

use crate::anzeige::auf_einer_zeile;
use crate::vorschlag::{OhneAntwort, Vorschlag};

/// nanohive läuft auf demselben Rechner. Was bis dahin nicht kam, kommt nicht.
const ANTWORT_FRIST: Duration = Duration::from_secs(20);

/// Wo nanohive hört. Immer auf diesem Rechner: Die Verbindung ist nicht
/// verschlüsselt, und der Schlüssel geht mit jeder Anfrage hinaus. Eine andere
/// Adresse lässt sich deshalb gar nicht angeben.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ort {
    /// Ein Unix-Socket.
    Socket(PathBuf),
    /// Dieser Port auf `127.0.0.1`.
    Lokal(u16),
}

/// Der Zugangsschlüssel. Steht in keiner Ausgabe, auch nicht mit `{:?}`.
#[derive(Clone)]
pub struct Schluessel(HeaderValue);

impl Schluessel {
    pub fn neu(schluessel: &str) -> Result<Self, Zugangsfehler> {
        let schluessel = schluessel.trim();
        if schluessel.is_empty() {
            return Err(Zugangsfehler::Schluessel);
        }
        let mut kopf = HeaderValue::from_str(&format!("Bearer {schluessel}"))
            .map_err(|_| Zugangsfehler::Schluessel)?;
        kopf.set_sensitive(true);
        Ok(Self(kopf))
    }
}

impl fmt::Debug for Schluessel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Schluessel(…)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Zugangsfehler {
    #[error("das ist kein Zugangsschlüssel")]
    Schluessel,
    /// Keine Verbindung. Es kam sicher nichts an.
    #[error("nanohive ist nicht erreichbar: {0}")]
    NichtDa(String),
    /// Die Anfrage ging hinaus, eine Antwort kam nicht. Ob sie wirkte, ist offen.
    #[error("nanohive hat nicht geantwortet: {0}")]
    Verloren(String),
    /// nanohive sagt nein: der Status und seine Begründung, schon anzeigbar.
    #[error("nanohive lehnt ab ({status}): {grund}")]
    Abgewiesen { status: u16, grund: String },
    /// Eine Antwort, die nicht zum Vertrag passt.
    #[error("unverständliche Antwort von nanohive: {0}")]
    Unverstaendlich(String),
}

/// Für wen der Schlüssel steht.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Client {
    /// Der Name des Schlüssels.
    pub key: String,
    /// `read`, `refuse`, `approve`, `chat`. Etwas anderes bietet niemand an.
    pub rights: Vec<String>,
}

impl Client {
    pub fn darf(&self, recht: &str) -> bool {
        self.rights.iter().any(|eines| eines == recht)
    }
}

#[derive(Debug)]
pub struct Zugang {
    klient: reqwest::Client,
    basis: String,
    schluessel: Schluessel,
}

impl Zugang {
    /// Stellt noch keine Verbindung her.
    pub fn neu(ort: &Ort, schluessel: Schluessel) -> Result<Self, Zugangsfehler> {
        let bauer = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            // Ein HTTP_PROXY aus der Umgebung bekäme sonst den Schlüssel.
            .no_proxy()
            // Eine gemerkte Verbindung überlebt keinen Neustart von nanohive
            // und kostete dann eine verlorene Antwort.
            .pool_max_idle_per_host(0)
            .timeout(ANTWORT_FRIST);
        let (bauer, basis) = match ort {
            #[cfg(unix)]
            Ort::Socket(pfad) => (
                bauer.unix_socket(pfad.as_path()),
                "http://nanohive".to_owned(),
            ),
            #[cfg(not(unix))]
            Ort::Socket(_) => {
                return Err(Zugangsfehler::NichtDa(
                    "Unix-Sockets gibt es auf diesem System nicht".to_owned(),
                ));
            }
            Ort::Lokal(port) => (bauer, format!("http://127.0.0.1:{port}")),
        };
        Ok(Self {
            klient: http_klient(Vertrauen::Plattform, bauer).map_err(Zugangsfehler::NichtDa)?,
            basis,
            schluessel,
        })
    }

    pub async fn ich(&self) -> Result<Client, Zugangsfehler> {
        self.fragen(Method::GET, "/me", None).await
    }

    /// Die Vorschläge, die auf eine Entscheidung warten, der älteste zuerst.
    pub async fn wartende(&self) -> Result<Vec<Vorschlag>, Zugangsfehler> {
        self.fragen(Method::GET, "/channel-actions?waiting=true", None)
            .await
    }

    /// Alle, auch die entschiedenen.
    pub async fn alle(&self) -> Result<Vec<Vorschlag>, Zugangsfehler> {
        self.fragen(Method::GET, "/channel-actions", None).await
    }

    /// Die Mails der letzten Woche, die kein Agent beantwortet hat.
    pub async fn ohne_antwort(&self) -> Result<Vec<OhneAntwort>, Zugangsfehler> {
        self.fragen(Method::GET, "/channel-messages", None).await
    }

    /// Lehnt `vorschlag` ab, und zwar genau den Stand, den er hier hat. Gibt
    /// zurück, was nanohive danach darüber sagt.
    pub async fn ablehnen(&self, vorschlag: &Vorschlag) -> Result<Vorschlag, Zugangsfehler> {
        let id = &vorschlag.id;
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(Zugangsfehler::Unverstaendlich(
                "ein Vorschlag mit unbrauchbarer Kennung".to_owned(),
            ));
        }
        self.fragen(
            Method::POST,
            &format!("/channel-actions/{id}/decision"),
            Some(json!({ "approve": false, "digest": vorschlag.digest })),
        )
        .await
    }

    async fn fragen<T: DeserializeOwned>(
        &self,
        art: Method,
        pfad: &str,
        koerper: Option<Value>,
    ) -> Result<T, Zugangsfehler> {
        let mut anfrage = self
            .klient
            .request(art, format!("{}{pfad}", self.basis))
            .header(AUTHORIZATION, self.schluessel.0.clone());
        if let Some(koerper) = &koerper {
            anfrage = anfrage.json(koerper);
        }
        let antwort = anfrage.send().await.map_err(|fehler| {
            let grund = mit_ursachen(&fehler);
            if fehler.is_connect() {
                Zugangsfehler::NichtDa(grund)
            } else {
                Zugangsfehler::Verloren(grund)
            }
        })?;
        let status = antwort.status();
        let inhalt = antwort
            .bytes()
            .await
            .map_err(|fehler| Zugangsfehler::Verloren(mit_ursachen(&fehler)))?;
        if status != StatusCode::OK {
            return Err(Zugangsfehler::Abgewiesen {
                status: status.as_u16(),
                grund: warum(&inhalt),
            });
        }
        serde_json::from_slice(&inhalt)
            .map_err(|fehler| Zugangsfehler::Unverstaendlich(auf_einer_zeile(&fehler.to_string())))
    }
}

/// Was nanohive beanstandet (RFC 9457).
fn warum(inhalt: &[u8]) -> String {
    serde_json::from_slice::<Value>(inhalt)
        .ok()
        .and_then(|problem| Some(auf_einer_zeile(problem.get("detail")?.as_str()?)))
        .unwrap_or_else(|| "ohne Begründung".to_owned())
}
