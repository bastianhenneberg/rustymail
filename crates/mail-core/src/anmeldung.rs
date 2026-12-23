//! Anmelden im Browser und die Token danach.
//!
//! **Der Schnitt zur Plattform.** Der Kern liefert die Adresse für den Browser
//! (`anmeldung_beginnen`) und nimmt die Adresse entgegen, mit der der Browser
//! zurückkommt (`anmeldung_abschliessen`). Dazwischen lauscht auf allen drei
//! Plattformen derselbe `Rueckweg` kurz auf dem eigenen Gerät (RFC 8252 §7.3);
//! die Hülle öffnet nur den Browser und reicht die Adresse weiter.
//!
//! **Wo was liegt.** Im Tresor steht bei diesen Konten das Refresh-Token — das
//! Dauerhafte. Das Zugriffstoken (eine Stunde) gibt es nur hier im Speicher;
//! in die Datenbank kommt keines von beiden.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant, SystemTime};

use async_trait::async_trait;
use mail_proto::oauth::{self, AuthorizationResponse, Pkce, TokenResponse};
use mail_proto::{ProtocolError, TokenSource};

use crate::ansicht::Gesundheit;
use crate::ereignis::Ereignis;
use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{Kern, jetzt_ms, speicherfehler, verbindungsdaten_lesen};
use crate::konto::{Kontoentwurf, Protokoll, tresor_kennung};
use crate::registrierung::{ANMELDUNG_FRIST, Anbieter, Anbieterprofil};

/// So lange vor dem Ablauf wird schon erneuert. Ein Token, das beim Absenden
/// noch gilt und beim Ankommen nicht mehr, kostet eine abgelehnte Anmeldung.
const VORLAUF: Duration = Duration::from_secs(5 * 60);

/// Wie der Zustand „Anmeldung nötig" in der Spalte `gesundheit` steht.
pub(crate) const ANMELDUNG_NOETIG: &str = "anmeldung-noetig";

/// Was dem Menschen dazu gesagt wird. Die Gründe der Anbieter
/// („AADSTS70043: The refresh token …") helfen ihm nicht; sie stehen im
/// Protokoll.
pub const ANMELDUNG_NOETIG_TEXT: &str =
    "Der Zugriff auf dieses Konto ist abgelaufen oder wurde widerrufen. Bitte neu anmelden.";

/// Eine begonnene Anmeldung.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Browseranmeldung {
    /// Im Browser des Systems öffnen — nicht in einem eingebetteten: Google
    /// lehnt den ab, und der Nutzer sähe nicht, wem er sein Passwort gibt.
    pub adresse: String,
    /// Steht als `state` in der Rückkehr-Adresse. Wer auf sie wartet, erkennt
    /// daran, welche gemeint ist.
    pub kennung: String,
}

impl Browseranmeldung {
    /// Ob `adresse` die Rückkehr zu genau dieser Anmeldung ist. Für Hüllen,
    /// die auf einem offenen Port lauschen: Was sonst noch anklopft, soll die
    /// Anmeldung nicht beenden.
    pub fn gemeint(&self, adresse: &str) -> bool {
        oauth::parse_callback(adresse).is_some_and(|rueckkehr| rueckkehr.state == self.kennung)
    }
}

/// Das Ergebnis einer Anmeldung.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Angemeldet {
    pub konto_id: String,
    /// `false`, wenn es das Konto schon gab und nur der Zugriff erneuert wurde.
    pub neu: bool,
    /// Ob Posteingang und Postausgang die Anmeldung auch annehmen.
    pub gesundheit: Gesundheit,
}

struct Offen {
    anbieter: Anbieter,
    umleitung: String,
    pkce: Pkce,
    konto_id: Option<String>,
    seit: Instant,
}

struct Zugriff {
    token: String,
    /// Wanduhr, nicht `Instant`: Die monotone Uhr steht unter Linux im Schlaf
    /// still, und nach einer Nacht gälte das Token von gestern noch als frisch.
    laeuft_ab: SystemTime,
    /// Geholt, weil der Server das vorige abgelehnt hat. Lehnt er auch dieses
    /// ab, liegt es nicht am Token — sonst holte der Takt jede Minute ein neues.
    nach_ablehnung: bool,
}

#[derive(Default)]
struct Tokenstand {
    zugriff: Option<Zugriff>,
    /// Der Anbieter will den Menschen sehen. Bis zur neuen Anmeldung wird er
    /// nicht mehr gefragt.
    abgewiesen: bool,
}

/// Der Anteil des Kerns an den Browser-Anmeldungen.
#[derive(Default)]
pub(crate) struct Anmeldungen {
    offen: Mutex<HashMap<String, Offen>>,
    /// Eine asynchrone Sperre je Konto, über die Erneuerung hinweg gehalten:
    /// Abgleich, Klingel und Senden fragen gleichzeitig, und es soll trotzdem
    /// nur EINE Erneuerung geben.
    token: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Tokenstand>>>>,
    #[cfg(feature = "test-support")]
    ersatz: Mutex<HashMap<Anbieter, Anbieterprofil>>,
}

fn sperren<T>(sperre: &Mutex<T>) -> Ergebnis<MutexGuard<'_, T>> {
    sperre.lock().map_err(|_| Fehler::Speicher {
        grund: "Sperre der Anmeldungen vergiftet".into(),
    })
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Beginnt eine Anmeldung im Browser.
    ///
    /// `umleitung` ist die Adresse, an die der Anbieter den Browser
    /// zurückschickt — auf dem Desktop aus `Anbieter::umleitung`. Mit
    /// `konto_id` wird ein bestehendes Konto neu angemeldet, ohne entsteht
    /// beim Abschliessen ein neues.
    ///
    /// Fehlt dieser Fassung die Registrierung beim Anbieter, ist das ein
    /// `Fehler::Eingabe`, dessen Text so auf den Schirm kann.
    pub async fn anmeldung_beginnen(
        &self,
        anbieter: Anbieter,
        umleitung: String,
        konto_id: Option<String>,
    ) -> Ergebnis<Browseranmeldung> {
        let profil = self.anbieterprofil(anbieter)?;
        if profil.oauth.id.is_empty() {
            return Err(Fehler::Eingabe {
                grund: format!(
                    "Die Anmeldung mit {0} ist in dieser Fassung noch nicht eingerichtet: \
                     RustyMail ist bei {0} noch nicht registriert.",
                    anbieter.name()
                ),
            });
        }
        let vorschlag = match &konto_id {
            Some(konto_id) => Some(verbindungsdaten_lesen(&self.konto_zeile(konto_id)?)?.benutzer),
            None => None,
        };
        let pkce = Pkce::new()?;
        let kennung = oauth::random_token()?;
        let adresse = oauth::authorization_url(
            &profil.oauth,
            &umleitung,
            &kennung,
            &pkce,
            vorschlag.as_deref(),
        )?;

        let mut offen = sperren(&self.anmeldungen.offen)?;
        offen.retain(|_, eintrag| eintrag.seit.elapsed() < ANMELDUNG_FRIST);
        offen.insert(
            kennung.clone(),
            Offen {
                anbieter,
                umleitung,
                pkce,
                konto_id,
                seit: Instant::now(),
            },
        );
        Ok(Browseranmeldung { adresse, kennung })
    }

    /// Schliesst die Anmeldung ab: `rueckkehr` ist die vollständige Adresse,
    /// mit der der Browser zurückkam. Legt das Konto an oder erneuert seinen
    /// Zugriff und prüft danach die Verbindung.
    pub async fn anmeldung_abschliessen(&self, rueckkehr: String) -> Ergebnis<Angemeldet> {
        let unbekannt = || Fehler::AnmeldungAbgelehnt {
            grund: "Diese Rückkehr gehört zu keiner laufenden Anmeldung. Bitte neu beginnen."
                .into(),
        };
        let rueckkehr = oauth::parse_callback(&rueckkehr).ok_or_else(unbekannt)?;
        // Herausnehmen, nicht nachsehen: Jede Anmeldung gilt einmal.
        let offen = sperren(&self.anmeldungen.offen)?
            .remove(&rueckkehr.state)
            .filter(|offen| offen.seit.elapsed() < ANMELDUNG_FRIST)
            .ok_or_else(unbekannt)?;
        let code = match rueckkehr.response {
            AuthorizationResponse::Code(code) => code,
            AuthorizationResponse::Cancelled => {
                return Err(Fehler::Eingabe {
                    grund: "Die Anmeldung wurde abgebrochen.".into(),
                });
            }
            AuthorizationResponse::Error(grund) => return Err(Fehler::AnmeldungAbgelehnt { grund }),
        };

        let profil = self.anbieterprofil(offen.anbieter)?;
        let antwort =
            oauth::exchange_code(&profil.oauth, &code, &offen.umleitung, &offen.pkce).await?;
        let (Some(person), Some(erneuerung)) = (&antwort.person, &antwort.refresh_token) else {
            return Err(Fehler::AnmeldungAbgelehnt {
                grund: format!(
                    "{} hat keinen dauerhaften Zugriff erteilt. Bitte noch einmal anmelden.",
                    offen.anbieter.name()
                ),
            });
        };
        let verbindung = profil.verbindung(offen.anbieter, person);

        let vorhanden = match offen.konto_id {
            Some(konto_id) => {
                let zeile = self.konto_zeile(&konto_id)?;
                let bisher = verbindungsdaten_lesen(&zeile)?;
                // Ein anderes Konto unter dem alten Namen: Der Bestand auf
                // diesem Gerät gehörte dann jemand anderem.
                if !bisher.benutzer.eq_ignore_ascii_case(&verbindung.benutzer) {
                    return Err(Fehler::Eingabe {
                        grund: format!(
                            "Im Browser wurde {} angemeldet, dieses Konto gehört aber zu {}. \
                             Bitte mit {1} anmelden — oder für {0} ein neues Konto hinzufügen.",
                            person.address, zeile.address
                        ),
                    });
                }
                Some(konto_id)
            }
            None => self.konto_mit(offen.anbieter, &verbindung.benutzer)?,
        };

        let neu = vorhanden.is_none();
        let konto_id = match vorhanden {
            Some(konto_id) => konto_id,
            None => {
                self.konto_anlegen(Kontoentwurf {
                    beschriftung: person.address.clone(),
                    adresse: person.address.clone(),
                    absendername: None,
                    protokoll: Protokoll::Imap,
                    verbindung,
                    geheimnis: erneuerung.clone(),
                })
                .await?
            }
        };
        {
            let stand = self.tokenstand(&konto_id)?;
            let mut stand = stand.lock().await;
            if !neu {
                self.tresor
                    .schreib(self.tresorplatz(&konto_id)?, erneuerung.clone())?;
            }
            *stand = Tokenstand {
                zugriff: Some(zugriff_aus(&antwort, false)),
                abgewiesen: false,
            };
        }
        self.backend_vergessen(&konto_id);
        tracing::info!(%konto_id, neu, anbieter = offen.anbieter.name(), "im Browser angemeldet");

        let gesundheit = self.verbindung_pruefen(konto_id.clone()).await?;
        Ok(Angemeldet {
            konto_id,
            neu,
            gesundheit,
        })
    }
}

/// Was nicht über die FFI-Grenze geht.
impl Kern {
    pub(crate) fn anbieterprofil(&self, anbieter: Anbieter) -> Ergebnis<Anbieterprofil> {
        #[cfg(feature = "test-support")]
        if let Some(profil) = sperren(&self.anmeldungen.ersatz)?.get(&anbieter) {
            return Ok(profil.clone());
        }
        Ok(Anbieterprofil::fuer(anbieter))
    }

    /// Stellt einen nachgeahmten Anbieter an die Stelle des echten. Nur im
    /// Test-Bau vorhanden.
    #[cfg(feature = "test-support")]
    pub fn anbieter_ersetzen(
        &self,
        anbieter: Anbieter,
        aendern: impl FnOnce(&mut Anbieterprofil),
    ) -> Ergebnis<()> {
        let mut profil = Anbieterprofil::fuer(anbieter);
        aendern(&mut profil);
        sperren(&self.anmeldungen.ersatz)?.insert(anbieter, profil);
        Ok(())
    }

    /// Stellt Google UND Microsoft auf einen nachgeahmten Dienst um
    /// (`docs/oauth_testanbieter.py`), wenn die Angaben dazu da sind: in der
    /// Umgebungsvariable `RUSTYMAIL_TESTANBIETER` (iOS-Oberflächentest, über
    /// `launchEnvironment`) oder in `testanbieter.json` im Datenverzeichnis
    /// (Android: `adb shell run-as …`). So braucht weder Kotlin noch Swift
    /// Testcode in der App.
    ///
    /// Nur im Test-Bau vorhanden; im ausgelieferten Programm liest niemand
    /// Variable oder Datei.
    #[cfg(feature = "test-support")]
    pub(crate) fn testanbieter_laden(&self, verzeichnis: &std::path::Path) {
        let umgebung = std::env::var("RUSTYMAIL_TESTANBIETER").ok();
        self.testanbieter_aus(verzeichnis, umgebung);
    }

    #[cfg(feature = "test-support")]
    pub fn testanbieter_aus(&self, verzeichnis: &std::path::Path, umgebung: Option<String>) {
        #[derive(serde::Deserialize)]
        struct Testanbieter {
            dienst: String,
            imap: (String, u16),
            smtp: (String, u16),
            benutzer: Option<String>,
        }
        let datei = verzeichnis.join("testanbieter.json");
        let Some(text) = umgebung
            .filter(|text| !text.trim().is_empty())
            .or_else(|| std::fs::read_to_string(&datei).ok())
        else {
            return;
        };
        let angaben: Testanbieter = match serde_json::from_str(&text) {
            Ok(angaben) => angaben,
            Err(fehler) => {
                tracing::error!(%fehler, "Testanbieter nicht lesbar");
                return;
            }
        };
        for anbieter in [Anbieter::Google, Anbieter::Microsoft] {
            let ersetzt = self.anbieter_ersetzen(anbieter, |profil| {
                profil.oauth.id = "test-kennung".to_owned();
                profil.oauth.authorization_endpoint = format!("{}/anmelden", angaben.dienst);
                profil.oauth.token_endpoint = format!("{}/token", angaben.dienst);
                profil.imap = angaben.imap.clone();
                profil.smtp = angaben.smtp.clone();
                profil.smtp_persoenlich = None;
                profil.benutzer = angaben.benutzer.clone();
            });
            if let Err(fehler) = ersetzt {
                tracing::error!(%fehler, "Testanbieter nicht eingesetzt");
            }
        }
        tracing::warn!(dienst = %angaben.dienst, "Browser-Anmeldung geht an den Testanbieter");
    }

    /// Die Tokenquelle für das Backend eines Kontos. Hält den Kern nur
    /// schwach: Der Kern hält die Backends, und im Kreis gäbe ihn niemand frei.
    pub(crate) fn tokenquelle(&self, konto_id: &str) -> Arc<dyn TokenSource> {
        Arc::new(Kontoquelle {
            kern: self.selbst.clone(),
            konto_id: konto_id.to_owned(),
        })
    }

    /// Ob zuletzt klar war, dass nur eine neue Anmeldung hilft.
    pub(crate) async fn abgewiesen(&self, konto_id: &str) -> bool {
        match self.tokenstand(konto_id) {
            Ok(stand) => stand.lock().await.abgewiesen,
            Err(_) => false,
        }
    }

    pub(crate) fn token_vergessen(&self, konto_id: &str) {
        if let Ok(mut token) = sperren(&self.anmeldungen.token) {
            token.remove(konto_id);
        }
    }

    fn tokenstand(&self, konto_id: &str) -> Ergebnis<Arc<tokio::sync::Mutex<Tokenstand>>> {
        Ok(sperren(&self.anmeldungen.token)?
            .entry(konto_id.to_owned())
            .or_default()
            .clone())
    }

    fn tresorplatz(&self, konto_id: &str) -> Ergebnis<String> {
        Ok(self
            .konto_zeile(konto_id)?
            .keyring_id
            .unwrap_or_else(|| tresor_kennung(konto_id)))
    }

    fn konto_mit(&self, anbieter: Anbieter, benutzer: &str) -> Ergebnis<Option<String>> {
        let zeilen = self.speicher()?.accounts().map_err(speicherfehler)?;
        Ok(zeilen
            .into_iter()
            .find(|zeile| {
                verbindungsdaten_lesen(zeile).is_ok_and(|verbindung| {
                    verbindung.anbieter == Some(anbieter)
                        && verbindung.benutzer.eq_ignore_ascii_case(benutzer)
                })
            })
            .map(|zeile| zeile.id))
    }

    /// Ein Zugriffstoken, das noch eine Weile gilt; erneuert es bei Bedarf.
    ///
    /// `abgelehnt` ist das Token, das der Server eben nicht genommen hat.
    /// Dafür gibt es genau einmal ein neues und danach `None`.
    async fn zugriffstoken(
        &self,
        konto_id: &str,
        abgelehnt: Option<&str>,
    ) -> Ergebnis<Option<String>> {
        let stand = self.tokenstand(konto_id)?;
        let mut stand = stand.lock().await;
        if stand.abgewiesen {
            return Err(neu_anmelden());
        }
        let mut nach_ablehnung = false;
        if let Some(zugriff) = &stand.zugriff {
            // Wurde ein ÄLTERES Token abgelehnt, hat inzwischen schon jemand
            // erneuert, und das jetzige ist die Antwort.
            nach_ablehnung = abgelehnt == Some(zugriff.token.as_str());
            if nach_ablehnung && zugriff.nach_ablehnung {
                return Ok(None);
            }
            if !nach_ablehnung && zugriff.laeuft_ab > SystemTime::now() + VORLAUF {
                return Ok(Some(zugriff.token.clone()));
            }
        }

        let verbindung = verbindungsdaten_lesen(&self.konto_zeile(konto_id)?)?;
        let anbieter = verbindung.anbieter.ok_or_else(neu_anmelden)?;
        let platz = self.tresorplatz(konto_id)?;
        let Some(erneuerung) = self.tresor.lies(platz.clone())? else {
            return Err(self.abweisen(konto_id, &mut stand, "kein Token im Tresor"));
        };
        let profil = self.anbieterprofil(anbieter)?;
        let antwort = match oauth::refresh(&profil.oauth, &erneuerung).await {
            Ok(antwort) => antwort,
            Err(ProtocolError::LoginRejected(grund)) => {
                return Err(self.abweisen(konto_id, &mut stand, &grund));
            }
            Err(fehler) => return Err(fehler.into()),
        };
        // Microsoft gibt bei jeder Erneuerung ein neues Refresh-Token aus. Das
        // alte gilt noch eine Weile, deshalb ist ein klemmender Tresor hier
        // kein Grund, die Anmeldung scheitern zu lassen. Ist das Konto
        // inzwischen entfernt, bleibt auch im Tresor nichts zurück.
        if let Some(neu) = antwort
            .refresh_token
            .as_ref()
            .filter(|neu| **neu != erneuerung)
            && self.konto_zeile(konto_id).is_ok()
            && let Err(fehler) = self.tresor.schreib(platz, neu.clone())
        {
            tracing::warn!(%konto_id, %fehler, "neues Refresh-Token nicht abgelegt");
        }
        tracing::debug!(%konto_id, nach_ablehnung, "Zugriffstoken erneuert");
        let zugriff = zugriff_aus(&antwort, nach_ablehnung);
        let token = zugriff.token.clone();
        stand.zugriff = Some(zugriff);
        Ok(Some(token))
    }

    /// Merkt sich, dass nur eine neue Anmeldung hilft, und sagt es der
    /// Oberfläche — sonst stünde ein Konto still, ohne dass jemand es merkt.
    fn abweisen(&self, konto_id: &str, stand: &mut Tokenstand, grund: &str) -> Fehler {
        tracing::warn!(%konto_id, %grund, "Zugriff nicht erneuert — Anmeldung nötig");
        stand.abgewiesen = true;
        stand.zugriff = None;
        let gemerkt = self.speicher().and_then(|speicher| {
            speicher
                .save_health(konto_id, ANMELDUNG_NOETIG, jetzt_ms())
                .map_err(speicherfehler)
        });
        if let Err(fehler) = gemerkt {
            tracing::warn!(%konto_id, %fehler, "Zustand nicht gespeichert");
        }
        self.hoerer.hoere(Ereignis::KontoZustand {
            konto_id: konto_id.to_owned(),
            gesundheit: Gesundheit::AnmeldungNoetig {
                grund: ANMELDUNG_NOETIG_TEXT.to_owned(),
            },
        });
        neu_anmelden()
    }
}

fn neu_anmelden() -> Fehler {
    Fehler::AnmeldungAbgelehnt {
        grund: ANMELDUNG_NOETIG_TEXT.into(),
    }
}

fn zugriff_aus(antwort: &TokenResponse, nach_ablehnung: bool) -> Zugriff {
    Zugriff {
        token: antwort.access_token.clone(),
        laeuft_ab: SystemTime::now() + antwort.expires_in,
        nach_ablehnung,
    }
}

struct Kontoquelle {
    kern: Weak<Kern>,
    konto_id: String,
}

impl Kontoquelle {
    async fn holen(&self, abgelehnt: Option<&str>) -> mail_proto::Result<Option<String>> {
        let kern = self
            .kern
            .upgrade()
            .ok_or_else(|| ProtocolError::Unreachable("der Kern ist beendet".to_owned()))?;
        kern.zugriffstoken(&self.konto_id, abgelehnt)
            .await
            .map_err(|fehler| match fehler {
                Fehler::AnmeldungAbgelehnt { grund } => ProtocolError::LoginRejected(grund),
                Fehler::NichtErreichbar { grund } => ProtocolError::Unreachable(grund),
                Fehler::Unerwartet { grund } => ProtocolError::Unexpected(grund),
                sonstige => ProtocolError::Unreachable(sonstige.to_string()),
            })
    }
}

#[async_trait]
impl TokenSource for Kontoquelle {
    async fn token(&self) -> mail_proto::Result<String> {
        self.holen(None)
            .await?
            .ok_or_else(|| ProtocolError::LoginRejected(ANMELDUNG_NOETIG_TEXT.to_owned()))
    }

    async fn after_rejection(&self, abgelehnt: &str) -> mail_proto::Result<Option<String>> {
        self.holen(Some(abgelehnt)).await
    }
}
