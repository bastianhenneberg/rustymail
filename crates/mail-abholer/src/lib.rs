//! Neue Mails eines Postfachs genau einmal weiterreichen, von genau einem
//! Gerät, und freigegebene Antworten genau einmal als Entwurf ablegen.
//!
//! Für Dienste ohne Fenster. Die Kiste **entscheidet**, ob eine Mail hinaus
//! darf ([`regeln`]); wer sie benutzt, **speichert** ([`regeln::Speicher`]) und
//! bringt die Mail ans Ziel. Sie kennt weder das Ziel noch eine Datenbank,
//! auch nicht den Kern der App: `mail-core` benutzt sie, nicht umgekehrt.
//!
//! | Baustein | Wofür |
//! |---|---|
//! | [`eingang`] | jede neue Mail ab einer gemerkten Stelle |
//! | [`marke`] | welches Gerät abholt, als Notiz am Mailkonto |
//! | [`uebergabestand`] | was es schon weitergab, für das nächste Gerät |
//! | [`schalten`] | ein- und ausschalten, von einem anderen Gerät übernehmen |
//! | [`regeln`] | wann eine Mail hinaus darf |
//! | [`postfach`] | der Mailserver mit Fristen und neuer Verbindung nach Fehlern |
//! | [`entwurf`] | eine Antwort als Text bauen und ablegen |

pub mod eingang;
pub mod entwurf;
pub mod fehler;
pub mod marke;
pub mod postfach;
pub mod regeln;
pub mod schalten;
#[cfg(test)]
mod testpostfach;
pub mod uebergabestand;

pub use fehler::{Ergebnis, Fehler};

/// Wie das Konto bei nanohive heißt, etwa `info_example.org-3fa1c2d0`. Aus
/// der Adresse, nicht aus der Id im Kern: Die ist bei jeder Neueinrichtung
/// neu, und nanohive hielte es für ein anderes Konto.
///
/// So meldet der Dienst es dort, und so finden die Apps zu einem
/// Vorschlag das eigene Konto.
pub fn kontoname(adresse: &str) -> String {
    let adresse = adresse.trim().to_lowercase();
    let lesbar: String = adresse
        .chars()
        .map(|z| {
            if z.is_ascii_alphanumeric() || matches!(z, '.' | '-' | '_') {
                z
            } else {
                '_'
            }
        })
        .take(55)
        .collect();
    format!(
        "{lesbar}-{}",
        &mail_proto::pruefsumme(adresse.as_bytes())[..8]
    )
}

pub(crate) fn jetzt_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|dauer| dauer.as_millis() as i64)
        .unwrap_or(0)
}
