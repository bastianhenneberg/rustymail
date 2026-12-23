//! XOAUTH2 gegen den echten Stalwart.
//!
//! Die gelungene Anmeldung prüft inzwischen `oauth_gegen_greenmail` in
//! mail-core: Seit die Anmeldedaten in derselben Zeile stehen (SASL-IR),
//! nimmt GreenMail sie an. Stalwart beherrscht beide Formen (gemessen am
//! 12.11.2026); hier bleibt das echte Zertifikat und die echte Ablehnung.
//!
//! Warum nicht gegen eine Attrappe: Ein selbstgebauter IMAP-Server prüft am
//! Ende das eigene Verständnis des Protokolls, nicht das des Servers. Die
//! erste Fassung dieses Tests tat genau das — und blieb hängen.
//!
//! **Was dieser Test zeigt:** TLS gegen ein echtes Zertifikat, die
//! Aushandlung von `AUTHENTICATE XOAUTH2`, die Behandlung der leeren
//! Aufforderung und die Übersetzung der Ablehnung in `AnmeldungAbgelehnt`.
//! **Was er nicht zeigen kann:** eine erfolgreiche Anmeldung — dafür braucht
//! es ein echtes OAuth-Token, und das setzt eine registrierte Anwendung bei
//! Google beziehungsweise Microsoft voraus.
//!
//! ```sh
//! RUSTYMAIL_IMAP_HOST=mail.example.de RUSTYMAIL_IMAP_USER=post@example.de \
//!   cargo test -p mail-proto --test xoauth2_gegen_stalwart -- --ignored
//! ```

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ServerAccess, TlsMode};

fn access(secret: &str, auth_method: AuthMethod) -> ServerAccess {
    ServerAccess {
        host: std::env::var("RUSTYMAIL_IMAP_HOST")
            .expect("RUSTYMAIL_IMAP_HOST setzen — siehe Kopf dieser Datei"),
        port: 993,
        username: std::env::var("RUSTYMAIL_IMAP_USER").expect("RUSTYMAIL_IMAP_USER setzen"),
        secret: secret.to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method,
        send: None,
    }
}

#[tokio::test]
#[ignore = "braucht einen erreichbaren echten IMAP-Server"]
async fn an_invalid_token_arrives_as_a_login_error() {
    // Der Weg bis hierher ist der eigentliche Prüfpunkt: TLS mit
    // Zertifikatsprüfung gegen den Systemspeicher, `AUTHENTICATE XOAUTH2`,
    // die leere Aufforderung, die Antwort im vorgeschriebenen Format — und
    // erst ganz am Ende die Ablehnung.
    //
    // Für die Oberfläche zählt die ART des Fehlers: Nur bei
    // `AnmeldungAbgelehnt` zeigt sie „neu anmelden" statt „später nochmal
    // versuchen". Ein abgelaufenes Token sieht für den Server genauso aus
    // wie dieses erfundene.
    let backend = ImapBackend::new(access("kein-gueltiges-token", AuthMethod::XOauth2));

    let error = backend.folders().await.expect_err("muss scheitern");
    assert!(
        matches!(error, mail_proto::ProtocolError::LoginRejected(_)),
        "falsche Fehlerart — die Oberfläche zeigt dann das Falsche an: {error:?}"
    );
}

#[tokio::test]
#[ignore = "braucht einen erreichbaren echten IMAP-Server"]
async fn a_wrong_password_is_reported_differently_from_an_outage() {
    // Gegenprobe zur Passwort-Anmeldung, damit beide Wege dieselbe
    // Fehlerart liefern.
    let backend = ImapBackend::new(access("falsch", AuthMethod::Password));

    let error = backend.folders().await.expect_err("muss scheitern");
    assert!(
        matches!(error, mail_proto::ProtocolError::LoginRejected(_)),
        "falsche Fehlerart: {error:?}"
    );
}
