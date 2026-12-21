//! nanohive, wie der Dienst es erreicht: HTTP mit JSON auf einem Unix-Socket
//! (nanohive, `spec/channel/openapi.json`).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use mail_proto::tls::{Vertrauen, http_klient, mit_ursachen};
use reqwest::header::RETRY_AFTER;
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// So lange darf eine Antwort dauern. Die Frage nach Aktionen wartet die
/// Hälfte davon.
pub const ANTWORT_FRIST: Duration = Duration::from_secs(60);
const AUF_AKTIONEN_WARTEN: u64 = 30;

/// Pause, wenn nanohive nicht da ist, und wenn es scheitert, ohne zu sagen,
/// wie lange.
const NICHT_DA: Duration = Duration::from_secs(1);
const SCHEITERT: Duration = Duration::from_secs(5);

/// So viele Zeichen nimmt nanohive als Grund.
const GRUND_HOECHSTENS: usize = 500;

pub struct Nanohive {
    klient: reqwest::Client,
    erreichbar: AtomicBool,
}

/// Was nanohive über den Kanal sagt, soweit es hier zählt.
#[derive(Debug, Deserialize)]
pub struct Kanal {
    pub max_text_bytes: usize,
    /// Begonnen, und niemand sagte, wie es ausging.
    pub begun: Vec<Aktion>,
}

/// Eine freigegebene Aktion.
#[derive(Debug, Clone, Deserialize)]
pub struct Aktion {
    pub id: String,
    /// Der Name des Kontos bei nanohive.
    pub account: String,
    /// Die Id der Mail, zu der sie gehört.
    pub message: String,
    pub action: String,
    #[serde(default)]
    pub fields: Value,
}

#[derive(Deserialize)]
struct Aktionen {
    actions: Vec<Aktion>,
}

/// Wie nanohive ein Konto führt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kontostand {
    Gut,
    AnmeldungNoetig,
    Unerreichbar,
}

impl Kontostand {
    pub fn wort(self) -> &'static str {
        match self {
            Self::Gut => "ok",
            Self::AnmeldungNoetig => "login_needed",
            Self::Unerreichbar => "unreachable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fortschritt {
    Begonnen,
    Erledigt,
    /// Es ist sicher nichts geschehen.
    Gescheitert,
    /// Niemand weiß es. Ein Mensch sieht nach.
    Unklar,
}

impl Fortschritt {
    fn wort(self) -> &'static str {
        match self {
            Self::Begonnen => "started",
            Self::Erledigt => "done",
            Self::Gescheitert => "failed",
            Self::Unklar => "unknown",
        }
    }
}

/// Was EIN Versuch ergab, eine Nachricht zu übergeben.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Uebergabe {
    Genommen,
    ZuGross,
    /// nanohive nimmt sie so nie.
    Abgelehnt(String),
    /// Dieselbe Nachricht nach dieser Pause noch einmal.
    Spaeter {
        pause: Duration,
        /// Ob nanohive sie trotzdem haben kann.
        vielleicht_da: bool,
    },
}

struct Antwort {
    status: StatusCode,
    koerper: Vec<u8>,
}

enum Versuch {
    Antwort(Antwort),
    /// nanohive hat gerade keinen Platz oder scheitert.
    Voll {
        pause: Duration,
        vielleicht_da: bool,
    },
    /// Keine Antwort. `vielleicht_da`: Ob die Anfrage ankam, ist offen. Sonst
    /// kam nicht einmal eine Verbindung zustande.
    Verloren {
        vielleicht_da: bool,
    },
}

impl Nanohive {
    pub fn neu(socket: &Path) -> Result<Self, String> {
        let bauer = reqwest::Client::builder()
            .unix_socket(socket)
            .redirect(reqwest::redirect::Policy::none())
            // Eine gemerkte Verbindung überlebt keinen Neustart von nanohive
            // und kostete dann eine verlorene Antwort.
            .pool_max_idle_per_host(0)
            .timeout(ANTWORT_FRIST);
        Ok(Self {
            klient: http_klient(Vertrauen::Plattform, bauer)?,
            erreichbar: AtomicBool::new(false),
        })
    }

    /// Ob die letzte Anfrage eine Antwort bekam.
    pub fn erreichbar(&self) -> bool {
        self.erreichbar.load(Ordering::Relaxed)
    }

    pub async fn kanal(&self) -> Kanal {
        self.hoeren("/v0").await
    }

    /// Die freigegebenen Aktionen. Wartet eine Weile, wenn es keine gibt.
    pub async fn aktionen(&self) -> Vec<Aktion> {
        let pfad = format!("/v0/actions?wait={AUF_AKTIONEN_WARTEN}");
        self.hoeren::<Aktionen>(&pfad).await.actions
    }

    pub async fn konto_melden(&self, konto: &str, adresse: &str, stand: Kontostand) {
        let bezeichnung: String = adresse.chars().take(200).collect();
        let gesagt = json!({ "label": bezeichnung, "state": stand.wort() });
        let pfad = format!("/v0/accounts/{konto}");
        let (antwort, _) = self.rufen(Method::PUT, &pfad, Some(&gesagt)).await;
        if !antwort.status.is_success() {
            tracing::error!(konto, status = %antwort.status, grund = warum(&antwort.koerper),
                "nanohive nimmt das Konto nicht an");
        }
    }

    /// Versucht EINMAL, eine Nachricht zu übergeben. Das Wiederholen liegt
    /// beim Aufrufer: Er fragt dazwischen, ob das Konto noch an ist.
    pub async fn uebergeben(&self, konto: &str, id: &str, nachricht: &Value) -> Uebergabe {
        let pfad = format!("/v0/accounts/{konto}/messages/{id}");
        match self.versuchen(Method::PUT, &pfad, Some(nachricht)).await {
            Versuch::Verloren { vielleicht_da } => Uebergabe::Spaeter {
                pause: NICHT_DA,
                vielleicht_da,
            },
            Versuch::Voll {
                pause,
                vielleicht_da,
            } => Uebergabe::Spaeter {
                pause,
                vielleicht_da,
            },
            Versuch::Antwort(Antwort { status, koerper }) => match status {
                StatusCode::CREATED | StatusCode::OK => Uebergabe::Genommen,
                StatusCode::PAYLOAD_TOO_LARGE => Uebergabe::ZuGross,
                _ => {
                    Uebergabe::Abgelehnt(format!("nanohive lehnt ab: {status} {}", warum(&koerper)))
                }
            },
        }
    }

    /// Meldet, dass `aktion` beginnt. Nur bei `true` darf sie geschehen.
    pub async fn beginnen(&self, aktion: &Aktion) -> bool {
        match self
            .aktion_melden(aktion, Fortschritt::Begonnen, None)
            .await
        {
            (StatusCode::NO_CONTENT, _) => true,
            // Das erste Wort kam vielleicht an, nur die Antwort ging
            // verloren. Dann ist sie begonnen, und geschehen ist noch nichts.
            (StatusCode::CONFLICT, true) => {
                let begonnen = self.kanal().await.begun;
                begonnen.iter().any(|begonnene| begonnene.id == aktion.id)
            }
            _ => false,
        }
    }

    pub async fn beenden(&self, aktion: &Aktion, wie: Fortschritt, grund: Option<&str>) {
        let (status, _) = self.aktion_melden(aktion, wie, grund).await;
        if !status.is_success() {
            tracing::error!(aktion = aktion.id, ?wie, %status,
                "nanohive nimmt nicht an, wie die Aktion ausging");
        }
    }

    /// Der Status der Antwort, und ob davor eine verloren ging.
    async fn aktion_melden(
        &self,
        aktion: &Aktion,
        wie: Fortschritt,
        grund: Option<&str>,
    ) -> (StatusCode, bool) {
        let mut gesagt = json!({ "state": wie.wort() });
        if let Some(grund) = grund {
            gesagt["reason"] = grund
                .chars()
                .take(GRUND_HOECHSTENS)
                .collect::<String>()
                .into();
        }
        let pfad = format!("/v0/actions/{}/state", aktion.id);
        let (antwort, verloren) = self.rufen(Method::PUT, &pfad, Some(&gesagt)).await;
        (antwort.status, verloren)
    }

    /// Fragt, bis eine verständliche Antwort kommt.
    async fn hoeren<T: DeserializeOwned>(&self, pfad: &str) -> T {
        loop {
            let (antwort, _) = self.rufen(Method::GET, pfad, None).await;
            let Antwort { status, koerper } = antwort;
            match serde_json::from_slice(&koerper) {
                Ok(gehoert) if status.is_success() => return gehoert,
                _ => {
                    tracing::error!(pfad, %status, grund = warum(&koerper),
                        "unverständliche Antwort von nanohive");
                    tokio::time::sleep(SCHEITERT).await;
                }
            }
        }
    }

    /// Fragt, bis nanohive antwortet und Platz hat. Sagt dazu, ob unterwegs
    /// eine Antwort verloren ging.
    async fn rufen(&self, art: Method, pfad: &str, koerper: Option<&Value>) -> (Antwort, bool) {
        let mut verloren = false;
        loop {
            let pause = match self.versuchen(art.clone(), pfad, koerper).await {
                Versuch::Antwort(antwort) => return (antwort, verloren),
                Versuch::Voll { pause, .. } => pause,
                Versuch::Verloren { .. } => {
                    verloren = true;
                    NICHT_DA
                }
            };
            tokio::time::sleep(pause).await;
        }
    }

    async fn versuchen(&self, art: Method, pfad: &str, koerper: Option<&Value>) -> Versuch {
        let mut anfrage = self.klient.request(art, format!("http://nanohive{pfad}"));
        if let Some(koerper) = koerper {
            anfrage = anfrage.json(koerper);
        }
        let antworten = async {
            let antwort = anfrage.send().await?;
            let status = antwort.status();
            let pause = antwort
                .headers()
                .get(RETRY_AFTER)
                .and_then(|wert| wert.to_str().ok()?.trim().parse().ok())
                .map(Duration::from_secs);
            Ok::<_, reqwest::Error>((status, pause, antwort.bytes().await?.to_vec()))
        };
        match antworten.await {
            Ok((status, pause, _)) if status.is_server_error() => {
                self.da(true, "");
                let pause = pause.unwrap_or(SCHEITERT).max(NICHT_DA);
                tracing::warn!(%status, ?pause, "nanohive hat gerade keinen Platz");
                Versuch::Voll {
                    pause,
                    // Der Vertrag sagt es nur für 503 zu: „Keep it and send it
                    // again“.
                    vielleicht_da: status != StatusCode::SERVICE_UNAVAILABLE,
                }
            }
            Ok((status, _, koerper)) => {
                self.da(true, "");
                Versuch::Antwort(Antwort { status, koerper })
            }
            Err(fehler) => {
                self.da(false, &mit_ursachen(&fehler));
                Versuch::Verloren {
                    vielleicht_da: !fehler.is_connect(),
                }
            }
        }
    }

    /// Schreibt nur ins Protokoll, wenn es sich ändert: Versucht wird jede
    /// Sekunde.
    fn da(&self, jetzt: bool, grund: &str) {
        if self.erreichbar.swap(jetzt, Ordering::Relaxed) != jetzt {
            if jetzt {
                tracing::info!("nanohive ist erreichbar");
            } else {
                tracing::warn!(grund, "nanohive ist nicht erreichbar, weiter jede Sekunde");
            }
        }
    }
}

/// Was nanohive beanstandet (RFC 9457).
fn warum(koerper: &[u8]) -> String {
    serde_json::from_slice::<Value>(koerper)
        .ok()
        .and_then(|problem| Some(problem.get("detail")?.as_str()?.to_owned()))
        .unwrap_or_default()
}
