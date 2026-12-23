//! SASL XOAUTH2 — die Anmeldung, die Gmail und Outlook verlangen.
//!
//! Das Format steht in keinem RFC, sondern in der Dokumentation von Google
//! und Microsoft, und beide verlangen es zeichengenau:
//!
//! ```text
//! user=<adresse>^Aauth=Bearer <token>^A^A
//! ```
//!
//! `^A` is das Steuerzeichen 0x01, nicht die Zeichenfolge „^A". Beide
//! Trennzeichen am Ende gehören dazu — sink nur einem lehnt Google start_at, und
//! die Fehlermeldung mentions den Grund nicht.
//!
//! Der Client schickt diese Zeichenkette base64-encoded same in der Zeile
//! des Befehls (SASL-IR, RFC 4959) — so zeigen es beide Anbieter in ihrer
//! Dokumentation, und beide kündigen `SASL-IR` to (gemessen am 14.12.2026).
//! Will ein Server sie lieber erst open seine leere Aufforderung forward, bekommt
//! er sie auch so. `async-imap` encoded die Antworten open Aufforderungen
//! selbst; dort werden also rohe Bytes zurückgegeben.

use base64::Engine;

/// Die Antwort auf die XOAUTH2-Aufforderung.
pub struct XOauth2 {
    username: String,
    token: String,
}

impl XOauth2 {
    pub fn new(username: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            token: token.into(),
        }
    }

    /// Die Zeichenkette, die gesendet wird — ohne Base64.
    pub fn response(&self) -> Vec<u8> {
        format!(
            "user={}\x01auth=Bearer {}\x01\x01",
            self.username, self.token
        )
        .into_bytes()
    }

    /// Das Argument für `AUTHENTICATE` mit der Anmeldung in derselben Zeile.
    pub fn mechanism(&self) -> String {
        format!("XOAUTH2 {}", self.encoded())
    }

    fn encoded(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(self.response())
    }

    /// Nimmt das Token aus einer Fehlermeldung. Manche Server schicken die
    /// abgelehnte Anmeldung im Klartext zurück (Stalwart, 12.11.2026), und
    /// Fehlermeldungen landen im Protokoll und auf dem Schirm.
    pub fn sanitized(&self, text: &str) -> String {
        let mut text = text.replace(&self.encoded(), "…");
        if !self.token.is_empty() {
            text = text.replace(&self.token, "…");
        }
        text
    }
}

impl async_imap::Authenticator for XOauth2 {
    type Response = Vec<u8>;

    fn process(&mut self, server_challenge: &[u8]) -> Self::Response {
        // Eine leere Aufforderung heisst: Der Server hat die Kurzform nicht
        // genommen und will die Anmeldung jetzt. Eine mit Inhalt ist die
        // ABLEHNUNG (ein JSON-Block mit dem Grund); darauf gehört eine leere
        // Antwort, erst danach kommt das getaggte NO.
        if server_challenge.is_empty() {
            self.response()
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_matches_exactly() {
        let response = XOauth2::new("post@beispiel.de", "ya29.TOKEN").response();
        let text = String::from_utf8(response).expect("UTF-8");

        assert_eq!(
            text,
            "user=post@beispiel.de\u{1}auth=Bearer ya29.TOKEN\u{1}\u{1}"
        );
        // Die beiden Trennzeichen am Ende sind keine Kosmetik: Mit nur
        // einem lehnt Google ab, ohne den Grund zu nennen.
        assert!(text.ends_with('\u{1}'), "Abschluss fehlt");
        assert_eq!(
            text.matches('\u{1}').count(),
            3,
            "falsche Anzahl Trennzeichen"
        );
    }

    #[test]
    fn no_caret_a_is_written() {
        // Der Fehler, den die Dokumentation provoziert: Dort steht „^A",
        // gemeint ist das Byte 0x01. Wer die Zeichen abtippt, baut eine
        // Anmeldung, die überall abgelehnt wird.
        let response = XOauth2::new("a@b.de", "T").response();
        assert!(
            !response.windows(2).any(|pair| pair == b"^A"),
            "literal ^A geschrieben"
        );
        assert!(response.contains(&0x01));
    }

    #[test]
    fn an_empty_token_still_gives_a_valid_form() {
        // Kommt vor, wenn der Tresor nichts hergibt. Die Form muss stimmen,
        // damit der Server mit einer klaren Ablehnung antwortet statt mit
        // einem Protokollfehler.
        let text = String::from_utf8(XOauth2::new("a@b.de", "").response()).expect("UTF-8");
        assert_eq!(text, "user=a@b.de\u{1}auth=Bearer \u{1}\u{1}");
    }

    #[test]
    fn rejection_is_followed_by_an_empty_response() {
        use async_imap::Authenticator;
        let mut login = XOauth2::new("a@b.de", "T");
        assert_eq!(login.process(b""), login.response());
        assert!(login.process(br#"{"status":"400"}"#).is_empty());
    }

    #[test]
    fn the_short_form_carries_the_same_login() {
        let login = XOauth2::new("a@b.de", "T");
        let mechanism = login.mechanism();
        let encoded = mechanism.strip_prefix("XOAUTH2 ").expect("Verfahren");
        let raw = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .expect("Base64");
        assert_eq!(raw, login.response());
    }

    #[test]
    fn the_token_appears_in_no_error_message() {
        let login = XOauth2::new("a@b.de", "ya29.GEHEIM");
        let text = format!("NO ya29.GEHEIM / {}", login.mechanism());
        let clean = login.sanitized(&text);
        assert_eq!(clean, "NO … / XOAUTH2 …");
    }
}
