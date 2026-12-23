//! Die Anbieter mit Browser-Anmeldung — und die EINE Stelle, an der unsere
//! Registrierungen bei ihnen stehen.
//!
//! **Hier eintragen:** die drei Konstanten direkt unter diesem Kopf. Wie man
//! zu den Werten kommt, steht im README unter „Browser-Anmeldung". Eine
//! Umgebungsvariable gleichen Namens beim Bauen geht vor (`option_env!`) —
//! für einen Probebau mit anderer Registrierung.
//!
//! Geheim ist keiner der Werte. Sie stecken in jedem ausgelieferten Programm,
//! auch Googles „Client-Secret" für Desktop-Apps; die Sicherheit kommt von
//! PKCE und der Umleitung auf den eigenen Rechner (RFC 8252 §8.5).

use std::time::Duration;

use mail_proto::oauth::ProviderConfig;
use serde::{Deserialize, Serialize};

use crate::konto::{Anmeldeart, Verbindungsdaten, Verschluesselung};

/// Google Cloud Console → Clients → Typ „Desktop-App": die Client-ID.
const GOOGLE_KENNUNG: &str = oder(option_env!("RUSTYMAIL_GOOGLE_KENNUNG"), "");
/// Ebenda: das „Client-Secret".
const GOOGLE_GEHEIMNIS: &str = oder(option_env!("RUSTYMAIL_GOOGLE_GEHEIMNIS"), "");
/// Microsoft Entra → App-Registrierungen: die „Anwendungs-ID (Client)".
const MICROSOFT_KENNUNG: &str = oder(option_env!("RUSTYMAIL_MICROSOFT_KENNUNG"), "239b442e-39ae-41ed-a6a5-c5278165ba05");

const fn oder(umgebung: Option<&'static str>, eingetragen: &'static str) -> &'static str {
    match umgebung {
        Some(wert) if !wert.is_empty() => wert,
        _ => eingetragen,
    }
}

/// Die Mandantennummer, unter der Microsoft alle persönlichen Konten führt
/// (outlook.com, hotmail, live).
const MICROSOFT_PERSOENLICH: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

/// Wie lange eine begonnene Anmeldung auf die Rückkehr wartet.
pub(crate) const ANMELDUNG_FRIST: Duration = Duration::from_secs(15 * 60);

/// Ein Anbieter, bei dem man sich im Browser anmeldet statt mit Passwort und
/// Serverangaben.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Anbieter {
    Google,
    /// Outlook.com, Hotmail und Microsoft 365.
    Microsoft,
}

impl Anbieter {
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Microsoft",
        }
    }

    /// Die Umleitung auf den eigenen Rechner, für einen Lauscher auf `port`.
    ///
    /// Google will die Adresse in Ziffern (RFC 8252 §7.3). Bei Microsoft lässt
    /// sich in der Oberfläche nur `http://localhost` eintragen, und nur dort
    /// wird der Port beim Vergleich übergangen.
    pub fn umleitung(self, port: u16) -> String {
        match self {
            Self::Google => format!("http://127.0.0.1:{port}"),
            Self::Microsoft => format!("http://localhost:{port}"),
        }
    }
}

/// Alles, was der Kern über einen Anbieter weiss: wie man sich anmeldet und
/// wo das Postfach liegt.
#[derive(Debug, Clone)]
pub struct Anbieterprofil {
    pub oauth: ProviderConfig,
    pub imap: (String, u16),
    pub smtp: (String, u16),
    /// Der Postausgang für persönliche Konten, wenn er ein anderer ist.
    pub smtp_persoenlich: Option<(String, u16)>,
    /// Nur für Tests: GreenMail kennt seine Nutzer nicht unter der Adresse.
    #[cfg(feature = "test-support")]
    pub benutzer: Option<String>,
}

impl Anbieterprofil {
    pub(crate) fn fuer(anbieter: Anbieter) -> Self {
        let paar = |name: &str, wert: &str| (name.to_owned(), wert.to_owned());
        match anbieter {
            Anbieter::Google => Self {
                oauth: ProviderConfig {
                    id: GOOGLE_KENNUNG.to_owned(),
                    secret: (!GOOGLE_GEHEIMNIS.is_empty()).then(|| GOOGLE_GEHEIMNIS.to_owned()),
                    authorization_endpoint: "https://accounts.google.com/o/oauth2/v2/auth".to_owned(),
                    token_endpoint: "https://oauth2.googleapis.com/token".to_owned(),
                    scopes: "https://mail.google.com/ openid email".to_owned(),
                    required_scope: Some("https://mail.google.com/".to_owned()),
                    // Ohne `offline` gibt es kein Refresh-Token, und ohne
                    // `consent` nur beim allerersten Mal eines.
                    extra_params: vec![paar("access_type", "offline"), paar("prompt", "consent")],
                },
                imap: ("imap.gmail.com".to_owned(), 993),
                smtp: ("smtp.gmail.com".to_owned(), 465),
                smtp_persoenlich: None,
                #[cfg(feature = "test-support")]
                benutzer: None,
            },
            Anbieter::Microsoft => Self {
                oauth: ProviderConfig {
                    id: MICROSOFT_KENNUNG.to_owned(),
                    // Eine öffentliche Anwendung; ein Secret lehnt Microsoft
                    // hier sogar ab.
                    secret: None,
                    authorization_endpoint:
                        "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".to_owned(),
                    token_endpoint: "https://login.microsoftonline.com/common/oauth2/v2.0/token"
                        .to_owned(),
                    // `profile` bringt `preferred_username` (der Anmeldename,
                    // der von der Adresse abweichen kann) und `tid`.
                    scopes: "https://outlook.office.com/IMAP.AccessAsUser.All \
                               https://outlook.office.com/SMTP.Send offline_access openid email \
                               profile"
                        .to_owned(),
                    required_scope: None,
                    // Sonst nimmt Microsoft wortlos das Konto, das im Browser
                    // gerade angemeldet ist.
                    extra_params: vec![paar("prompt", "select_account")],
                },
                imap: ("outlook.office365.com".to_owned(), 993),
                // 465 ist dort zu (gemessen am 14.12.2026); 587 ist STARTTLS.
                smtp: ("smtp.office365.com".to_owned(), 587),
                smtp_persoenlich: Some(("smtp-mail.outlook.com".to_owned(), 587)),
                #[cfg(feature = "test-support")]
                benutzer: None,
            },
        }
    }

    pub(crate) fn verbindung(
        &self,
        anbieter: Anbieter,
        person: &mail_proto::oauth::Person,
    ) -> Verbindungsdaten {
        let persoenlich = person.tenant.as_deref() == Some(MICROSOFT_PERSOENLICH);
        let smtp = match &self.smtp_persoenlich {
            Some(eigener) if persoenlich => eigener,
            _ => &self.smtp,
        };
        Verbindungsdaten {
            host: self.imap.0.clone(),
            port: self.imap.1,
            benutzer: self.benutzer(person),
            verschluesselung: Verschluesselung::Tls,
            jmap_sitzung: None,
            anmeldeart: Anmeldeart::XOauth2,
            anbieter: Some(anbieter),
            smtp_host: Some(smtp.0.clone()),
            smtp_port: Some(smtp.1),
        }
    }

    pub(crate) fn benutzer(&self, person: &mail_proto::oauth::Person) -> String {
        #[cfg(feature = "test-support")]
        if let Some(benutzer) = &self.benutzer {
            return benutzer.clone();
        }
        person.username.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_proto::oauth::{Person, Pkce, authorization_url};

    fn url(anbieter: Anbieter) -> String {
        let mut profil = Anbieterprofil::fuer(anbieter);
        profil.oauth.id = "kennung".into();
        authorization_url(
            &profil.oauth,
            &anbieter.umleitung(4711),
            "z",
            &Pkce::from_verifier("v"),
            None,
        )
        .expect("Adresse")
    }

    #[test]
    fn google_bekommt_alles_fuer_ein_dauerhaftes_token() {
        let url = url(Anbieter::Google);
        assert!(
            url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"),
            "{url}"
        );
        for teil in [
            "scope=https%3A%2F%2Fmail.google.com%2F+openid+email",
            "redirect_uri=http%3A%2F%2F127.0.0.1%3A4711",
            "access_type=offline",
            "prompt=consent",
            "code_challenge_method=S256",
            "client_id=kennung",
        ] {
            assert!(url.contains(teil), "{teil} fehlt: {url}");
        }
    }

    #[test]
    fn microsoft_bekommt_imap_smtp_und_offline_access() {
        let url = url(Anbieter::Microsoft);
        assert!(
            url.starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?"),
            "{url}"
        );
        for teil in [
            "scope=https%3A%2F%2Foutlook.office.com%2FIMAP.AccessAsUser.All+\
             https%3A%2F%2Foutlook.office.com%2FSMTP.Send+offline_access+openid+email+profile",
            "redirect_uri=http%3A%2F%2Flocalhost%3A4711",
            "prompt=select_account",
            "code_challenge_method=S256",
        ] {
            assert!(url.contains(teil), "{teil} fehlt: {url}");
        }
    }

    #[test]
    fn persoenliche_microsoft_konten_senden_ueber_ihren_eigenen_server() {
        let profil = Anbieterprofil::fuer(Anbieter::Microsoft);
        let person = |mandant: &str| Person {
            address: "a@b.de".into(),
            username: "a@b.de".into(),
            tenant: Some(mandant.into()),
        };
        let privat = profil.verbindung(Anbieter::Microsoft, &person(MICROSOFT_PERSOENLICH));
        let firma = profil.verbindung(Anbieter::Microsoft, &person("eine-firma"));
        assert_eq!(privat.smtp_host.as_deref(), Some("smtp-mail.outlook.com"));
        assert_eq!(firma.smtp_host.as_deref(), Some("smtp.office365.com"));
        assert_eq!(firma.smtp_port, Some(587));
    }
}
