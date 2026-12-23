//! SASL XOAUTH2 — the login Gmail and Outlook require.
//!
//! The format is in no RFC but in the documentation of Google and
//! Microsoft, and both require it to the character:
//!
//! ```text
//! user=<address>^Aauth=Bearer <token>^A^A
//! ```
//!
//! `^A` is the control character 0x01, not the character sequence "^A". Both
//! separators at the end belong to it — with only one Google rejects the
//! login, and the error message does not mention the reason.
//!
//! The client sends this string base64-encoded right in the command line
//! (SASL-IR, RFC 4959) — that is how both providers show it in their
//! documentation, and both announce `SASL-IR` (measured on 14.12.2026).
//! If a server would rather get it only after its empty challenge, it gets
//! it that way too. `async-imap` encodes the responses to challenges
//! itself; so raw bytes are returned there.

use base64::Engine;

/// The response to the XOAUTH2 challenge.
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

    /// The string that is sent — without Base64.
    pub fn response(&self) -> Vec<u8> {
        format!(
            "user={}\x01auth=Bearer {}\x01\x01",
            self.username, self.token
        )
        .into_bytes()
    }

    /// The argument for `AUTHENTICATE` with the login on the same line.
    pub fn mechanism(&self) -> String {
        format!("XOAUTH2 {}", self.encoded())
    }

    fn encoded(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(self.response())
    }

    /// Removes the token from an error message. Some servers send the
    /// rejected login back in plain text (Stalwart, 12.11.2026), and error
    /// messages end up in the log and on the screen.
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
        // An empty challenge means: the server did not take the short form
        // and wants the login now. One with content is the REJECTION (a JSON
        // block with the reason); it takes an empty response, only after
        // that does the tagged NO come.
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
        let response = XOauth2::new("post@beispiel.example", "ya29.TOKEN").response();
        let text = String::from_utf8(response).expect("UTF-8");

        assert_eq!(
            text,
            "user=post@beispiel.example\u{1}auth=Bearer ya29.TOKEN\u{1}\u{1}"
        );
        // The two separators at the end are not cosmetic: with only one
        // Google rejects the login without naming the reason.
        assert!(text.ends_with('\u{1}'), "terminator missing");
        assert_eq!(
            text.matches('\u{1}').count(),
            3,
            "wrong number of separators"
        );
    }

    #[test]
    fn no_caret_a_is_written() {
        // The mistake the documentation invites: it says "^A", meaning the
        // byte 0x01. Whoever types the characters builds a login that is
        // rejected everywhere.
        let response = XOauth2::new("a@b.example", "T").response();
        assert!(
            !response.windows(2).any(|pair| pair == b"^A"),
            "literal ^A written"
        );
        assert!(response.contains(&0x01));
    }

    #[test]
    fn an_empty_token_still_gives_a_valid_form() {
        // Happens when the keyring yields nothing. The form has to be right
        // so that the server answers with a clear rejection instead of a
        // protocol error.
        let text = String::from_utf8(XOauth2::new("a@b.example", "").response()).expect("UTF-8");
        assert_eq!(text, "user=a@b.example\u{1}auth=Bearer \u{1}\u{1}");
    }

    #[test]
    fn rejection_is_followed_by_an_empty_response() {
        use async_imap::Authenticator;
        let mut login = XOauth2::new("a@b.example", "T");
        assert_eq!(login.process(b""), login.response());
        assert!(login.process(br#"{"status":"400"}"#).is_empty());
    }

    #[test]
    fn the_short_form_carries_the_same_login() {
        let login = XOauth2::new("a@b.example", "T");
        let mechanism = login.mechanism();
        let encoded = mechanism.strip_prefix("XOAUTH2 ").expect("mechanism");
        let raw = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .expect("Base64");
        assert_eq!(raw, login.response());
    }

    #[test]
    fn the_token_appears_in_no_error_message() {
        let login = XOauth2::new("a@b.example", "ya29.GEHEIM");
        let text = format!("NO ya29.GEHEIM / {}", login.mechanism());
        let clean = login.sanitized(&text);
        assert_eq!(clean, "NO … / XOAUTH2 …");
    }
}
