//! A refused login, as a person reads it (#11978).
//!
//! The server's own words help (“Application-specific password required”),
//! but they come in the packaging of a library, and some servers send the
//! login back in them. What ends up in the log and on the screen is cleaned.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::{AuthMethod, ProtocolError};

/// Longer than any sensible answer, short enough for a message on a phone.
const MAX_ANSWER_CHARS: usize = 200;

/// `answer`: what the server said, without the packaging; empty if nothing.
pub(crate) fn login_rejected(
    method: AuthMethod,
    username: &str,
    secret: &str,
    answer: &str,
) -> ProtocolError {
    let answer = cleaned(username, secret, answer);
    ProtocolError::LoginRejected(match (method, answer.is_empty()) {
        (AuthMethod::Password, true) => mail_texts::proto_credentials_refused().to_owned(),
        (AuthMethod::Password, false) => mail_texts::proto_credentials_refused_answer(answer),
        (AuthMethod::XOauth2, true) => mail_texts::proto_access_refused().to_owned(),
        (AuthMethod::XOauth2, false) => mail_texts::proto_access_refused_answer(answer),
    })
}

fn cleaned(username: &str, secret: &str, answer: &str) -> String {
    let mut text = crate::sasl::XOauth2::new(username, secret).sanitized(answer);
    // In every form in which the login went out: LOGIN sends the secret with
    // escapes, AUTHENTICATE and AUTH encode it, alone or with the name.
    let escaped = secret.replace('\\', "\\\\").replace('"', "\\\"");
    let forms = [
        STANDARD.encode(format!("\0{username}\0{secret}")),
        STANDARD.encode(format!("{username}\0{username}\0{secret}")),
        STANDARD.encode(secret),
        escaped,
    ];
    if !secret.is_empty() {
        for form in forms {
            text = text.replace(&form, "…");
        }
    }
    // "[AUTHENTICATIONFAILED] …": a code for programs.
    let words = match text.trim_start().strip_prefix('[') {
        Some(rest) => rest
            .split_once(']')
            .map_or(text.as_str(), |(_, words)| words),
        None => text.as_str(),
    };
    let one_line: Vec<&str> = words
        .split(|ch: char| ch.is_whitespace() || ch.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    let one_line = one_line.join(" ");
    match one_line.char_indices().nth(MAX_ANSWER_CHARS) {
        Some((end, _)) => format!("{}…", &one_line[..end]),
        None => one_line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn password(secret: &str, answer: &str) -> String {
        match login_rejected(AuthMethod::Password, "eva@x.example", secret, answer) {
            ProtocolError::LoginRejected(text) => text,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_answer_comes_without_code_and_line_breaks() {
        assert_eq!(
            password(
                "geheim",
                "[AUTHENTICATIONFAILED] Authentication\r\n failed.\x07"
            ),
            mail_texts::proto_credentials_refused_answer("Authentication failed.")
        );
        for silent in ["", "  ", "[AUTHENTICATIONFAILED]"] {
            assert_eq!(
                password("geheim", silent),
                mail_texts::proto_credentials_refused()
            );
        }
        let long = password("geheim", &"ä".repeat(5000));
        assert!(long.chars().count() < 400);
    }

    #[test]
    fn the_secret_is_in_no_form_in_the_text() {
        let secret = "ge\"heim\\1";
        let sent = [
            secret.to_owned(),
            "ge\\\"heim\\\\1".to_owned(),
            STANDARD.encode(secret),
            STANDARD.encode(format!("\0eva@x.example\0{secret}")),
            STANDARD.encode(crate::sasl::XOauth2::new("eva@x.example", secret).response()),
        ];
        for form in sent {
            for method in [AuthMethod::Password, AuthMethod::XOauth2] {
                let answer = format!("no such login: {form}!");
                let text = login_rejected(method, "eva@x.example", secret, &answer).to_string();
                assert!(!text.contains(&form), "{text}");
                assert!(text.contains("no such login: …!"), "{text}");
            }
        }
    }
}
