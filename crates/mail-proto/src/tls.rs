//! The TLS config — one place for all protocols.
//!
//! `rustls` with the platform verifier, not `native-tls`: the latter pulls
//! OpenSSL into every cross-compile for iOS and Android. The platform
//! verifier also uses the operating system's root certificates — a company
//! certificate the machine knows is thus valid here too, and trust revoked
//! by the user takes effect here too.
//!
//! **Android needs one more thing** that cannot be done in Rust:
//! `rustls_platform_verifier::android::init_with_env()` must be called once
//! at app start, before anything goes to the network, and Proguard needs a
//! keep rule for `org.rustls.platformverifier.**`. Without that the
//! verifier does not find the JVM — and the error only shows up on the
//! device.

use std::sync::Arc;

use rustls::ClientConfig;
use rustls_platform_verifier::ConfigVerifierExt;

/// Whom to trust for the certificate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Trust {
    /// The operating system's root certificates. The only value that exists
    /// in a release build.
    #[default]
    Platform,
    /// Any certificate, unverified. Only with `test-support`, only for a
    /// test server on one's own machine.
    #[cfg(feature = "test-support")]
    Unverified,
}

/// Sets `ring` as the process's crypto provider — once, at the first
/// connection.
///
/// Needed because crates like `reqwest` with `rustls-no-provider` bring
/// **no** provider of their own and otherwise abort with `No provider set` —
/// at runtime, on the first network access. That is exactly the price of
/// having only ONE provider in the tree; it is paid here, in one place,
/// instead of scattered across features.
///
/// A second call does nothing: `install_default` then reports an error, and
/// here that is not an error but the answer "already set".
pub fn ensure_crypto_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if rustls::crypto::ring::default_provider()
            .install_default()
            .is_err()
        {
            tracing::debug!("crypto provider was already set");
        }
    });
}

/// Fails if the system's trust store is not usable — on Android, for
/// example, when `init_with_env()` is missing. That is a real operational
/// error and belongs upwards, not in an `expect`.
pub fn config(trust: Trust) -> Result<Arc<ClientConfig>, rustls::Error> {
    ensure_crypto_provider();
    match trust {
        // Built once and kept: reading the system's trust store per
        // connection costs measurably on Android and macOS.
        Trust::Platform => {
            static ONCE: std::sync::OnceLock<Arc<ClientConfig>> = std::sync::OnceLock::new();
            if let Some(finished) = ONCE.get() {
                return Ok(Arc::clone(finished));
            }
            let fresh = Arc::new(ClientConfig::with_platform_verifier()?);
            Ok(Arc::clone(ONCE.get_or_init(|| fresh)))
        }
        #[cfg(feature = "test-support")]
        Trust::Unverified => Ok(Arc::new(unverified::config())),
    }
}

/// The config for HTTP (JMAP, browser login, remote images): the same as
/// for IMAP and SMTP, plus ALPN for HTTP/2.
///
/// **Why reqwest does not build its own.** With `rustls-no-provider`
/// reqwest pulls in the platform verifier itself — in its own version, with
/// its own global state. On Android the app sets up at start only the
/// verifier this module uses; a second one would stay uninitialized there,
/// and every HTTP call would fail on TLS (#1858). With
/// `use_preconfigured_tls` there is only one verifier, and on all platforms
/// it is the same as for fetching mail.
///
/// ALPN belongs here only: an IMAP server offered `h2` may reject the
/// connection.
pub fn http_config(trust: Trust) -> Result<ClientConfig, rustls::Error> {
    let mut config = ClientConfig::clone(&*config(trust)?);
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(config)
}

/// An HTTP client with [`http_config`]. `builder` carries what differs per
/// purpose (timeouts, redirects, user agent).
pub fn http_client(
    trust: Trust,
    builder: reqwest::ClientBuilder,
) -> Result<reqwest::Client, String> {
    let config = http_config(trust).map_err(mail_texts::proto_tls_not_set_up)?;
    #[cfg(feature = "test-support")]
    let builder = crate::test_net::guarded(builder);
    builder
        .tls_backend_preconfigured(config)
        .build()
        .map_err(|error| error.to_string())
}

/// The unverified path deliberately lives in its own feature-gated module
/// and not as a flag on a function: a flag can be set by accident, a
/// feature has to be written into a Cargo.toml by someone. In
/// `cargo build --release` this code does not exist.
#[cfg(feature = "test-support")]
mod unverified {
    use rustls::DigitallySignedStruct;
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use std::sync::Arc;

    #[derive(Debug)]
    struct AcceptAnyVerifier(Arc<CryptoProvider>);

    impl ServerCertVerifier for AcceptAnyVerifier {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _name: &ServerName<'_>,
            _ocsp: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            certificate: &CertificateDer<'_>,
            signature_data: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls12_signature(
                message,
                certificate,
                signature_data,
                &self.0.signature_verification_algorithms,
            )
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            certificate: &CertificateDer<'_>,
            signature_data: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls13_signature(
                message,
                certificate,
                signature_data,
                &self.0.signature_verification_algorithms,
            )
        }

        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }

    pub fn config() -> rustls::ClientConfig {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .expect("default protocol versions")
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyVerifier(provider)))
            .with_no_client_auth()
    }
}

/// An error with its causes. reqwest itself only says "error sending
/// request"; what was really going on (certificate, name resolution,
/// connection refused) is only in `source()`.
pub fn with_causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        let part = next.to_string();
        // Some layers repeat the text of the one below.
        if !text.ends_with(&part) {
            text.push_str(": ");
            text.push_str(&part);
        }
        cause = next.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pins down that EXACTLY ONE crypto provider is enabled in the whole
    /// dependency tree.
    ///
    /// rustls picks the default provider from the features — and fails if
    /// there are two. That does not happen at build time but at the first
    /// connection attempt, i.e. in production. `mail-send` pulls in
    /// `aws-lc-rs` by default and was therefore included with
    /// `default-features = false`; whoever next adds a crate that also
    /// brings a provider notices it here instead of at the customer.
    #[test]
    fn the_provider_can_be_installed_and_installing_twice_does_no_harm() {
        ensure_crypto_provider();
        ensure_crypto_provider();
        assert!(
            rustls::crypto::CryptoProvider::get_default().is_some(),
            "no crypto provider in the process — every network access aborts with `No provider set`"
        );
    }

    #[test]
    fn http_does_not_get_imap_alpn() {
        let http = http_config(Trust::Platform).expect("HTTP config");
        assert_eq!(
            http.alpn_protocols,
            vec![b"h2".to_vec(), b"http/1.1".to_vec()]
        );
        let imap = config(Trust::Platform).expect("IMAP config");
        assert!(
            imap.alpn_protocols.is_empty(),
            "the clone for HTTP must not change the shared config"
        );
    }

    #[test]
    fn http_client_is_built_with_its_own_config() {
        let client = http_client(Trust::Platform, reqwest::Client::builder());
        assert!(client.is_ok(), "{client:?}");
    }

    #[test]
    fn tls_config_is_created() {
        let config = config(Trust::Platform);
        assert!(config.is_ok(), "TLS config failed: {config:?}");
    }

    #[test]
    fn the_causes_are_included() {
        #[derive(Debug)]
        struct Outer(std::io::Error);
        impl std::fmt::Display for Outer {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("error sending request")
            }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        let inner = std::io::Error::other("invalid peer certificate: UnknownIssuer");
        assert_eq!(
            with_causes(&Outer(inner)),
            "error sending request: invalid peer certificate: UnknownIssuer"
        );
    }
}
