//! Logging in in the browser, and the tokens afterwards.
//!
//! **The cut to the platform.** The core supplies the address for the browser
//! (`begin_login`) and takes the address the browser comes back with
//! (`finish_login`). In between, on all three platforms the same
//! `LoopbackListener` briefly listens on the device itself (RFC 8252 §7.3);
//! the shell only opens the browser and passes the address on.
//!
//! **What lives where.** For these accounts the keyring holds the refresh
//! token — the lasting one. The access token (one hour) exists only here in
//! memory; neither of them goes into the database.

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

/// Refreshing starts this long before expiry. A token that is still valid
/// when sent and no longer when it arrives costs a rejected login.
const LEAD_TIME: Duration = Duration::from_secs(5 * 60);

/// How the state "Anmeldung nötig" is stored in the column `gesundheit`.
pub(crate) const LOGIN_REQUIRED: &str = "anmeldung-noetig";

/// What the person is told about it. The providers' reasons
/// ("AADSTS70043: The refresh token …") do not help them; they are in the
/// log.
pub const LOGIN_REQUIRED_TEXT: &str =
    "Der Zugriff auf dieses Konto ist abgelaufen oder wurde widerrufen. Bitte neu anmelden.";

/// A login that has been started.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct BrowserLogin {
    /// Open in the system browser — not in an embedded one: Google refuses
    /// that, and the user would not see whom they give their password to.
    pub address: String,
    /// Stands as `state` in the callback address. Whoever waits for it can
    /// tell from it which one is meant.
    pub id: String,
}

impl BrowserLogin {
    /// Whether `address` is the callback to exactly this login. For shells
    /// that listen on an open port: whatever else knocks must not end the
    /// login.
    pub fn is_meant(&self, address: &str) -> bool {
        oauth::parse_callback(address).is_some_and(|callback| callback.state == self.id)
    }
}

/// The outcome of a login.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct LoginResult {
    pub account_id: String,
    /// `false` if the account already existed and only its access was renewed.
    pub new: bool,
    /// Whether incoming and outgoing server accept the login too.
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
    /// Wall clock, not `Instant`: on Linux the monotonic clock stands still
    /// during sleep, and after a night yesterday's token would still count as
    /// fresh.
    expires_at: SystemTime,
    /// Fetched because the server rejected the previous one. If it rejects
    /// this one too, the token is not the cause — otherwise the timer would
    /// fetch a new one every minute.
    after_rejection: bool,
}

#[derive(Default)]
struct TokenState {
    access: Option<Access>,
    /// The provider wants to see the person. Until the next login it is not
    /// asked again.
    refused: bool,
}

/// The core's share of the browser logins.
#[derive(Default)]
pub(crate) struct Logins {
    pending: Mutex<HashMap<String, Pending>>,
    /// One async lock per account, held across the refresh: sync, notifier
    /// and sending ask at the same time, and there should still be only ONE
    /// refresh.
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
    /// Begins a login in the browser.
    ///
    /// `redirect` is the address the provider sends the browser back to — on
    /// the desktop from `Provider::redirect`. With `account_id` an existing
    /// account logs in again; without it, finishing creates a new one.
    ///
    /// If this version lacks the registration with the provider, that is a
    /// `CoreError::InvalidInput` whose text can go on screen as it is.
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

    /// Finishes the login: `callback` is the full address the browser came
    /// back with. Creates the account or renews its access, and then checks
    /// the connection.
    pub async fn finish_login(&self, callback: String) -> Result<LoginResult> {
        let unknown = || CoreError::LoginRejected {
            reason: "Diese Rückkehr gehört zu keiner laufenden Anmeldung. Bitte neu beginnen."
                .into(),
        };
        let callback = oauth::parse_callback(&callback).ok_or_else(unknown)?;
        // Take it out, do not just look: each login is valid once.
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
                // A different account under the old name: the contents on
                // this device would then belong to someone else.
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
        tracing::info!(%account_id, new, provider = pending.provider.name(), "logged in in the browser");

        let health = self.check_connection(account_id.clone()).await?;
        Ok(LoginResult {
            account_id,
            new,
            health,
        })
    }
}

/// What does not cross the FFI boundary.
impl Core {
    pub(crate) fn provider_profile(&self, provider: Provider) -> Result<ProviderProfile> {
        #[cfg(feature = "test-support")]
        if let Some(profile) = lock(&self.logins.fallback)?.get(&provider) {
            return Ok(profile.clone());
        }
        Ok(ProviderProfile::for_provider(provider))
    }

    /// Puts a fake provider in place of the real one. Only present in the
    /// test build.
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

    /// Switches Google AND Microsoft to a fake service
    /// (`docs/oauth_testanbieter.py`) when the details for it are there: in
    /// the environment variable `RUSTYMAIL_TESTANBIETER` (iOS UI test, via
    /// `launchEnvironment`) or in `testanbieter.json` in the data directory
    /// (Android: `adb shell run-as …`). That way neither Kotlin nor Swift
    /// needs test code in the app.
    ///
    /// Only present in the test build; in the shipped program nobody reads
    /// the variable or the file.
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
                tracing::error!(%error, "test provider not readable");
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
                tracing::error!(%error, "test provider not put in place");
            }
        }
        tracing::warn!(service = %details.service, "browser login goes to the test provider");
    }

    /// The token source for an account's backend. Holds the core only
    /// weakly: the core holds the backends, and in a cycle nobody would free
    /// it.
    pub(crate) fn token_source(&self, account_id: &str) -> Arc<dyn TokenSource> {
        Arc::new(AccountTokenSource {
            core: self.self_ref.clone(),
            account_id: account_id.to_owned(),
        })
    }

    /// Whether it was last clear that only a new login helps.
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

    /// An access token that is valid for a while yet; refreshes it if needed.
    ///
    /// `rejected` is the token the server just did not accept. For it there
    /// is a new one exactly once, and `None` after that.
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
            // If an OLDER token was rejected, someone has refreshed in the
            // meantime, and the current one is the answer.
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
        // Microsoft issues a new refresh token on every refresh. The old one
        // stays valid for a while, so a stuck keyring is no reason here to
        // let the login fail. If the account has been removed in the
        // meantime, nothing is left behind in the keyring either.
        if let Some(new) = response
            .refresh_token
            .as_ref()
            .filter(|new| **new != refresh)
            && self.account_row(account_id).is_ok()
            && let Err(error) = self.keyring.write(slot, new.clone())
        {
            tracing::warn!(%account_id, %error, "new refresh token not stored");
        }
        tracing::debug!(%account_id, after_rejection, "access token refreshed");
        let access = access_from(&response, after_rejection);
        let token = access.token.clone();
        state.access = Some(access);
        Ok(Some(token))
    }

    /// Remembers that only a new login helps, and tells the UI — otherwise an
    /// account would stand still without anyone noticing.
    fn refuse(&self, account_id: &str, state: &mut TokenState, reason: &str) -> CoreError {
        tracing::warn!(%account_id, %reason, "access not refreshed — login required");
        state.refused = true;
        state.access = None;
        let saved = self.store().and_then(|store| {
            store
                .save_health(account_id, LOGIN_REQUIRED, now_ms())
                .map_err(store_error)
        });
        if let Err(error) = saved {
            tracing::warn!(%account_id, %error, "state not saved");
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
