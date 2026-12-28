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

    let declared = response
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
    if response
        .content_length()
        .is_some_and(|length| length as usize > MAX_SIZE)
    {
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_image_too_big().to_owned(),
        ));
    }

    let not_an_image =
        || ProtocolError::Unexpected(mail_texts::proto_image_not_an_image(&declared));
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
        // What is no image is not read to the end.
        if content.len() >= SIGNATURE_LENGTH && media_type(&declared, &content).is_none() {
            return Err(not_an_image());
        }
    }
    let media_type = media_type(&declared, &content).ok_or_else(not_an_image)?;
    Ok((content, media_type))
}

/// As many bytes as [`media_type`] looks at.
const SIGNATURE_LENGTH: usize = 12;

/// The media type of an image, or `None` if it is none.
///
/// The first bytes decide, not the label: storage services hand out logos as
/// `binary/octet-stream`, and some programs attach inline images as
/// `application/octet-stream`. Every browser shows them all the same (WHATWG
/// MIME Sniffing, 6.1), only RustyMail left a gap (#12048). Without a known
/// signature the label counts, as for SVG, which is text.
pub fn media_type(declared: &str, content: &[u8]) -> Option<String> {
    let known = match content {
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    };
    let declared = declared.trim().to_ascii_lowercase();
    known
        .map(str::to_owned)
        .or_else(|| declared.starts_with("image/").then_some(declared))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";

    /// A server that answers one request with these headers and this body.
    async fn serve(content_type: &str, body: &[u8]) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("port");
        let address = format!("http://{}/logo", listener.local_addr().expect("address"));
        let mut response = format!(
            "HTTP/1.1 200 OK\r\n{content_type}Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend_from_slice(body);
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("request");
            let mut request = [0u8; 2048];
            // One packet is the whole request here; what it says does not matter.
            let _read = stream.read(&mut request).await.expect("request");
            stream.write_all(&response).await.ok();
        });
        address
    }

    /// A logo from a storage service: an image, only labelled wrongly or not at all.
    #[tokio::test]
    async fn a_mislabelled_image_is_an_image_all_the_same() {
        for label in [
            "Content-Type: image/png\r\n",
            "Content-Type: binary/octet-stream\r\n",
            "Content-Type: application/octet-stream\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "",
        ] {
            let (content, kind) = fetch(&serve(label, PNG).await)
                .await
                .unwrap_or_else(|error| panic!("{label:?}: {error}"));
            assert_eq!((content.as_slice(), kind.as_str()), (PNG, "image/png"));
        }
    }

    /// Counter-check: a label alone makes nothing an image, except where the
    /// content cannot tell (SVG is text).
    #[tokio::test]
    async fn what_is_no_image_stays_out() {
        let page = b"<!doctype html><p>Anmelden</p>";
        for label in [
            "Content-Type: text/html\r\n",
            "Content-Type: binary/octet-stream\r\n",
            "",
        ] {
            assert!(fetch(&serve(label, page).await).await.is_err(), "{label:?}");
        }
        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
        let (_, kind) = fetch(&serve("Content-Type: image/svg+xml\r\n", svg).await)
            .await
            .expect("SVG");
        assert_eq!(kind, "image/svg+xml");
    }

    #[test]
    fn the_first_bytes_name_the_format() {
        for (content, kind) in [
            (&b"\xff\xd8\xff\xe0"[..], "image/jpeg"),
            (b"GIF89a", "image/gif"),
            (b"RIFF\x10\0\0\0WEBPVP8 ", "image/webp"),
        ] {
            assert_eq!(media_type("", content).as_deref(), Some(kind));
        }
        // Another RIFF file, and a signature broken off.
        assert_eq!(media_type("", b"RIFF\x10\0\0\0WAVEfmt "), None);
        assert_eq!(media_type("application/octet-stream", b"\x89PNG"), None);
    }
}
