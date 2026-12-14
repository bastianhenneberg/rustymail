//! SASL XOAUTH2 — die Anmeldung, die Gmail und Outlook verlangen.
//!
//! Das Format steht in keinem RFC, sondern in der Dokumentation von Google
//! und Microsoft, und beide verlangen es zeichengenau:
//!
//! ```text
//! user=<adresse>^Aauth=Bearer <token>^A^A
//! ```
//!
//! `^A` ist das Steuerzeichen 0x01, nicht die Zeichenfolge „^A". Beide
//! Trennzeichen am Ende gehören dazu — mit nur einem lehnt Google ab, und
//! die Fehlermeldung nennt den Grund nicht.
//!
//! Der Client schickt diese Zeichenkette base64-kodiert gleich in der Zeile
//! des Befehls (SASL-IR, RFC 4959) — so zeigen es beide Anbieter in ihrer
//! Dokumentation, und beide kündigen `SASL-IR` an (gemessen am 14.12.2026).
//! Will ein Server sie lieber erst auf seine leere Aufforderung hin, bekommt
//! er sie auch so. `async-imap` kodiert die Antworten auf Aufforderungen
//! selbst; dort werden also rohe Bytes zurückgegeben.

use base64::Engine;

/// Die Antwort auf die XOAUTH2-Aufforderung.
pub struct XOauth2 {
    benutzer: String,
    token: String,
}

impl XOauth2 {
    pub fn neu(benutzer: impl Into<String>, token: impl Into<String>) -> Self {
        Self { benutzer: benutzer.into(), token: token.into() }
    }

    /// Die Zeichenkette, die gesendet wird — ohne Base64.
    pub fn antwort(&self) -> Vec<u8> {
        format!("user={}\x01auth=Bearer {}\x01\x01", self.benutzer, self.token).into_bytes()
    }

    /// Das Argument für `AUTHENTICATE` mit der Anmeldung in derselben Zeile.
    pub fn verfahren(&self) -> String {
        format!("XOAUTH2 {}", self.kodiert())
    }

    fn kodiert(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(self.antwort())
    }

    /// Nimmt das Token aus einer Fehlermeldung. Manche Server schicken die
    /// abgelehnte Anmeldung im Klartext zurück (Stalwart, 12.11.2026), und
    /// Fehlermeldungen landen im Protokoll und auf dem Schirm.
    pub fn bereinigt(&self, text: &str) -> String {
        let mut text = text.replace(&self.kodiert(), "…");
        if !self.token.is_empty() {
            text = text.replace(&self.token, "…");
        }
        text
    }
}

impl async_imap::Authenticator for XOauth2 {
    type Response = Vec<u8>;

    fn process(&mut self, aufforderung: &[u8]) -> Self::Response {
        // Eine leere Aufforderung heisst: Der Server hat die Kurzform nicht
        // genommen und will die Anmeldung jetzt. Eine mit Inhalt ist die
        // ABLEHNUNG (ein JSON-Block mit dem Grund); darauf gehört eine leere
        // Antwort, erst danach kommt das getaggte NO.
        if aufforderung.is_empty() {
            self.antwort()
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn das_format_stimmt_zeichengenau() {
        let antwort = XOauth2::neu("post@beispiel.de", "ya29.TOKEN").antwort();
        let text = String::from_utf8(antwort).expect("UTF-8");

        assert_eq!(text, "user=post@beispiel.de\u{1}auth=Bearer ya29.TOKEN\u{1}\u{1}");
        // Die beiden Trennzeichen am Ende sind keine Kosmetik: Mit nur
        // einem lehnt Google ab, ohne den Grund zu nennen.
        assert!(text.ends_with('\u{1}'), "Abschluss fehlt");
        assert_eq!(text.matches('\u{1}').count(), 3, "falsche Anzahl Trennzeichen");
    }

    #[test]
    fn es_wird_kein_caret_a_geschrieben() {
        // Der Fehler, den die Dokumentation provoziert: Dort steht „^A",
        // gemeint ist das Byte 0x01. Wer die Zeichen abtippt, baut eine
        // Anmeldung, die überall abgelehnt wird.
        let antwort = XOauth2::neu("a@b.de", "T").antwort();
        assert!(!antwort.windows(2).any(|paar| paar == b"^A"), "literal ^A geschrieben");
        assert!(antwort.contains(&0x01));
    }

    #[test]
    fn ein_leeres_token_ergibt_trotzdem_gueltige_form() {
        // Kommt vor, wenn der Tresor nichts hergibt. Die Form muss stimmen,
        // damit der Server mit einer klaren Ablehnung antwortet statt mit
        // einem Protokollfehler.
        let text = String::from_utf8(XOauth2::neu("a@b.de", "").antwort()).expect("UTF-8");
        assert_eq!(text, "user=a@b.de\u{1}auth=Bearer \u{1}\u{1}");
    }

    #[test]
    fn auf_die_ablehnung_folgt_eine_leere_antwort() {
        use async_imap::Authenticator;
        let mut anmeldung = XOauth2::neu("a@b.de", "T");
        assert_eq!(anmeldung.process(b""), anmeldung.antwort());
        assert!(anmeldung.process(br#"{"status":"400"}"#).is_empty());
    }

    #[test]
    fn die_kurzform_traegt_dieselbe_anmeldung() {
        let anmeldung = XOauth2::neu("a@b.de", "T");
        let verfahren = anmeldung.verfahren();
        let kodiert = verfahren.strip_prefix("XOAUTH2 ").expect("Verfahren");
        let roh = base64::engine::general_purpose::STANDARD
            .decode(kodiert)
            .expect("Base64");
        assert_eq!(roh, anmeldung.antwort());
    }

    #[test]
    fn das_token_steht_in_keiner_fehlermeldung() {
        let anmeldung = XOauth2::neu("a@b.de", "ya29.GEHEIM");
        let text = format!("NO ya29.GEHEIM / {}", anmeldung.verfahren());
        let sauber = anmeldung.bereinigt(&text);
        assert_eq!(sauber, "NO … / XOAUTH2 …");
    }
}
