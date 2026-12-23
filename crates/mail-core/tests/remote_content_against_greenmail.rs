//! Images of an allowed sender, all the way through: SMTP, IMAP, sync,
//! thread, remote content state, fetch (#11657).
//!
//! Own user that GreenMail creates itself on the first SMTP delivery
//! (password is the address) — see `sent_against_greenmail.rs`.
//!
//! ```sh
//! cargo test -p mail-core --test remote_content_against_greenmail -- --ignored
//! ```

mod support;

use std::sync::{Arc, Mutex};

use mail_core::{
    ConnectionSettings, Core, CoreConfig, MailProtocol, NewAccount, RemoteContentPermission,
    TlsMode,
};
use support::{PocketKeyring, Recorder};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const ADDRESS: &str = "bilderprobe@localhost";
const SHOP: &str = "shop@beispiel.example";

async fn submit(mail: &str) {
    let stream = TcpStream::connect(("127.0.0.1", 3025)).await.expect("SMTP");
    let (read, mut compose) = stream.into_split();
    let mut rows = BufReader::new(read).lines();
    let commands = [
        String::new(),
        "HELO test\r\n".to_owned(),
        "MAIL FROM:<irgendwer@x.example>\r\n".to_owned(),
        format!("RCPT TO:<{ADDRESS}>\r\n"),
        "DATA\r\n".to_owned(),
        format!("{mail}\r\n.\r\n"),
        "QUIT\r\n".to_owned(),
    ];
    for command in commands {
        compose.write_all(command.as_bytes()).await.expect("SMTP");
        let row = rows.next_line().await.expect("SMTP").expect("response");
        assert!(row.starts_with(['2', '3']), "SMTP: {row}");
    }
}

/// A foreign server that records which image someone fetched.
async fn image_server() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let address = format!("http://{}", listener.local_addr().expect("address"));
    let fetched: Arc<Mutex<Vec<String>>> = Arc::default();
    let save = fetched.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buffer = [0u8; 2048];
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
            let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
            save.lock().unwrap().push(path);
            let response = "HTTP/1.1 200 OK\r\nContent-Type: image/gif\r\n\
                           Content-Length: 6\r\nConnection: close\r\n\r\nGIF89a";
            stream.write_all(response.as_bytes()).await.ok();
        }
    });
    (address, fetched)
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn the_genuine_mail_loads_at_once_the_forged_one_does_not() {
    let (server, fetched) = image_server().await;
    // Each run recognises its own mails by the subject.
    let run = uuid::Uuid::new_v4().simple().to_string();
    for (kind, check) in [
        ("echt", "dkim=pass header.d=beispiel.example; dmarc=pass"),
        ("falsch", "dkim=fail header.d=beispiel.example; dmarc=fail"),
    ] {
        submit(&format!(
            "Authentication-Results: mx.localhost; {check}\r\n\
             From: Shop <{SHOP}>\r\nTo: {ADDRESS}\r\nSubject: {kind} {run}\r\n\
             Message-ID: <{kind}.{run}@beispiel.example>\r\n\
             Date: Sat, 19 Dec 2026 10:00:00 +0000\r\n\
             MIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
             <p>Angebote</p><img src=\"{server}/{kind}.gif\">"
        ))
        .await;
    }

    let dir = tempfile::tempdir().expect("directory");
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Recorder::default()),
    )
    .expect("core");
    let account = core
        .create_account(NewAccount {
            sender_name: None,
            label: "Bilderprobe".into(),
            address: ADDRESS.into(),
            protocol: MailProtocol::Imap,
            connection: ConnectionSettings {
                host: "localhost".into(),
                port: 3993,
                username: ADDRESS.into(),
                tls_mode: TlsMode::Tls,
                auth_method: mail_core::AuthMethod::Password,
                provider: None,
                jmap_session: None,
                smtp_host: None,
                smtp_port: None,
            },
            secret: ADDRESS.into(),
        })
        .await
        .expect("create");
    let inbox = format!("{account}/INBOX");
    core.folders(account).await.expect("folders");
    core.sync(inbox.clone()).await.expect("sync");

    let mut ids = Vec::new();
    for kind in ["echt", "falsch"] {
        let rows = core
            .threads(inbox.clone(), None, 200)
            .await
            .expect("list")
            .rows;
        let row = rows
            .iter()
            .find(|row| row.subject == format!("{kind} {run}"))
            .expect("mail in the list");
        let thread = core
            .thread(inbox.clone(), row.thread_id.clone())
            .await
            .expect("thread");
        ids.push(thread[0].id.clone());
    }

    // What a UI does: load where the core says "allowed".
    let open = async || {
        let all = core.remote_content_state(ids.clone()).await.expect("state");
        for (state, kind) in all.iter().zip(["echt", "falsch"]) {
            assert_eq!(state.sender, SHOP);
            if state.permission == RemoteContentPermission::Allowed {
                let image = core.remote_image(format!("{server}/{kind}.gif")).await;
                assert_eq!(image.expect("image").content, b"GIF89a");
            }
        }
        all.iter().map(|state| state.permission).collect::<Vec<_>>()
    };

    use RemoteContentPermission::{Allowed, NotAllowed, Unverified};
    assert_eq!(open().await, [NotAllowed, NotAllowed]);
    assert!(
        fetched.lock().unwrap().is_empty(),
        "no fetch without permission"
    );

    core.set_remote_content(SHOP.into()).await.expect("set");
    assert_eq!(open().await, [Allowed, Unverified]);
    assert_eq!(*fetched.lock().unwrap(), ["/echt.gif"]);

    core.remove_remote_content(SHOP.into())
        .await
        .expect("remove");
    assert_eq!(open().await, [NotAllowed, NotAllowed]);
    assert_eq!(*fetched.lock().unwrap(), ["/echt.gif"]);
}
