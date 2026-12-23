//! The providers with browser login — and the ONE place where our
//! registrations with them are kept.
//!
//! **Enter them here:** the three constants directly below this header. How
//! to get the values is described in the README under "Browser-Anmeldung".
//! An environment variable of the same name at build time takes precedence
//! (`option_env!`) — for a trial build with a different registration.
//!
//! None of the values is secret. They are in every shipped program, Google's
//! "Client-Secret" for desktop apps included; the security comes from PKCE
//! and the redirect to the own machine (RFC 8252 §8.5).

use std::time::Duration;

use mail_proto::oauth::ProviderConfig;
use serde::{Deserialize, Serialize};

use crate::account::{AuthMethod, ConnectionSettings, TlsMode};

/// Google Cloud Console → Clients → type "Desktop-App": the client ID.
const GOOGLE_ID: &str = or(option_env!("RUSTYMAIL_GOOGLE_KENNUNG"), "");
/// Same place: the "Client-Secret".
const GOOGLE_SECRET: &str = or(option_env!("RUSTYMAIL_GOOGLE_GEHEIMNIS"), "");
/// Microsoft Entra → App-Registrierungen: the "Anwendungs-ID (Client)".
const MICROSOFT_CLIENT_ID: &str = or(
    option_env!("RUSTYMAIL_MICROSOFT_KENNUNG"),
    "239b442e-39ae-41ed-a6a5-c5278165ba05",
);

const fn or(env: Option<&'static str>, registered: &'static str) -> &'static str {
    match env {
        Some(value) if !value.is_empty() => value,
        _ => registered,
    }
}

/// The tenant ID under which Microsoft keeps all personal accounts
/// (outlook.com, hotmail, live).
const MICROSOFT_PERSONAL: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

/// How long a login that has started waits for the callback.
pub(crate) const LOGIN_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// A provider where one logs in in the browser instead of with a password
/// and server details.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Provider {
    Google,
    /// Outlook.com, Hotmail and Microsoft 365.
    Microsoft,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Microsoft",
        }
    }

    /// The redirect to the own machine, for a listener on `port`.
    ///
    /// Google wants the address in digits (RFC 8252 §7.3). At Microsoft only
    /// `http://localhost` can be entered in the UI, and only there is the
    /// port ignored in the comparison.
    pub fn redirect(self, port: u16) -> String {
        match self {
            Self::Google => format!("http://127.0.0.1:{port}"),
            Self::Microsoft => format!("http://localhost:{port}"),
        }
    }
}

/// Everything the core knows about a provider: how to log in and where the
/// mailbox is.
#[derive(Debug, Clone)]
pub struct ProviderProfile {
    pub oauth: ProviderConfig,
    pub imap: (String, u16),
    pub smtp: (String, u16),
    /// The outgoing server for personal accounts, if it is a different one.
    pub smtp_personal: Option<(String, u16)>,
    /// Tests only: GreenMail does not know its users by their address.
    #[cfg(feature = "test-support")]
    pub username: Option<String>,
}

impl ProviderProfile {
    pub(crate) fn for_provider(provider: Provider) -> Self {
        let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        match provider {
            Provider::Google => Self {
                oauth: ProviderConfig {
                    id: GOOGLE_ID.to_owned(),
                    secret: (!GOOGLE_SECRET.is_empty()).then(|| GOOGLE_SECRET.to_owned()),
                    authorization_endpoint: "https://accounts.google.com/o/oauth2/v2/auth"
                        .to_owned(),
                    token_endpoint: "https://oauth2.googleapis.com/token".to_owned(),
                    scopes: "https://mail.google.com/ openid email".to_owned(),
                    required_scope: Some("https://mail.google.com/".to_owned()),
                    // Without `offline` there is no refresh token, and without
                    // `consent` only on the very first time.
                    extra_params: vec![pair("access_type", "offline"), pair("prompt", "consent")],
                },
                imap: ("imap.gmail.com".to_owned(), 993),
                smtp: ("smtp.gmail.com".to_owned(), 465),
                smtp_personal: None,
                #[cfg(feature = "test-support")]
                username: None,
            },
            Provider::Microsoft => Self {
                oauth: ProviderConfig {
                    id: MICROSOFT_CLIENT_ID.to_owned(),
                    // A public application; Microsoft even rejects a secret
                    // here.
                    secret: None,
                    authorization_endpoint:
                        "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".to_owned(),
                    token_endpoint: "https://login.microsoftonline.com/common/oauth2/v2.0/token"
                        .to_owned(),
                    // `profile` brings `preferred_username` (the login name,
                    // which can differ from the address) and `tid`.
                    scopes: "https://outlook.office.com/IMAP.AccessAsUser.All \
                               https://outlook.office.com/SMTP.Send offline_access openid email \
                               profile"
                        .to_owned(),
                    required_scope: None,
                    // Otherwise Microsoft silently takes the account that is
                    // currently logged in in the browser.
                    extra_params: vec![pair("prompt", "select_account")],
                },
                imap: ("outlook.office365.com".to_owned(), 993),
                // 465 is closed there (measured on 2026-12-14); 587 is STARTTLS.
                smtp: ("smtp.office365.com".to_owned(), 587),
                smtp_personal: Some(("smtp-mail.outlook.com".to_owned(), 587)),
                #[cfg(feature = "test-support")]
                username: None,
            },
        }
    }

    pub(crate) fn connection(
        &self,
        provider: Provider,
        person: &mail_proto::oauth::Person,
    ) -> ConnectionSettings {
        let personal = person.tenant.as_deref() == Some(MICROSOFT_PERSONAL);
        let smtp = match &self.smtp_personal {
            Some(own) if personal => own,
            _ => &self.smtp,
        };
        ConnectionSettings {
            host: self.imap.0.clone(),
            port: self.imap.1,
            username: self.username(person),
            tls_mode: TlsMode::Tls,
            jmap_session: None,
            auth_method: AuthMethod::XOauth2,
            provider: Some(provider),
            smtp_host: Some(smtp.0.clone()),
            smtp_port: Some(smtp.1),
        }
    }

    pub(crate) fn username(&self, person: &mail_proto::oauth::Person) -> String {
        #[cfg(feature = "test-support")]
        if let Some(username) = &self.username {
            return username.clone();
        }
        person.username.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_proto::oauth::{Person, Pkce, authorization_url};

    fn url(provider: Provider) -> String {
        let mut profile = ProviderProfile::for_provider(provider);
        profile.oauth.id = "kennung".into();
        authorization_url(
            &profile.oauth,
            &provider.redirect(4711),
            "z",
            &Pkce::from_verifier("v"),
            None,
        )
        .expect("url")
    }

    #[test]
    fn google_gets_everything_for_a_lasting_token() {
        let url = url(Provider::Google);
        assert!(
            url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"),
            "{url}"
        );
        for part in [
            "scope=https%3A%2F%2Fmail.google.com%2F+openid+email",
            "redirect_uri=http%3A%2F%2F127.0.0.1%3A4711",
            "access_type=offline",
            "prompt=consent",
            "code_challenge_method=S256",
            "client_id=kennung",
        ] {
            assert!(url.contains(part), "{part} missing: {url}");
        }
    }

    #[test]
    fn microsoft_gets_imap_smtp_and_offline_access() {
        let url = url(Provider::Microsoft);
        assert!(
            url.starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?"),
            "{url}"
        );
        for part in [
            "scope=https%3A%2F%2Foutlook.office.com%2FIMAP.AccessAsUser.All+\
             https%3A%2F%2Foutlook.office.com%2FSMTP.Send+offline_access+openid+email+profile",
            "redirect_uri=http%3A%2F%2Flocalhost%3A4711",
            "prompt=select_account",
            "code_challenge_method=S256",
        ] {
            assert!(url.contains(part), "{part} missing: {url}");
        }
    }

    #[test]
    fn personal_microsoft_accounts_send_through_their_own_server() {
        let profile = ProviderProfile::for_provider(Provider::Microsoft);
        let person = |tenant: &str| Person {
            address: "a@b.example".into(),
            username: "a@b.example".into(),
            tenant: Some(tenant.into()),
        };
        let private_account = profile.connection(Provider::Microsoft, &person(MICROSOFT_PERSONAL));
        let company = profile.connection(Provider::Microsoft, &person("eine-firma"));
        assert_eq!(
            private_account.smtp_host.as_deref(),
            Some("smtp-mail.outlook.com")
        );
        assert_eq!(company.smtp_host.as_deref(), Some("smtp.office365.com"));
        assert_eq!(company.smtp_port, Some(587));
    }
}
