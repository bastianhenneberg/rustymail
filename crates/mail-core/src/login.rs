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

use crate::account::{MailProtocol, NewAccount, keyring_id};
use crate::core::{Core, now_ms, read_connection_settings, store_error};
use crate::error::{CoreError, Result};
use crate::event::Event;
use crate::info::Health;
use crate::registration::{LOGIN_TIMEOUT, Provider, ProviderProfile};

/// So lange vor dem Ablauf wird schon erneuert. Ein Token, das beim Absenden
/// noch gilt und beim Ankommen nicht mehr, kostet eine abgelehnte Anmeldung.
const LEAD_TIME: Duration = Duration::from_secs(5 * 60);

/// Wie der Zustand „Anmeldung nötig" in der Spalte `gesundheit` steht.
pub(crate) const LOGIN_REQUIRED: &str = "anmeldung-noetig";

/// Was dem Menschen dazu gesagt wird. Die Gründe der Anbieter
/// („AADSTS70043: The refresh token …") helfen ihm nicht; sie stehen im
/// Protokoll.
pub const LOGIN_REQUIRED_TEXT: &str =
    "Der Zugriff auf dieses Konto ist abgelaufen oder wurde widerrufen. Bitte neu anmelden.";

/// Eine begonnene Anmeldung.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct BrowserLogin {
    /// Im Browser des Systems öffnen — nicht in einem eingebetteten: Google
    /// lehnt den ab, und der Nutzer sähe nicht, wem er sein Passwort gibt.
    pub address: String,
    /// Steht als `state` in der Rückkehr-Adresse. Wer auf sie wartet, erkennt
    /// daran, welche gemeint ist.
    pub id: String,
}

impl BrowserLogin {
    /// Ob `adresse` die Rückkehr zu genau dieser Anmeldung ist. Für Hüllen,
    /// die auf einem offenen Port lauschen: Was sonst noch anklopft, soll die
    /// Anmeldung nicht beenden.
    pub fn is_meant(&self, address: &str) -> bool {
        oauth::parse_callback(address).is_some_and(|callback| callback.state == self.id)
    }
}

/// Das Ergebnis einer Anmeldung.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct LoginResult {
    pub account_id: String,
    /// `false`, wenn es das Konto schon gab und nur der Zugriff erneuert wurde.
    pub new: bool,
    /// Ob Posteingang und Postausgang die Anmeldung auch annehmen.
    pub health: Health,
}

struct Pending {
    provider: Provider,
    redirect: String,
    pkce: Pkce,
    account_id: Option<String>,
    since: Instant,
}

struct Access {
    token: String,
    /// Wanduhr, nicht `Instant`: Die monotone Uhr steht unter Linux im Schlaf
    /// still, und nach einer Nacht gälte das Token von gestern noch als frisch.
    expires_at: SystemTime,
    /// Geholt, weil der Server das vorige abgelehnt hat. Lehnt er auch dieses
    /// ab, liegt es nicht am Token — sonst holte der Takt jede Minute ein neues.
    after_rejection: bool,
}

#[derive(Default)]
struct TokenState {
    access: Option<Access>,
    /// Der Anbieter will den Menschen sehen. Bis zur neuen Anmeldung wird er
    /// nicht mehr gefragt.
    refused: bool,
}

/// Der Anteil des Kerns an den Browser-Anmeldungen.
#[derive(Default)]
pub(crate) struct Logins {
    pending: Mutex<HashMap<String, Pending>>,
    /// Eine asynchrone Sperre je Konto, über die Erneuerung hinweg gehalten:
    /// Abgleich, Klingel und Senden fragen gleichzeitig, und es soll trotzdem
    /// nur EINE Erneuerung geben.
    token: Mutex<HashMap<String, Arc<tokio::sync::Mutex<TokenState>>>>,
    #[cfg(feature = "test-support")]
    fallback: Mutex<HashMap<Provider, ProviderProfile>>,
}

fn lock<T>(lock: &Mutex<T>) -> Result<MutexGuard<'_, T>> {
    lock.lock().map_err(|_| CoreError::Store {
        reason: "Sperre der Anmeldungen vergiftet".into(),
    })
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Beginnt eine Anmeldung im Browser.
    ///
    /// `umleitung` ist die Adresse, an die der Anbieter den Browser
    /// zurückschickt — auf dem Desktop aus `Anbieter::umleitung`. Mit
    /// `konto_id` wird ein bestehendes Konto neu angemeldet, ohne entsteht
    /// beim Abschliessen ein neues.
    ///
    /// Fehlt dieser Fassung die Registrierung beim Anbieter, ist das ein
    /// `Fehler::Eingabe`, dessen Text so auf den Schirm kann.
    pub async fn begin_login(
        &self,
        provider: Provider,
        redirect: String,
        account_id: Option<String>,
    ) -> Result<BrowserLogin> {
        let profile = self.provider_profile(provider)?;
        if profile.oauth.id.is_empty() {
            return Err(CoreError::InvalidInput {
                reason: format!(
                    "Die Anmeldung mit {0} ist in dieser Fassung noch nicht eingerichtet: \
                     RustyMail ist bei {0} noch nicht registriert.",
                    provider.name()
                ),
            });
        }
        let suggestion = match &account_id {
            Some(account_id) => {
                Some(read_connection_settings(&self.account_row(account_id)?)?.username)
            }
            None => None,
        };
        let pkce = Pkce::new()?;
        let id = oauth::random_token()?;
        let address =
            oauth::authorization_url(&profile.oauth, &redirect, &id, &pkce, suggestion.as_deref())?;

        let mut pending = lock(&self.logins.pending)?;
        pending.retain(|_, entry| entry.since.elapsed() < LOGIN_TIMEOUT);
        pending.insert(
            id.clone(),
            Pending {
                provider,
                redirect,
                pkce,
                account_id,
                since: Instant::now(),
            },
        );
        Ok(BrowserLogin { address, id })
    }

    /// Schliesst die Anmeldung ab: `rueckkehr` ist die vollständige Adresse,
    /// mit der der Browser zurückkam. Legt das Konto an oder erneuert seinen
    /// Zugriff und prüft danach die Verbindung.
    pub async fn finish_login(&self, callback: String) -> Result<LoginResult> {
        let unknown = || CoreError::LoginRejected {
            reason: "Diese Rückkehr gehört zu keiner laufenden Anmeldung. Bitte neu beginnen."
                .into(),
        };
        let callback = oauth::parse_callback(&callback).ok_or_else(unknown)?;
        // Herausnehmen, nicht nachsehen: Jede Anmeldung gilt einmal.
        let pending = lock(&self.logins.pending)?
            .remove(&callback.state)
            .filter(|pending| pending.since.elapsed() < LOGIN_TIMEOUT)
            .ok_or_else(unknown)?;
        let code = match callback.response {
            AuthorizationResponse::Code(code) => code,
            AuthorizationResponse::Cancelled => {
                return Err(CoreError::InvalidInput {
                    reason: "Die Anmeldung wurde abgebrochen.".into(),
                });
            }
            AuthorizationResponse::Error(reason) => {
                return Err(CoreError::LoginRejected { reason });
            }
        };

        let profile = self.provider_profile(pending.provider)?;
        let response =
            oauth::exchange_code(&profile.oauth, &code, &pending.redirect, &pending.pkce).await?;
        let (Some(person), Some(refresh)) = (&response.person, &response.refresh_token) else {
            return Err(CoreError::LoginRejected {
                reason: format!(
                    "{} hat keinen dauerhaften Zugriff erteilt. Bitte noch einmal anmelden.",
                    pending.provider.name()
                ),
            });
        };
        let connection = profile.connection(pending.provider, person);

        let existing = match pending.account_id {
            Some(account_id) => {
                let row = self.account_row(&account_id)?;
                let previous = read_connection_settings(&row)?;
                // Ein anderes Konto unter dem alten Namen: Der Bestand auf
                // diesem Gerät gehörte dann jemand anderem.
                if !previous.username.eq_ignore_ascii_case(&connection.username) {
                    return Err(CoreError::InvalidInput {
                        reason: format!(
                            "Im Browser wurde {} angemeldet, dieses Konto gehört aber zu {}. \
                             Bitte mit {1} anmelden — oder für {0} ein neues Konto hinzufügen.",
                            person.address, row.address
                        ),
                    });
                }
                Some(account_id)
            }
            None => self.account_with(pending.provider, &connection.username)?,
        };

        let new = existing.is_none();
        let account_id = match existing {
            Some(account_id) => account_id,
            None => {
                self.create_account(NewAccount {
                    label: person.address.clone(),
                    address: person.address.clone(),
                    sender_name: None,
                    protocol: MailProtocol::Imap,
                    connection,
                    secret: refresh.clone(),
                })
                .await?
            }
        };
        {
            let state = self.token_state(&account_id)?;
            let mut state = state.lock().await;
            if !new {
                self.keyring
                    .write(self.keyring_slot(&account_id)?, refresh.clone())?;
            }
            *state = TokenState {
                access: Some(access_from(&response, false)),
                refused: false,
            };
        }
        self.forget_backend(&account_id);
        tracing::info!(%account_id, new, provider = pending.provider.name(), "im Browser angemeldet");

        let health = self.check_connection(account_id.clone()).await?;
        Ok(LoginResult {
            account_id,
            new,
            health,
        })
    }
}

/// Was nicht über die FFI-Grenze geht.
impl Core {
    pub(crate) fn provider_profile(&self, provider: Provider) -> Result<ProviderProfile> {
        #[cfg(feature = "test-support")]
        if let Some(profile) = lock(&self.logins.fallback)?.get(&provider) {
            return Ok(profile.clone());
        }
        Ok(ProviderProfile::for_provider(provider))
    }

    /// Stellt einen nachgeahmten Anbieter an die Stelle des echten. Nur im
    /// Test-Bau vorhanden.
    #[cfg(feature = "test-support")]
    pub fn replace_provider(
        &self,
        provider: Provider,
        change: impl FnOnce(&mut ProviderProfile),
    ) -> Result<()> {
        let mut profile = ProviderProfile::for_provider(provider);
        change(&mut profile);
        lock(&self.logins.fallback)?.insert(provider, profile);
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
    pub(crate) fn load_test_provider(&self, dir: &std::path::Path) {
        let env = std::env::var("RUSTYMAIL_TESTANBIETER").ok();
        self.test_provider_from(dir, env);
    }

    #[cfg(feature = "test-support")]
    pub fn test_provider_from(&self, dir: &std::path::Path, env: Option<String>) {
        #[derive(serde::Deserialize)]
        struct TestProvider {
            #[serde(rename = "dienst")]
            service: String,
            imap: (String, u16),
            smtp: (String, u16),
            #[serde(rename = "benutzer")]
            username: Option<String>,
        }
        let file = dir.join("testanbieter.json");
        let Some(text) = env
            .filter(|text| !text.trim().is_empty())
            .or_else(|| std::fs::read_to_string(&file).ok())
        else {
            return;
        };
        let details: TestProvider = match serde_json::from_str(&text) {
            Ok(details) => details,
            Err(error) => {
                tracing::error!(%error, "Testanbieter nicht lesbar");
                return;
            }
        };
        for provider in [Provider::Google, Provider::Microsoft] {
            let replaced = self.replace_provider(provider, |profile| {
                profile.oauth.id = "test-kennung".to_owned();
                profile.oauth.authorization_endpoint = format!("{}/anmelden", details.service);
                profile.oauth.token_endpoint = format!("{}/token", details.service);
                profile.imap = details.imap.clone();
                profile.smtp = details.smtp.clone();
                profile.smtp_personal = None;
                profile.username = details.username.clone();
            });
            if let Err(error) = replaced {
                tracing::error!(%error, "Testanbieter nicht eingesetzt");
            }
        }
        tracing::warn!(service = %details.service, "Browser-Anmeldung geht an den Testanbieter");
    }

    /// Die Tokenquelle für das Backend eines Kontos. Hält den Kern nur
    /// schwach: Der Kern hält die Backends, und im Kreis gäbe ihn niemand frei.
    pub(crate) fn token_source(&self, account_id: &str) -> Arc<dyn TokenSource> {
        Arc::new(AccountTokenSource {
            core: self.self_ref.clone(),
            account_id: account_id.to_owned(),
        })
    }

    /// Ob zuletzt klar war, dass nur eine neue Anmeldung hilft.
    pub(crate) async fn refused(&self, account_id: &str) -> bool {
        match self.token_state(account_id) {
            Ok(state) => state.lock().await.refused,
            Err(_) => false,
        }
    }

    pub(crate) fn forget_token(&self, account_id: &str) {
        if let Ok(mut token) = lock(&self.logins.token) {
            token.remove(account_id);
        }
    }

    fn token_state(&self, account_id: &str) -> Result<Arc<tokio::sync::Mutex<TokenState>>> {
        Ok(lock(&self.logins.token)?
            .entry(account_id.to_owned())
            .or_default()
            .clone())
    }

    fn keyring_slot(&self, account_id: &str) -> Result<String> {
        Ok(self
            .account_row(account_id)?
            .keyring_id
            .unwrap_or_else(|| keyring_id(account_id)))
    }

    fn account_with(&self, provider: Provider, username: &str) -> Result<Option<String>> {
        let rows = self.store()?.accounts().map_err(store_error)?;
        Ok(rows
            .into_iter()
            .find(|row| {
                read_connection_settings(row).is_ok_and(|connection| {
                    connection.provider == Some(provider)
                        && connection.username.eq_ignore_ascii_case(username)
                })
            })
            .map(|row| row.id))
    }

    /// Ein Zugriffstoken, das noch eine Weile gilt; erneuert es bei Bedarf.
    ///
    /// `abgelehnt` ist das Token, das der Server eben nicht genommen hat.
    /// Dafür gibt es genau einmal ein neues und danach `None`.
    async fn access_token(
        &self,
        account_id: &str,
        rejected: Option<&str>,
    ) -> Result<Option<String>> {
        let state = self.token_state(account_id)?;
        let mut state = state.lock().await;
        if state.refused {
            return Err(log_in_again());
        }
        let mut after_rejection = false;
        if let Some(access) = &state.access {
            // Wurde ein ÄLTERES Token abgelehnt, hat inzwischen schon jemand
            // erneuert, und das jetzige ist die Antwort.
            after_rejection = rejected == Some(access.token.as_str());
            if after_rejection && access.after_rejection {
                return Ok(None);
            }
            if !after_rejection && access.expires_at > SystemTime::now() + LEAD_TIME {
                return Ok(Some(access.token.clone()));
            }
        }

        let connection = read_connection_settings(&self.account_row(account_id)?)?;
        let provider = connection.provider.ok_or_else(log_in_again)?;
        let slot = self.keyring_slot(account_id)?;
        let Some(refresh) = self.keyring.read(slot.clone())? else {
            return Err(self.refuse(account_id, &mut state, "kein Token im Tresor"));
        };
        let profile = self.provider_profile(provider)?;
        let response = match oauth::refresh(&profile.oauth, &refresh).await {
            Ok(response) => response,
            Err(ProtocolError::LoginRejected(reason)) => {
                return Err(self.refuse(account_id, &mut state, &reason));
            }
            Err(error) => return Err(error.into()),
        };
        // Microsoft gibt bei jeder Erneuerung ein neues Refresh-Token aus. Das
        // alte gilt noch eine Weile, deshalb ist ein klemmender Tresor hier
        // kein Grund, die Anmeldung scheitern zu lassen. Ist das Konto
        // inzwischen entfernt, bleibt auch im Tresor nichts zurück.
        if let Some(new) = response
            .refresh_token
            .as_ref()
            .filter(|new| **new != refresh)
            && self.account_row(account_id).is_ok()
            && let Err(error) = self.keyring.write(slot, new.clone())
        {
            tracing::warn!(%account_id, %error, "neues Refresh-Token nicht abgelegt");
        }
        tracing::debug!(%account_id, after_rejection, "Zugriffstoken erneuert");
        let access = access_from(&response, after_rejection);
        let token = access.token.clone();
        state.access = Some(access);
        Ok(Some(token))
    }

    /// Merkt sich, dass nur eine neue Anmeldung hilft, und sagt es der
    /// Oberfläche — sonst stünde ein Konto still, ohne dass jemand es merkt.
    fn refuse(&self, account_id: &str, state: &mut TokenState, reason: &str) -> CoreError {
        tracing::warn!(%account_id, %reason, "Zugriff nicht erneuert — Anmeldung nötig");
        state.refused = true;
        state.access = None;
        let saved = self.store().and_then(|store| {
            store
                .save_health(account_id, LOGIN_REQUIRED, now_ms())
                .map_err(store_error)
        });
        if let Err(error) = saved {
            tracing::warn!(%account_id, %error, "Zustand nicht gespeichert");
        }
        self.listener.on_event(Event::AccountHealth {
            account_id: account_id.to_owned(),
            health: Health::LoginRequired {
                reason: LOGIN_REQUIRED_TEXT.to_owned(),
            },
        });
        log_in_again()
    }
}

fn log_in_again() -> CoreError {
    CoreError::LoginRejected {
        reason: LOGIN_REQUIRED_TEXT.into(),
    }
}

fn access_from(response: &TokenResponse, after_rejection: bool) -> Access {
    Access {
        token: response.access_token.clone(),
        expires_at: SystemTime::now() + response.expires_in,
        after_rejection,
    }
}

struct AccountTokenSource {
    core: Weak<Core>,
    account_id: String,
}

impl AccountTokenSource {
    async fn fetch(&self, rejected: Option<&str>) -> mail_proto::Result<Option<String>> {
        let core = self
            .core
            .upgrade()
            .ok_or_else(|| ProtocolError::Unreachable("der Kern ist beendet".to_owned()))?;
        core.access_token(&self.account_id, rejected)
            .await
            .map_err(|error| match error {
                CoreError::LoginRejected { reason } => ProtocolError::LoginRejected(reason),
                CoreError::Unreachable { reason } => ProtocolError::Unreachable(reason),
                CoreError::Unexpected { reason } => ProtocolError::Unexpected(reason),
                other => ProtocolError::Unreachable(other.to_string()),
            })
    }
}

#[async_trait]
impl TokenSource for AccountTokenSource {
    async fn token(&self) -> mail_proto::Result<String> {
        self.fetch(None)
            .await?
            .ok_or_else(|| ProtocolError::LoginRejected(LOGIN_REQUIRED_TEXT.to_owned()))
    }

    async fn after_rejection(&self, rejected: &str) -> mail_proto::Result<Option<String>> {
        self.fetch(Some(rejected)).await
    }
}
