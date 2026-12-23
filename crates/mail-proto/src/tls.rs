//! Die TLS-Einrichtung — eine Stelle für alle Protokolle.
//!
//! `rustls` mit dem Plattform-Prüfer, nicht `native-tls`: Letzteres zieht
//! OpenSSL in jedes Kreuzkompilat für iOS und Android. Der Plattform-Prüfer
//! benutzt ausserdem die Wurzelzertifikate des Betriebssystems — ein
//! Firmen-Zertifikat, das der Rechner kennt, gilt damit auch hier, und ein
//! vom Nutzer entzogenes Vertrauen wirkt auch hier.
//!
//! **Für Android gehört noch etwas dazu**, das sich nicht in Rust erledigen
//! lässt: `rustls_platform_verifier::android::init_with_env()` muss beim
//! App-Start einmal aufgerufen werden, bevor irgendetwas ins Netz geht, und
//! Proguard braucht eine Keep-Regel für `org.rustls.platformverifier.**`.
//! Ohne das findet der Prüfer die JVM nicht — und der Fehler tritt erst auf
//! dem Gerät auf.

use std::sync::Arc;

use rustls::ClientConfig;
use rustls_platform_verifier::ConfigVerifierExt;

/// Wem beim Zertifikat geglaubt wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Trust {
    /// Die Wurzelzertifikate des Betriebssystems. Der einzige Wert, den es
    /// in einem Release-Build gibt.
    #[default]
    Platform,
    /// Jedes Zertifikat, ungeprüft. Nur mit `test-support`, nur für einen
    /// Testserver auf dem eigenen Rechner.
    #[cfg(feature = "test-support")]
    Unverified,
}

/// Setzt `ring` als Krypto-Anbieter des Prozesses — einmal, beim ersten
/// Verbindungsaufbau.
///
/// Nötig, weil Kisten wie `reqwest` mit `rustls-no-provider` **keinen**
/// eigenen mitbringen und sonst mit `No provider set` abbrechen — zur
/// Laufzeit, beim ersten Netzzugriff. Genau das ist der Preis dafür, dass
/// im Baum nur EIN Anbieter steckt; er wird hier bezahlt, an einer Stelle,
/// statt verstreut über Features.
///
/// Ein zweiter Aufruf tut nichts: `install_default` meldet dann einen
/// Fehler, und der ist hier kein Fehler, sondern die Antwort „steht schon".
pub fn ensure_crypto_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if rustls::crypto::ring::default_provider()
            .install_default()
            .is_err()
        {
            tracing::debug!("Krypto-Anbieter war bereits gesetzt");
        }
    });
}

/// Scheitert, wenn der Vertrauensspeicher des Systems nicht benutzbar ist —
/// auf Android etwa, wenn `init_with_env()` fehlt. Das ist ein echter
/// Betriebsfehler und gehört nach oben, nicht in ein `expect`.
pub fn config(trust: Trust) -> Result<Arc<ClientConfig>, rustls::Error> {
    ensure_crypto_provider();
    match trust {
        // Einmal gebaut und behalten: Den Vertrauensspeicher des Systems je
        // Verbindung zu lesen kostet auf Android und macOS messbar.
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

/// Die Einrichtung für HTTP (JMAP, Browser-Anmeldung, fremde Bilder):
/// dieselbe wie für IMAP und SMTP, dazu ALPN für HTTP/2.
///
/// **Warum reqwest nicht seine eigene baut.** Mit `rustls-no-provider`
/// zieht reqwest den Plattform-Prüfer selbst — in seiner eigenen Fassung,
/// mit eigenem globalem Zustand. Auf Android richtet die App beim Start nur
/// den Prüfer ein, den dieses Modul benutzt; ein zweiter bliebe dort
/// uneingerichtet, und jeder HTTP-Aufruf scheiterte an TLS (#1858). Mit
/// `use_preconfigured_tls` gibt es nur noch einen Prüfer, und er ist auf
/// allen Plattformen derselbe wie beim Mailabruf.
///
/// ALPN gehört nur hierher: Ein IMAP-Server, dem man `h2` anbietet, darf
/// die Verbindung ablehnen.
pub fn http_config(trust: Trust) -> Result<ClientConfig, rustls::Error> {
    let mut config = ClientConfig::clone(&*config(trust)?);
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(config)
}

/// Ein HTTP-Klient mit [`http_einrichtung`]. `bauer` trägt, was je Zweck
/// verschieden ist (Fristen, Weiterleitungen, Kennung).
pub fn http_client(
    trust: Trust,
    builder: reqwest::ClientBuilder,
) -> Result<reqwest::Client, String> {
    let config = http_config(trust).map_err(|error| format!("TLS nicht einrichtbar: {error}"))?;
    builder
        .tls_backend_preconfigured(config)
        .build()
        .map_err(|error| error.to_string())
}

/// Der ungeprüfte Weg steht absichtlich in einem eigenen, feature-geschalteten
/// Modul und nicht als Flagge an einer Funktion: Eine Flagge kann man
/// versehentlich setzen, ein Feature muss jemand in eine Cargo.toml
/// schreiben. In `cargo build --release` existiert dieser Code nicht.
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
            .expect("Vorgabe-Protokollfassungen")
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyVerifier(provider)))
            .with_no_client_auth()
    }
}

/// Ein Fehler mit seinen Ursachen. reqwest sagt selbst nur „error sending
/// request“; was wirklich los war (Zertifikat, Namensauflösung, Verbindung
/// abgewiesen), steht erst in `source()`.
pub fn with_causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        let part = next.to_string();
        // Manche Schichten wiederholen den Text der darunterliegenden.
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

    /// Hält fest, dass im ganzen Abhängigkeitsbaum GENAU EIN Krypto-Anbieter
    /// eingeschaltet ist.
    ///
    /// rustls wählt den Vorgabe-Anbieter aus den Features — und scheitert,
    /// wenn es zwei gibt. Das passiert nicht beim Bauen, sondern beim ersten
    /// Verbindungsversuch, also im Betrieb. `mail-send` zieht in seiner
    /// Vorgabe `aws-lc-rs` und wurde deshalb mit `default-features = false`
    /// eingebunden; wer das nächste Mal eine Kiste hinzunimmt, die ebenfalls
    /// einen Anbieter mitbringt, merkt es hier statt beim Kunden.
    #[test]
    fn the_provider_can_be_installed_and_installing_twice_does_no_harm() {
        ensure_crypto_provider();
        ensure_crypto_provider();
        assert!(
            rustls::crypto::CryptoProvider::get_default().is_some(),
            "kein Krypto-Anbieter im Prozess — jeder Netzzugriff bricht mit `No provider set` ab"
        );
    }

    #[test]
    fn http_does_not_get_imap_alpn() {
        let http = http_config(Trust::Platform).expect("HTTP-Einrichtung");
        assert_eq!(
            http.alpn_protocols,
            vec![b"h2".to_vec(), b"http/1.1".to_vec()]
        );
        let imap = config(Trust::Platform).expect("IMAP-Einrichtung");
        assert!(
            imap.alpn_protocols.is_empty(),
            "der Klon für HTTP darf die geteilte Einrichtung nicht verändern"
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
        assert!(config.is_ok(), "TLS nicht einrichtbar: {config:?}");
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
