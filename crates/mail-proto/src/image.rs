//! Ein Bild von einem fremden Server holen — nur, wenn die Person es will.
//!
//! Ein externes Bild in einer Mail ist eine Lesebestätigung: Der Abruf
//! verrät dem Absender, dass, wann und von welcher Adresse gelesen wurde.
//! Deshalb holt die Oberfläche es nur auf ausdrücklichen Klick je Nachricht
//! oder für einen Absender, den die Person freigegeben hat und den der
//! Mailserver bestätigt (`Kern::bilderstand`). Und deshalb geht hier nichts
//! mit, was mehr verrät als nötig: kein Referer, keine Cookies, ein
//! allgemeiner User-Agent.

use std::time::Duration;

use crate::{ProtocolError, Result};

/// Mehr braucht kein Bild in einer Mail. Ein Server, der mehr schickt, ist
/// kaputt oder will etwas anderes.
pub const MAX_SIZE: usize = 10 * 1024 * 1024;

/// Holt ein Bild. Liefert Inhalt und Medientyp.
pub async fn fetch(address: &str) -> Result<(Vec<u8>, String)> {
    let lower = address.trim().to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err(ProtocolError::Unexpected(format!(
            "nur http und https werden geladen, nicht {address}"
        )));
    }

    crate::tls::ensure_crypto_provider();
    let client = crate::tls::http_client(
        crate::tls::Trust::Platform,
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("RustyMail")
            .referer(false)
            .redirect(reqwest::redirect::Policy::limited(5)),
    )
    .map_err(ProtocolError::Unexpected)?;

    let mut response = client
        .get(address.trim())
        .send()
        .await
        .map_err(|error| ProtocolError::Unreachable(error.to_string()))?;
    if !response.status().is_success() {
        return Err(ProtocolError::Unexpected(format!(
            "HTTP {}",
            response.status()
        )));
    }

    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    if !content_type.starts_with("image/") {
        return Err(ProtocolError::Unexpected(format!(
            "kein Bild, sondern „{content_type}“"
        )));
    }
    if response
        .content_length()
        .is_some_and(|length| length as usize > MAX_SIZE)
    {
        return Err(ProtocolError::Unexpected("Bild zu gross".to_owned()));
    }

    // Stückweise lesen und mitzählen: Content-Length kann fehlen oder lügen.
    let mut content = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
    {
        content.extend_from_slice(&chunk);
        if content.len() > MAX_SIZE {
            return Err(ProtocolError::Unexpected("Bild zu gross".to_owned()));
        }
    }
    Ok((content, content_type))
}
