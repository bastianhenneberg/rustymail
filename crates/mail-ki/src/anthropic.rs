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
use mail_assistent::{Auftrag, Auftragsart, Mailinhalt, Vorschlag};
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue, RETRY_AFTER};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};

use crate::{Assistentfehler, Quelle, klient, vorbereiten};

/// Die Adresse der API.
const API: &str = "https://api.anthropic.com";

/// Die API-Version, nach deren Doku die Anfrage gebaut ist.
const API_VERSION: &str = "2026-10-21";

/// Bis die ganze Antwort da ist. Ohne Streaming muss die Frist eine volle
/// Antwort abdecken; [`HOECHSTENS_TOKEN`] bei grob 100 Token je Sekunde
/// sind rund 160 Sekunden. Länger wartet niemand vor einem Knopf.
const FRIST: Duration = Duration::from_secs(180);

/// `max_tokens` — eine Obergrenze, keine Vorgabe: Bezahlt wird, was das
/// Modell schreibt. Denken zählt mit; zu knapp schnitte es die Antwort ab.
/// 16.000 ist die Empfehlung ohne Streaming.
const HOECHSTENS_TOKEN: u32 = 16_000;

/// Eine Quelle, die Claude über die Messages-API fragt.
pub struct Anthropic {
    klient: reqwest::Client,
    adresse: Url,
    modell: String,
}

/// Ohne Schlüssel: Der steckt nur in den Kopfzeilen des Klienten.
impl fmt::Debug for Anthropic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Anthropic")
            .field("adresse", &self.adresse.as_str())
            .field("modell", &self.modell)
            .finish_non_exhaustive()
    }
}

// --- Die Anfrage, wie die API sie erwartet --------------------------------

#[derive(Serialize)]
struct Anfrage<'a> {
    model: &'a str,
    max_tokens: u32,
    system: &'a str,
    messages: [Nachricht<'a>; 1],
    output_config: Ausgabe,
}

#[derive(Serialize)]
struct Nachricht<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Serialize)]
struct Ausgabe {
    format: Format,
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<&'static str>,
}

#[derive(Serialize)]
struct Format {
    #[serde(rename = "type")]
    art: &'static str,
    schema: serde_json::Value,
}

// --- Die Antwort ----------------------------------------------------------

#[derive(Deserialize)]
struct Antwort {
    #[serde(default)]
    content: Vec<Block>,
    #[serde(default)]
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    art: String,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct Fehlerhuelle {
    error: Fehlerinhalt,
}

#[derive(Deserialize)]
struct Fehlerinhalt {
    #[serde(rename = "type", default)]
    art: String,
    #[serde(default)]
    details: Option<Fehlerdetails>,
}

#[derive(Deserialize)]
struct Fehlerdetails {
    #[serde(default)]
    error_code: Option<String>,
}

impl Anthropic {
    /// Bastians Wahl vom 22.12.2026, in den Einstellungen änderbar.
    pub const VORGABEMODELL: &'static str = "claude-sonnet-5-5";

    pub fn neu(schluessel: &str, modell: &str) -> Result<Self, Assistentfehler> {
        Self::bauen(schluessel, modell, API)
    }

    /// Wie [`neu`](Self::neu), gegen eine andere Adresse — für Attrappen in
    /// Tests. `http` nur auf diesem Rechner, sonst ginge der Schlüssel
    /// unverschlüsselt hinaus.
    pub fn mit_adresse(
        schluessel: &str,
        modell: &str,
        adresse: &str,
    ) -> Result<Self, Assistentfehler> {
        let erlaubt = adresse.starts_with("https://")
            || ["http://127.0.0.1:", "http://[::1]:", "http://localhost:"]
                .iter()
                .any(|lokal| adresse.starts_with(lokal));
        if !erlaubt {
            return Err(Assistentfehler::Einrichtung {
                grund: "unverschlüsselt nur zu diesem Rechner".into(),
            });
        }
        Self::bauen(schluessel, modell, adresse)
    }

    fn bauen(schluessel: &str, modell: &str, adresse: &str) -> Result<Self, Assistentfehler> {
        let schluessel = schluessel.trim();
        if schluessel.is_empty() {
            return Err(Assistentfehler::KeinSchluessel);
        }
        // Der Fehler von `from_str` nennt den Wert nicht, aber sicher ist
        // sicher: eigener Text.
        let mut wert =
            HeaderValue::from_str(schluessel).map_err(|_| Assistentfehler::Einrichtung {
                grund: "der API-Schlüssel enthält Zeichen, die in keine Kopfzeile passen".into(),
            })?;
        wert.set_sensitive(true);
        let mut koepfe = HeaderMap::new();
        koepfe.insert("x-api-key", wert);
        koepfe.insert("anthropic-version", HeaderValue::from_static(API_VERSION));
        let adresse = Url::parse(adresse).map_err(|_| Assistentfehler::Einrichtung {
            grund: "die Adresse der API ist ungültig".into(),
        })?;
        let bauer = reqwest::Client::builder()
            .default_headers(koepfe)
            .connect_timeout(klient::VERBINDEN)
            .timeout(FRIST)
            // Eine Weiterleitung nähme den Schlüssel mit zu einer anderen
            // Adresse. Die API leitet nicht weiter.
            .redirect(reqwest::redirect::Policy::none());
        Ok(Self {
            klient: klient::klient(bauer)?,
            adresse,
            modell: modell.to_owned(),
        })
    }

    fn fehler_aus_status(
        &self,
        status: StatusCode,
        koepfe: &HeaderMap,
        koerper: &[u8],
    ) -> Assistentfehler {
        // Nur Art und Code werden gelesen, nie die Meldung: Sie ist für
        // Menschen und könnte sich ändern (und Teile der Anfrage zitieren).
        let inhalt = serde_json::from_slice::<Fehlerhuelle>(koerper)
            .ok()
            .map(|h| h.error);
        let art = inhalt.as_ref().map(|i| i.art.as_str()).unwrap_or_default();
        let code = inhalt
            .as_ref()
            .and_then(|i| i.details.as_ref())
            .and_then(|d| d.error_code.as_deref())
            .unwrap_or_default();
        match (status.as_u16(), art) {
            (401, _) | (_, "authentication_error") => Assistentfehler::SchluesselAbgelehnt,
            (402, _) | (_, "billing_error") => Assistentfehler::KeinGuthaben,
            (429, _) if code.ends_with("spend_limit_reached") => Assistentfehler::KeinGuthaben,
            (429, _) => Assistentfehler::ZuVieleAnfragen {
                erneut_in_s: koepfe
                    .get(RETRY_AFTER)
                    .and_then(|wert| wert.to_str().ok())
                    .and_then(|text| text.trim().parse::<u64>().ok()),
            },
            (404, _) => Assistentfehler::ModellNichtGefunden {
                modell: self.modell.clone(),
            },
            (status, _) => Assistentfehler::Dienst { status },
        }
    }

    fn netzfehler(fehler: &reqwest::Error) -> Assistentfehler {
        // Der Text eines reqwest-Fehlers nennt die Adresse, nie Kopfzeilen;
        // wir nehmen ihn trotzdem nicht, damit nichts Fremdes durchrutscht.
        if fehler.is_timeout() {
            Assistentfehler::Zeitueberschreitung {
                sekunden: FRIST.as_secs(),
            }
        } else {
            Assistentfehler::Netz {
                grund: "Anthropic ist nicht erreichbar".into(),
            }
        }
    }
}

#[async_trait]
impl Quelle for Anthropic {
    async fn bearbeiten(
        &self,
        auftrag: &Auftrag,
        mail: &Mailinhalt,
    ) -> Result<Vorschlag, Assistentfehler> {
        let anfrage = vorbereiten(auftrag, mail)?;
        // Zusammenfassen und Einsortieren sind kurz und klar umrissen: `low`
        // überspringt das Denken bei einfachen Fällen und hält die Wartezeit
        // nach dem Knopfdruck klein. Eine Antwort schreibt sich für einen
        // Menschen, da gilt die Vorgabe des Modells (Sonnet 5.5: `high`).
        let effort = match anfrage.art {
            Auftragsart::Zusammenfassen | Auftragsart::Ordner => Some("low"),
            Auftragsart::Antworten => None,
        };
        let koerper = Anfrage {
            model: &self.modell,
            max_tokens: HOECHSTENS_TOKEN,
            system: &anfrage.system,
            messages: [Nachricht {
                role: "user",
                content: &anfrage.nutzer,
            }],
            output_config: Ausgabe {
                format: Format {
                    art: "json_schema",
                    schema: anfrage.schema,
                },
                effort,
            },
        };
        let koerper = serde_json::to_vec(&koerper).map_err(|_| Assistentfehler::Einrichtung {
            grund: "die Anfrage ließ sich nicht schreiben".into(),
        })?;

        tracing::debug!(modell = %self.modell, art = ?auftrag.art(), "Anfrage an Anthropic");
        let ziel = self
            .adresse
            .join("v1/messages")
            .map_err(|_| Assistentfehler::Einrichtung {
                grund: "die Adresse der API ist ungültig".into(),
            })?;
        let antwort = self
            .klient
            .post(ziel)
            .header(CONTENT_TYPE, "application/json")
            .body(koerper)
            .send()
            .await
            .map_err(|fehler| Self::netzfehler(&fehler))?;
        let status = antwort.status();
        let koepfe = antwort.headers().clone();
        let inhalt = antwort
            .bytes()
            .await
            .map_err(|fehler| Self::netzfehler(&fehler))?;
        if !status.is_success() {
            let fehler = self.fehler_aus_status(status, &koepfe, &inhalt);
            tracing::debug!(status = status.as_u16(), "Anthropic hat abgewiesen");
            return Err(fehler);
        }

        let antwort: Antwort =
            serde_json::from_slice(&inhalt).map_err(|_| Assistentfehler::Unbrauchbar {
                grund: "die Antwort von Anthropic ist nicht lesbar".into(),
            })?;
        match antwort.stop_reason.as_deref() {
            Some("end_turn") => {}
            Some("refusal") => return Err(Assistentfehler::Abgelehnt),
            Some("max_tokens") => return Err(Assistentfehler::Abgebrochen),
            _ => {
                return Err(Assistentfehler::Unbrauchbar {
                    grund: "das Modell hat unerwartet aufgehört".into(),
                });
            }
        }
        // Denkblöcke (bei Sonnet 5.5 standardmäßig leer) zählen nicht.
        let text: String = antwort
            .content
            .iter()
            .filter(|block| block.art == "text")
            .map(|block| block.text.as_str())
            .collect();
        Ok(mail_assistent::pruefen(auftrag, &text)?)
    }
}
