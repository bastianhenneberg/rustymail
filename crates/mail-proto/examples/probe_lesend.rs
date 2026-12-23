//! Read-only probe against the real Stalwart.
//!
//! Prints NO content — only numbers. What is in this mailbox is customer
//! mail and does not belong in a log.

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ServerAccess, TlsMode};

#[tokio::main]
async fn main() {
    let host = std::env::var("PROBE_HOST").unwrap();
    // Examples are test builds too; whoever sets the variable means this server.
    mail_proto::test_net::allow_host(&host);
    let access = ServerAccess {
        host,
        port: 993,
        username: std::env::var("PROBE_USER").unwrap(),
        secret: std::env::var("PROBE_PASS").unwrap(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    };

    // NOT new_unverified: the real Let's Encrypt certificate is to be checked
    // against the system's trust store. Proving exactly that is part of the
    // point here.
    let backend = ImapBackend::new(access);

    match backend.folders().await {
        Ok(folders) => {
            println!("folders: {}", folders.len());
            for o in &folders {
                println!("  {} (role {:?})", o.name, o.role);
            }

            let inbox = folders
                .iter()
                .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
                .expect("INBOX");

            match backend.headers(&inbox.path, None, 5).await {
                Ok(page) => {
                    println!("headers fetched: {}", page.headers.len());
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
                        "  with subject: {with_subject}, with date: {with_date}, with sender: {with_sender}, of which seen: {fetched}"
                    );
                    println!(
                        "  umlauts in subject decoded: {}",
                        page.headers.iter().all(|k| !k.subject.contains("=?"))
                    );
                }
                Err(f) => println!("headers: ERROR {f}"),
            }
        }
        Err(f) => println!("folders: ERROR {f}"),
    }
}
