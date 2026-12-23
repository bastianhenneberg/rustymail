//! Konten anlegen, auflisten, entfernen.
//!
//! Die Zugangsdaten sind hier in zwei Teile geschnitten, und das ist der
//! wichtigste Satz dieser Datei: **`Verbindungsdaten` wandern in die
//! Datenbank, das Geheimnis wandert in den Tresor.** Beides zusammen gibt es
//! nur für die Dauer einer Verbindung, im Speicher, nie auf der Platte.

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
            // Unbekanntes als IMAP zu lesen ist die harmlosere Richtung: Ein
            // IMAP-Versuch gegen einen JMAP-Server scheitert sichtbar, und
            // niemand verliert dadurch Daten.
            _ => Self::Imap,
        }
    }
}

/// Wie sich der Client ausweist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum AuthMethod {
    #[default]
    #[serde(rename = "Passwort")]
    Password,
    /// SASL XOAUTH2 — das, was Gmail und Outlook verlangen. Steht auch ein
    /// `anbieter` dabei, liegt im Tresor das Refresh-Token, und der Kern holt
    /// sich damit Zugriffstoken; ohne gilt der Tresorinhalt als Token selbst.
    XOauth2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum TlsMode {
    /// Implizites TLS, der Regelfall (993 / 465).
    Tls,
    /// Klartext mit anschließendem STARTTLS (143 / 587).
    Starttls,
}

/// Alles, was zum Verbinden nötig ist — **außer** dem Geheimnis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ConnectionSettings {
    pub host: String,
    pub port: u16,
    #[serde(rename = "benutzer")]
    pub username: String,
    #[serde(rename = "verschluesselung")]
    pub tls_mode: TlsMode,
    /// Nur bei JMAP: die Adresse der Sitzungsressource.
    #[serde(rename = "jmap_sitzung")]
    pub jmap_session: Option<String>,
    /// Postausgang. Leer heisst: derselbe Rechner wie der Posteingang — das
    /// stimmt bei manchen Anbietern und bei vielen nicht.
    ///
    /// `serde(default)` ist Pflicht und kein Beiwerk: Die Verbindungsdaten
    /// liegen als JSON in der Datenbank, und ein Konto, das vor dieser
    /// Erweiterung angelegt wurde, hat das Feld nicht. Ohne Vorgabewert
    /// liesse sich so ein Konto nicht mehr lesen — und zwar genau einmal,
    /// beim ersten Start nach dem Update.
    /// Passwort oder Zugriffstoken? Entscheidet, wie der Tresorinhalt
    /// gelesen wird — und ob er ablaufen kann.
    #[serde(default, rename = "anmeldeart")]
    pub auth_method: AuthMethod,
    /// Bei wem sich das Konto im Browser anmeldet. Gesetzt nur von
    /// `Kern::anmeldung_abschliessen`.
    #[serde(default, rename = "anbieter")]
    pub provider: Option<Provider>,
    #[serde(default)]
    pub smtp_host: Option<String>,
    #[serde(default)]
    pub smtp_port: Option<u16>,
}

/// Was die Oberfläche beim Anlegen übergibt. Das Geheimnis steht hier ein
/// einziges Mal — danach existiert es nur noch im Tresor.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct NewAccount {
    pub label: String,
    pub address: String,
    /// Der Name im „Von". Leer oder `None`: nur die Adresse.
    pub sender_name: Option<String>,
    pub protocol: MailProtocol,
    pub connection: ConnectionSettings,
    pub secret: String,
}

/// Was die Einstellungen eines Kontos zeigen — alles ausser dem Geheimnis.
/// Das Passwort geht nie zurück an die Oberfläche: Was sie nicht hat, kann
/// sie auch nicht versehentlich anzeigen oder protokollieren.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AccountSettings {
    pub id: String,
    pub label: String,
    pub address: String,
    pub sender_name: Option<String>,
    pub protocol: MailProtocol,
    pub connection: ConnectionSettings,
    /// Klartext, ohne Trenner. Geändert wird sie mit `Kern::signatur_setzen`.
    pub signature: Option<String>,
}

/// Eine Änderung an einem bestehenden Konto. `geheimnis: None` lässt das
/// gespeicherte Passwort stehen.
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

/// Ein leerer Name zählt als keiner.
pub(crate) fn name_or_none(name: Option<String>) -> Option<String> {
    name.map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

/// Der Name, unter dem das Geheimnis eines Kontos im Tresor liegt.
///
/// Als Funktion und nicht als Zeichenkette an drei Stellen: Beim Entfernen
/// muss derselbe Name entstehen wie beim Anlegen, sonst bleibt ein Eintrag im
/// Schlüsselbund des Benutzers zurück, den niemand mehr zuordnen kann.
pub(crate) fn keyring_id(account_id: &str) -> String {
    format!("konto:{account_id}:zugang")
}
