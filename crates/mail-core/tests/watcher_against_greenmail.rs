//! Neue Post kommt von selbst — gegen GreenMail, Benutzer `abgleich`.
//!
//! Der Kern hängt über einen Zwischenstecker am Server: Der leitet nur
//! weiter, kann aber alle Verbindungen auf einmal kappen. So stirbt die
//! IDLE-Verbindung, wie sie im Alltag stirbt — das Ende kommt aus dem Netz,
//! nicht aus einem Testschalter im Code.
//!
//! ```sh
//! cargo test -p mail-core --test watcher_against_greenmail -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `--test-threads=1`: Alle Tests liefern in denselben Eingang ein.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mail_core::{
    ConnectionSettings, Core, CoreConfig, Event, EventListener, Keyring, MailProtocol, NewAccount,
    Result, TlsMode,
};
use mail_proto::{Flag, AccountBackend};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

const USERNAME: &str = "abgleich";

#[derive(Default)]
struct PocketKeyring {
    content: Mutex<HashMap<String, String>>,
}

impl Keyring for PocketKeyring {
    fn read(&self, id: String) -> Result<Option<String>> {
        Ok(self.content.lock().unwrap().get(&id).cloned())
    }
    fn write(&self, id: String, secret: String) -> Result<()> {
        self.content.lock().unwrap().insert(id, secret);
        Ok(())
    }
    fn delete(&self, id: String) -> Result<()> {
        self.content.lock().unwrap().remove(&id);
        Ok(())
    }
}

/// Reicht die Ereignisse des Kerns in einen Kanal — wie der Desktop.
struct Channel(mpsc::UnboundedSender<Event>);

impl EventListener for Channel {
    fn on_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

/// Leitet an GreenMail (IMAPS 3993) weiter; `kappen` reisst alle
/// bestehenden Verbindungen ab, neue gehen weiter durch.
struct Proxy {
    port: u16,
    streams: Arc<Mutex<Vec<tokio::task::AbortHandle>>>,
}

impl Proxy {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binden");
        let port = listener.local_addr().unwrap().port();
        let streams = Arc::new(Mutex::new(Vec::new()));
        let list = streams.clone();
        tokio::spawn(async move {
            while let Ok((mut inner, _)) = listener.accept().await {
                let task = tokio::spawn(async move {
                    let Ok(mut outer) = tokio::net::TcpStream::connect(("127.0.0.1", 3993)).await
                    else {
                        return;
                    };
                    let _ = tokio::io::copy_bidirectional(&mut inner, &mut outer).await;
                });
                list.lock().unwrap().push(task.abort_handle());
            }
        });
        Self { port, streams }
    }

    fn drop_connections(&self) -> usize {
        let mut streams = self.streams.lock().unwrap();
        let count = streams.iter().filter(|l| !l.is_finished()).count();
        for stream in streams.drain(..) {
            stream.abort();
        }
        count
    }
}

fn draft(port: u16) -> NewAccount {
    NewAccount {
        sender_name: None,
        label: "Beobachter".into(),
        address: format!("{USERNAME}@localhost"),
        protocol: MailProtocol::Imap,
        connection: ConnectionSettings {
            host: "127.0.0.1".into(),
            port,
            username: USERNAME.into(),
            tls_mode: TlsMode::Tls,
            auth_method: mail_core::AuthMethod::Password,
            provider: None,
            jmap_session: None,
            smtp_host: None,
            smtp_port: None,
        },
        secret: "geheim".into(),
    }
}

/// „Ein anderes Gerät" — direkt am Server, nicht über den Zwischenstecker.
fn other_device() -> mail_proto::imap::ImapBackend {
    mail_proto::imap::ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".to_owned(),
        port: 3993,
        username: USERNAME.to_owned(),
        secret: "geheim".to_owned(),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

/// Liefert eine Mail über SMTP (GreenMail 3025, Klartext) ein — so, wie
/// Post wirklich ankommt.
async fn submit(subject: &str) {
    let stream = tokio::net::TcpStream::connect(("127.0.0.1", 3025))
        .await
        .expect("SMTP erreichbar");
    let (read, mut compose) = stream.into_split();
    let mut read = BufReader::new(read);
    let mut row = String::new();
    async fn response(read: &mut BufReader<tokio::net::tcp::OwnedReadHalf>, row: &mut String) {
        loop {
            row.clear();
            read.read_line(row).await.expect("SMTP-Antwort");
            assert!(row.starts_with('2') || row.starts_with('3'), "SMTP: {row}");
            // Mehrzeilige Antworten: „250-…" bis „250 …".
            if row.as_bytes().get(3) != Some(&b'-') {
                return;
            }
        }
    }
    response(&mut read, &mut row).await;
    for command in [
        "HELO test\r\n".to_owned(),
        "MAIL FROM:<absender@beispiel.de>\r\n".to_owned(),
        format!("RCPT TO:<{USERNAME}@localhost>\r\n"),
        "DATA\r\n".to_owned(),
        format!(
            "From: absender@beispiel.de\r\nTo: {USERNAME}@localhost\r\nSubject: {subject}\r\n\
             Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n\r\nGehört dem Beobachter-Test.\r\n.\r\n"
        ),
        "QUIT\r\n".to_owned(),
    ] {
        compose.write_all(command.as_bytes()).await.expect("SMTP");
        response(&mut read, &mut row).await;
    }
}

struct Setup {
    core: Arc<Core>,
    events: mpsc::UnboundedReceiver<Event>,
    account: String,
    inbox: String,
    plug: Proxy,
    _dir: tempfile::TempDir,
}

async fn set_up() -> Setup {
    let plug = Proxy::start().await;
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let (sender, events) = mpsc::unbounded_channel();
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Channel(sender)),
    )
    .expect("Kern");
    let account = core
        .create_account(draft(plug.port))
        .await
        .expect("anlegen");
    let inbox = core
        .folders(account.clone())
        .await
        .expect("Ordner")
        .into_iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX")
        .id;
    core.sync(inbox.clone()).await.expect("erster Abgleich");
    Setup {
        core,
        events,
        account,
        inbox,
        plug,
        _dir: dir,
    }
}

impl Setup {
    /// Wartet auf ein `AbgleichFertig` des Eingangs mit Änderung, nach dem
    /// `betreff` in der Liste steht. Gibt die Zeit zurück, oder `None` nach
    /// `hoechstens`.
    async fn until_visible(&mut self, subject: &str, at_most: Duration) -> Option<Duration> {
        let start = Instant::now();
        loop {
            let rest = at_most.checked_sub(start.elapsed())?;
            let event = tokio::time::timeout(rest, self.events.recv())
                .await
                .ok()??;
            if let Event::SyncFinished {
                folder_id,
                changed: true,
                ..
            } = event
                && folder_id == self.inbox
            {
                let rows = self
                    .core
                    .threads(self.inbox.clone(), None, 5000)
                    .await
                    .expect("Liste")
                    .rows;
                if rows.iter().any(|z| z.subject == subject) {
                    return Some(start.elapsed());
                }
            }
        }
    }

    fn clear(&mut self) {
        while self.events.try_recv().is_ok() {}
    }
}

fn tag() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "braucht den GreenMail-Container"]
async fn new_mail_comes_through_idle_and_again_after_the_drop() {
    let mut setup = set_up().await;
    // Takt 5 s statt 60: Flaggen eines anderen Geräts meldet GreenMail im
    // IDLE nicht, die kommen über den Takt des gezeigten Ordners. Neue Post
    // muss trotzdem weit unter dem Takt da sein — sonst kam sie nicht über
    // die Klingel.
    let interval = Duration::from_secs(5);
    let watch = setup
        .core
        .clone()
        .watch_with(setup.account.clone(), interval, true)
        .await
        .expect("beobachten");
    watch.show_folder(Some(setup.inbox.clone()));
    // Die Klingel braucht eine Anmeldung; danach gleicht der Beobachter
    // einmal nach.
    tokio::time::sleep(Duration::from_secs(2)).await;
    setup.clear();

    // 1. Neue Post, per SMTP.
    let subject = format!("Neu per IDLE {}", tag());
    let start = Instant::now();
    submit(&subject).await;
    let smtp = start.elapsed();
    let duration = setup
        .until_visible(&subject, Duration::from_secs(10))
        .await
        .expect("neue Post ohne Klick sichtbar");
    println!(
        "MESSUNG IDLE: sichtbar {} ms nach Beginn des Einlieferns (SMTP selbst {} ms)",
        (smtp + duration).as_millis(),
        smtp.as_millis()
    );
    assert!(
        smtp + duration < Duration::from_millis(1500),
        "nicht über die Klingel"
    );

    // 1b. Zwei Mails kurz hintereinander. Die zweite kommt, während die
    // Klingel nach der ersten DONE sagt oder der Abgleich läuft — ihr
    // EXISTS trifft dann außerhalb eines IDLE ein und darf nicht verloren
    // gehen (gefunden am 14.12.2026 in der Oberfläche).
    tokio::time::sleep(Duration::from_millis(500)).await;
    setup.clear();
    let first = format!("Schub eins {}", tag());
    let second = format!("Schub zwei {}", tag());
    let start = Instant::now();
    submit(&first).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    submit(&second).await;
    let mut both = None;
    while start.elapsed() < interval - Duration::from_secs(1) {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let rows = setup
            .core
            .threads(setup.inbox.clone(), None, 5000)
            .await
            .unwrap()
            .rows;
        if rows.iter().any(|z| z.subject == first) && rows.iter().any(|z| z.subject == second) {
            both = Some(start.elapsed());
            break;
        }
    }
    let both = both.expect("beide Mails eines Schubs über die Klingel, nicht erst im Takt");
    println!("MESSUNG Schub: beide sichtbar nach {} ms", both.as_millis());

    // 2. Auf einem anderen Gerät gelesen.
    let id = other_device()
        .headers("INBOX", None, 5)
        .await
        .expect("Kopfzeilen")
        .headers
        .into_iter()
        .find(|k| k.subject == subject)
        .expect("die neue Mail")
        .id;
    setup.clear();
    let start = Instant::now();
    other_device()
        .set_flags("INBOX", &id, &[Flag::Seen], &[])
        .await
        .expect("gelesen setzen");
    let read = loop {
        let Ok(Some(event)) = tokio::time::timeout(interval * 2, setup.events.recv()).await else {
            break None;
        };
        if let Event::SyncFinished { changed: true, .. } = event {
            let rows = setup
                .core
                .threads(setup.inbox.clone(), None, 5000)
                .await
                .unwrap()
                .rows;
            if rows.iter().any(|z| z.subject == subject && !z.unread) {
                break Some(start.elapsed());
            }
        }
    };
    let read = read.expect("gelesen auf dem anderen Gerät kommt an");
    println!(
        "MESSUNG Takt {} s: „gelesen“ eines anderen Geräts nach {} ms",
        interval.as_secs(),
        read.as_millis()
    );

    // 3. Die Leitung reisst ab — Klingel und gemerkte Sitzung zugleich.
    let dropped = setup.plug.drop_connections();
    println!("gekappt: {dropped} Verbindungen");
    assert!(dropped >= 1, "die Klingel hing am Zwischenstecker");
    tokio::time::sleep(Duration::from_millis(500)).await;
    setup.clear();
    let subject = format!("Nach dem Kappen {}", tag());
    let start = Instant::now();
    submit(&subject).await;
    let duration = setup
        .until_visible(&subject, Duration::from_secs(15))
        .await
        .expect("der Beobachter hat sich erholt");
    let total = start.elapsed().min(duration + Duration::from_secs(1));
    println!(
        "MESSUNG nach dem Kappen: sichtbar {} ms nach Beginn des Einlieferns",
        total.as_millis()
    );
    // Unter dem Takt: über die NEUE Klingel, nicht über den Rückfall.
    assert!(
        total < Duration::from_millis(1500),
        "neue Klingel läutet nicht"
    );

    watch.stop();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "braucht den GreenMail-Container"]
async fn without_a_notifier_new_mail_comes_on_the_tick() {
    let mut setup = set_up().await;
    let interval = Duration::from_secs(2);
    let watch = setup
        .core
        .clone()
        .watch_with(setup.account.clone(), interval, false)
        .await
        .expect("beobachten");
    tokio::time::sleep(Duration::from_millis(500)).await;
    setup.clear();

    let subject = format!("Im Takt {}", tag());
    let start = Instant::now();
    submit(&subject).await;
    let duration = setup
        .until_visible(&subject, interval * 3)
        .await
        .expect("neue Post im Takt sichtbar");
    println!(
        "MESSUNG Takt {} s: sichtbar nach {} ms",
        interval.as_secs(),
        (start.elapsed().min(duration + interval)).as_millis()
    );
    assert!(duration <= interval + Duration::from_secs(1));
    watch.stop();
}

/// Die Ereignisse seit dem letzten Abruf: die Betreffs je `NeuePost`, und
/// ob ein `AbgleichFertig` mit Änderung dabei war.
fn new_mail_since(setup: &mut Setup) -> (Vec<Vec<String>>, bool) {
    let mut new_mail = Vec::new();
    let mut changed = false;
    while let Ok(event) = setup.events.try_recv() {
        match event {
            Event::NewMail { messages, .. } => {
                new_mail.push(messages.into_iter().map(|new| new.subject).collect())
            }
            Event::SyncFinished { changed: true, .. } => changed = true,
            _ => {}
        }
    }
    (new_mail, changed)
}

/// `NeuePost` gegen einen echten IMAP-Server: Eine eingelieferte Mail meldet
/// sich, einmal. Gelesen und markiert auf einem anderen Gerät ändern den
/// Bestand (`AbgleichFertig` mit Änderung — die Gegenprobe, dass der
/// Abgleich sie gesehen hat), melden aber keine neue Post.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "braucht den GreenMail-Container"]
async fn new_mail_only_for_new_messages_not_for_flags() {
    let mut setup = set_up().await;
    setup.clear();
    let subject = format!("Benachrichtigung {}", tag());

    submit(&subject).await;
    setup
        .core
        .sync(setup.inbox.clone())
        .await
        .expect("Abgleich");
    let (new_mail, changed) = new_mail_since(&mut setup);
    assert!(changed);
    assert_eq!(new_mail, [[subject.clone()]], "die neue Mail meldet sich");

    setup
        .core
        .sync(setup.inbox.clone())
        .await
        .expect("Abgleich");
    assert!(new_mail_since(&mut setup).0.is_empty(), "nur einmal");

    let id = other_device()
        .headers("INBOX", None, 5)
        .await
        .expect("Kopfzeilen")
        .headers
        .into_iter()
        .find(|k| k.subject == subject)
        .expect("die neue Mail")
        .id;
    for flag in [Flag::Seen, Flag::Flagged] {
        other_device()
            .set_flags("INBOX", &id, std::slice::from_ref(&flag), &[])
            .await
            .expect("Flagge setzen");
        setup
            .core
            .sync(setup.inbox.clone())
            .await
            .expect("Abgleich");
        let (new_mail, changed) = new_mail_since(&mut setup);
        assert!(changed, "{flag:?} beim Abgleich angekommen");
        assert!(new_mail.is_empty(), "{flag:?} ist keine neue Post");
    }
}
