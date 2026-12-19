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

use crate::{Ergebnis, Protokollfehler};

/// Mehr braucht kein Bild in einer Mail. Ein Server, der mehr schickt, ist
/// kaputt oder will etwas anderes.
pub const HOECHSTENS: usize = 10 * 1024 * 1024;

/// Holt ein Bild. Liefert Inhalt und Medientyp.
pub async fn holen(adresse: &str) -> Ergebnis<(Vec<u8>, String)> {
    let klein = adresse.trim().to_ascii_lowercase();
    if !(klein.starts_with("https://") || klein.starts_with("http://")) {
        return Err(Protokollfehler::Unerwartet(format!(
            "nur http und https werden geladen, nicht {adresse}"
        )));
    }

    crate::tls::anbieter_sicherstellen();
    let klient = crate::tls::http_klient(
        crate::tls::Vertrauen::Plattform,
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("RustyMail")
            .referer(false)
            .redirect(reqwest::redirect::Policy::limited(5)),
    )
    .map_err(Protokollfehler::Unerwartet)?;

    let mut antwort = klient
        .get(adresse.trim())
        .send()
        .await
        .map_err(|fehler| Protokollfehler::NichtErreichbar(fehler.to_string()))?;
    if !antwort.status().is_success() {
        return Err(Protokollfehler::Unerwartet(format!(
            "HTTP {}",
            antwort.status()
        )));
    }

    let medientyp = antwort
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|wert| wert.to_str().ok())
        .map(|wert| {
            wert.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    if !medientyp.starts_with("image/") {
        return Err(Protokollfehler::Unerwartet(format!(
            "kein Bild, sondern „{medientyp}“"
        )));
    }
    if antwort
        .content_length()
        .is_some_and(|laenge| laenge as usize > HOECHSTENS)
    {
        return Err(Protokollfehler::Unerwartet("Bild zu gross".to_owned()));
    }

    // Stückweise lesen und mitzählen: Content-Length kann fehlen oder lügen.
    let mut inhalt = Vec::new();
    while let Some(stueck) = antwort
        .chunk()
        .await
        .map_err(|fehler| Protokollfehler::NichtErreichbar(fehler.to_string()))?
    {
        inhalt.extend_from_slice(&stueck);
        if inhalt.len() > HOECHSTENS {
            return Err(Protokollfehler::Unerwartet("Bild zu gross".to_owned()));
        }
    }
    Ok((inhalt, medientyp))
}
