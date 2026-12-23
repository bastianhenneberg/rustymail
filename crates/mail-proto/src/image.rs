//! Fetch an image from a foreign server — only if the person wants it.
//!
//! An external image in a mail is a read receipt: fetching it tells the
//! sender that, when and from which address the mail was read. That is why
//! the UI fetches it only on an explicit click per message, or for a sender
//! the person has allowed and the mail server confirms
//! (`Kern::bilderstand`). And that is why nothing goes along here that
//! reveals more than needed: no Referer, no cookies, a generic
//! User-Agent.

use std::time::Duration;

use crate::{ProtocolError, Result};

/// No image in a mail needs more. A server that sends more is broken or
/// is after something else.
pub const MAX_SIZE: usize = 10 * 1024 * 1024;

/// Fetches an image. Returns content and media type.
pub async fn fetch(address: &str) -> Result<(Vec<u8>, String)> {
    let lower = address.trim().to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_image_only_http(address),
        ));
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

    let mut response = client.get(address.trim()).send().await.map_err(|error| {
        #[cfg(feature = "test-support")]
        if let Some(refused) = crate::test_net::refusal(&error) {
            return ProtocolError::Unreachable(refused.to_string());
        }
        ProtocolError::Unreachable(error.to_string())
    })?;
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
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_image_not_an_image(&content_type),
        ));
    }
    if response
        .content_length()
        .is_some_and(|length| length as usize > MAX_SIZE)
    {
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_image_too_big().to_owned(),
        ));
    }

    // Read chunk by chunk and count along: Content-Length can be missing or lie.
    let mut content = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
    {
        content.extend_from_slice(&chunk);
        if content.len() > MAX_SIZE {
            return Err(ProtocolError::Unexpected(
                mail_texts::proto_image_too_big().to_owned(),
            ));
        }
    }
    Ok((content, content_type))
}
