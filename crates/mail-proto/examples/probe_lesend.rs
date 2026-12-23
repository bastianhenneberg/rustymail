//! Rein lesende Probe gegen den echten Stalwart.
//!
//! Gibt KEINE Inhalte aus — nur Zahlen. Was in diesem Postfach steht, ist
//! Kundenpost und gehoert nicht in ein Protokoll.

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ServerAccess, TlsMode};

#[tokio::main]
async fn main() {
    let access = ServerAccess {
        host: std::env::var("PROBE_HOST").unwrap(),
        port: 993,
        username: std::env::var("PROBE_USER").unwrap(),
        secret: std::env::var("PROBE_PASS").unwrap(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    };

    // KEIN neu_ungeprueft: Das echte Let's-Encrypt-Zertifikat soll gegen den
    // Vertrauensspeicher des Systems geprueft werden. Genau das ist hier mit
    // zu beweisen.
    let backend = ImapBackend::new(access);

    match backend.folders().await {
        Ok(folders) => {
            println!("Ordner: {}", folders.len());
            for o in &folders {
                println!("  {} (Rolle {:?})", o.name, o.role);
            }

            let inbox = folders
                .iter()
                .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
                .expect("INBOX");

            match backend.headers(&inbox.path, None, 5).await {
                Ok(page) => {
                    println!("Kopfzeilen geholt: {}", page.headers.len());
                    let with_subject = page
                        .headers
                        .iter()
                        .filter(|k| !k.subject.is_empty())
                        .count();
                    let with_date = page.headers.iter().filter(|k| k.sent_at > 0).count();
                    let with_sender = page.headers.iter().filter(|k| !k.from.is_empty()).count();
                    let fetched = page
                        .headers
                        .iter()
                        .filter(|k| k.flags.contains(&mail_proto::Flag::Seen))
                        .count();
                    println!(
                        "  mit Betreff: {with_subject}, mit Datum: {with_date}, mit Absender: {with_sender}, davon gelesen: {fetched}"
                    );
                    println!(
                        "  Umlaute im Betreff dekodiert: {}",
                        page.headers.iter().all(|k| !k.subject.contains("=?"))
                    );
                }
                Err(f) => println!("Kopfzeilen: FEHLER {f}"),
            }
        }
        Err(f) => println!("Ordner: FEHLER {f}"),
    }
}
