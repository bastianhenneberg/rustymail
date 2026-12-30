//! Create, list and remove accounts.
//!
//! The server access is cut in two here, and that is the most important
//! sentence of this file: **`ConnectionSettings` go into the database, the
//! secret goes into the keyring.** The two exist together only for the
//! duration of a connection, in memory, never on disk.

use serde::{Deserialize, Serialize};

pub use mail_fetcher::account_name;

use crate::registration::Provider;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum MailProtocol {
    Imap,
    Jmap,
}

impl MailProtocol {
    pub(crate) fn as_text(self) -> &'static str {
        match self {
            Self::Imap => "imap",
            Self::Jmap => "jmap",
        }
    }

    pub(crate) fn from_text(text: &str) -> Self {
        match text {
            "jmap" => Self::Jmap,
            // Reading the unknown as IMAP is the more harmless direction: an
            // IMAP attempt against a JMAP server fails visibly, and nobody
            // loses data because of it.
            _ => Self::Imap,
        }
    }
}

/// The area an account belongs to (#12062). A task made from a mail suggests
/// the area of the account the mail came to.
///
/// The stored keys are RustyMail's own, not names of the Wabe's spaces: see
/// `019_account_area.sql`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum AccountArea {
    #[default]
    Private,
    Business,
}

impl AccountArea {
    pub(crate) fn as_text(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Business => "business",
        }
    }

    pub(crate) fn from_text(text: &str) -> Self {
        match text {
            "business" => Self::Business,
            // An area only a newer version knows. Private is the harmless
            // direction: nothing private ends up where others can read it.
            _ => Self::Private,
        }
    }
}

/// How the client identifies itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum AuthMethod {
    #[default]
    #[serde(rename = "Passwort")] // i18n: keep — a stored name
    Password,
    /// SASL XOAUTH2 — what Gmail and Outlook require. If a `provider` is set
    /// as well, the keyring holds the refresh token, and the core uses it to
    /// fetch access tokens; without one, the keyring content is the token itself.
    XOauth2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum TlsMode {
    /// Implicit TLS, the usual case (993 / 465).
    Tls,
    /// Plain text followed by STARTTLS (143 / 587).
    Starttls,
}

/// Everything needed to connect — **except** the secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ConnectionSettings {
    pub host: String,
    pub port: u16,
    #[serde(rename = "benutzer")]
    pub username: String,
    #[serde(rename = "verschluesselung")]
    pub tls_mode: TlsMode,
    /// JMAP only: the address of the session resource.
    #[serde(rename = "jmap_sitzung")]
    pub jmap_session: Option<String>,
    /// Outgoing server. Empty means: the same host as the incoming server —
    /// that is true for some providers and not for many.
    ///
    /// `serde(default)` is required, not decoration: the connection settings
    /// are stored as JSON in the database, and an account created before
    /// this extension does not have the field. Without a default such an
    /// account could no longer be read — and exactly once, at the first
    /// start after the update.
    /// Password or access token? Decides how the keyring content is read —
    /// and whether it can expire.
    #[serde(default, rename = "anmeldeart")]
    pub auth_method: AuthMethod,
    /// With whom the account logs in in the browser. Set only by
    /// `Core::finish_login`.
    #[serde(default, rename = "anbieter")]
    pub provider: Option<Provider>,
    #[serde(default)]
    pub smtp_host: Option<String>,
    #[serde(default)]
    pub smtp_port: Option<u16>,
}

/// What the UI passes when creating an account. The secret appears here a
/// single time — afterwards it exists only in the keyring.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct NewAccount {
    pub label: String,
    pub address: String,
    /// The name in "Von". Empty or `None`: only the address.
    pub sender_name: Option<String>,
    pub protocol: MailProtocol,
    pub connection: ConnectionSettings,
    pub secret: String,
}

/// What an account's settings show — everything except the secret.
/// The password never goes back to the UI: what it does not have, it
/// cannot accidentally display or log either.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AccountSettings {
    pub id: String,
    pub label: String,
    pub address: String,
    pub sender_name: Option<String>,
    pub protocol: MailProtocol,
    pub connection: ConnectionSettings,
    /// Plain text, without separator. It is changed with `Core::set_signature`.
    pub signature: Option<String>,
    /// It is changed with `Core::set_account_area`.
    pub area: AccountArea,
}

/// A change to an existing account. `secret: None` keeps the stored
/// password.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AccountChange {
    pub label: String,
    pub address: String,
    pub sender_name: Option<String>,
    pub protocol: MailProtocol,
    pub connection: ConnectionSettings,
    pub secret: Option<String>,
}

/// An empty name counts as none.
pub(crate) fn name_or_none(name: Option<String>) -> Option<String> {
    name.map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

/// The name under which an account's secret is stored in the keyring.
///
/// A function and not a string in three places: removing must produce the
/// same name as creating, otherwise an entry stays behind in the user's
/// keyring that nobody can attribute any more.
pub(crate) fn keyring_id(account_id: &str) -> String {
    format!("konto:{account_id}:zugang")
}
