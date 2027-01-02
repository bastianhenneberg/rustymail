use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mail_proto::{AccountBackend, Flag, ProtocolError};
use mail_store::MessageRow;

use super::*;
use crate::account::{AuthMethod, ConnectionSettings, MailProtocol, NewAccount, TlsMode};
use crate::core::CoreConfig;
use crate::draft::DraftContent;
use crate::event::EventListener;
use crate::keyring::Keyring;

const ME: &str = "ich@beispiel.example";
const RAW: &[u8] = b"From: Kunde <kunde@beispiel.example>\r\nTo: ich@beispiel.example\r\n\
    Subject: Ziegel\r\nMessage-ID: <ziegel@beispiel.example>\r\n\r\nWann kommen sie?\r\n";

// ------------------------------------------------------------------ Showing

fn message(folder: &str, from: &str, at: i64, subject: &str, flags: &str) -> ThreadMessage {
    ThreadMessage {
        folder_id: folder.into(),
        from_address: from.into(),
        subject: subject.into(),
        flags: flags.into(),
        sent_at: at,
    }
}

fn foreign(at: i64, flags: &str) -> ThreadMessage {
    message("k/INBOX", "eva@x.example", at, "Ziegel", flags)
}

fn sent(at: i64, subject: &str, flags: &str) -> ThreadMessage {
    message("k/Sent", ME, at, subject, flags)
}

fn shows(messages: &[ThreadMessage]) -> bool {
    answered(messages, Some("k/Sent"), ME)
}

#[test]
fn the_flag_counts_on_the_last_message_from_somebody_else() {
    assert!(!shows(&[foreign(10, "gelesen")]));
    assert!(shows(&[foreign(10, "gelesen,beantwortet")]));
    assert!(
        !shows(&[foreign(10, "beantwortet"), foreign(20, "")]),
        "a new question is open again"
    );
    assert!(
        !shows(&[foreign(10, "weitergeleitet")]),
        "forwarded is not shown"
    );
    assert!(
        !shows(&[foreign(10, "nichtbeantwortet")]),
        "whole words only"
    );
}

#[test]
fn an_own_message_afterwards_counts_without_the_flag() {
    assert!(shows(&[foreign(10, ""), sent(20, "Re: Ziegel", "gelesen")]));
    assert!(
        !shows(&[foreign(10, ""), sent(20, "Re: Ziegel", ""), foreign(30, "")]),
        "answered, and then came another one"
    );
    let mut alias = sent(20, "Re: Ziegel", "");
    alias.from_address = "vertrieb@beispiel.example".into();
    assert!(
        shows(&[foreign(10, ""), alias]),
        "sent under another own address"
    );
    let copy = message("k/INBOX", " Ich@Beispiel.example", 20, "Re: Ziegel", "");
    assert!(
        shows(&[foreign(10, ""), copy]),
        "a copy to oneself in the inbox"
    );
}

#[test]
fn forwards_drafts_and_own_threads_do_not_count() {
    assert!(!shows(&[foreign(10, ""), sent(20, "WG: Ziegel", "")]));
    assert!(!shows(&[foreign(10, ""), sent(20, "Fwd: Ziegel", "")]));
    assert!(!shows(&[
        foreign(10, ""),
        sent(20, "Re: Ziegel", "entwurf")
    ]));
    assert!(
        !shows(&[sent(20, "Ziegel", "beantwortet")]),
        "only own mail: there is nobody to answer"
    );
    assert!(!shows(&[]));
}

// ------------------------------------------------------------------ Setting

#[derive(Default)]
struct Fake {
    secrets: Mutex<std::collections::HashMap<String, String>>,
    events: Mutex<Vec<Event>>,
}

impl Keyring for Fake {
    fn read(&self, id: String) -> Result<Option<String>> {
        Ok(self.secrets.lock().unwrap().get(&id).cloned())
    }
    fn write(&self, id: String, secret: String) -> Result<()> {
        self.secrets.lock().unwrap().insert(id, secret);
        Ok(())
    }
    fn delete(&self, id: String) -> Result<()> {
        self.secrets.lock().unwrap().remove(&id);
        Ok(())
    }
}

impl EventListener for Fake {
    fn on_event(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }
}

/// Accepts mail and remembers which flags were set, unless told otherwise.
#[derive(Default)]
struct Server {
    refuses_mail: AtomicBool,
    refuses_flags: AtomicBool,
    without_keywords: AtomicBool,
    flags: Mutex<Vec<(String, String, Vec<Flag>)>>,
}

fn down() -> ProtocolError {
    ProtocolError::NotImplemented("Test")
}

#[async_trait::async_trait]
impl AccountBackend for Server {
    async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
        Ok(Vec::new())
    }
    async fn headers(
        &self,
        _: &str,
        _: Option<&str>,
        _: u32,
    ) -> mail_proto::Result<mail_proto::Page> {
        Err(down())
    }
    async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
        Ok(RAW.to_vec())
    }
    async fn set_flags(
        &self,
        path: &str,
        id: &str,
        set: &[Flag],
        _: &[Flag],
    ) -> mail_proto::Result<()> {
        if self.refuses_flags.load(Ordering::SeqCst) {
            return Err(down());
        }
        self.flags
            .lock()
            .unwrap()
            .push((path.into(), id.into(), set.to_vec()));
        Ok(())
    }
    async fn supports_own_keywords(&self, _: &str) -> mail_proto::Result<bool> {
        Ok(!self.without_keywords.load(Ordering::SeqCst))
    }
    async fn move_message(&self, _: &str, _: &str, _: &str) -> mail_proto::Result<()> {
        Ok(())
    }
    async fn append(&self, _: &str, _: &[u8], _: i64, _: &[Flag]) -> mail_proto::Result<()> {
        Ok(())
    }
    async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
        if self.refuses_mail.load(Ordering::SeqCst) {
            return Err(down());
        }
        Ok(())
    }
    async fn find_by_message_id(&self, _: &str, _: &str) -> mail_proto::Result<mail_proto::Lookup> {
        Ok(mail_proto::Lookup::Absent)
    }
    async fn delete_permanently(
        &self,
        _: &str,
        _: &mail_proto::Location,
    ) -> mail_proto::Result<bool> {
        Ok(true)
    }
    async fn create_drafts_folder(&self) -> mail_proto::Result<String> {
        Err(down())
    }
}

struct Setup {
    core: Arc<Core>,
    server: Arc<Server>,
    fake: Arc<Fake>,
    account: String,
    _dir: tempfile::TempDir,
}

impl Setup {
    fn inbox(&self) -> String {
        format!("{}/INBOX", self.account)
    }

    fn write(&self, folder: &str, number: &str) {
        let folder_id = format!("{}/{folder}", self.account);
        let mut store = self.core.store().expect("store");
        store
            .save_folder(&folder_id, &self.account, folder, '/')
            .expect("folder");
        store
            .write_messages(&[MessageRow {
                id: format!("{folder_id}/{number}"),
                account_id: self.account.clone(),
                folder_id,
                server_id: number.into(),
                message_id: Some("ziegel@beispiel.example".into()),
                thread_key: "t".into(),
                subject: "Ziegel".into(),
                subject_normalized: "ziegel".into(),
                from_name: None,
                from_address: "kunde@beispiel.example".into(),
                sent_at: 1,
                received_at: None,
                auto_submitted: None,
                size: 1,
                flags: "gelesen,$wichtig".into(),
                seen: true,
                flagged: false,
                has_attachment: false,
                recipients: None,
            }])
            .expect("write");
    }

    async fn draft(&self, kind: ComposeKind) {
        self.core
            .save_draft(
                "e".into(),
                1,
                DraftContent {
                    account_id: self.account.clone(),
                    kind,
                    reference_local_id: Some(format!("{}/1", self.inbox())),
                    to: "kunde@beispiel.example".into(),
                    cc: String::new(),
                    bcc: String::new(),
                    subject: "Re: Ziegel".into(),
                    text: "Am Montag.".into(),
                    with_signature: false,
                    document: None,
                },
            )
            .await
            .expect("save");
    }

    async fn row(&self, folder: &str) -> bool {
        let page = self
            .core
            .threads(format!("{}/{folder}", self.account), None, 10)
            .await
            .expect("list");
        page.rows[0].answered
    }

    fn at_server(&self) -> Vec<(String, String, Vec<Flag>)> {
        self.server.flags.lock().unwrap().clone()
    }

    async fn pending(&self) -> u32 {
        self.core
            .pending_jobs(self.account.clone())
            .await
            .expect("queue")
    }
}

/// One mail from a customer in the inbox, never opened.
async fn setup() -> Setup {
    let dir = tempfile::tempdir().expect("directory");
    let fake = Arc::new(Fake::default());
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        fake.clone(),
        fake.clone(),
    )
    .expect("core");
    let account = core
        .create_account(NewAccount {
            sender_name: None,
            label: "Ich".into(),
            address: ME.into(),
            protocol: MailProtocol::Imap,
            connection: ConnectionSettings {
                host: "127.0.0.1".into(),
                port: 1,
                username: ME.into(),
                tls_mode: TlsMode::Tls,
                auth_method: AuthMethod::Password,
                provider: None,
                jmap_session: None,
                smtp_host: None,
                smtp_port: None,
            },
            secret: "geheim".into(),
        })
        .await
        .expect("create");
    let server = Arc::new(Server::default());
    core.saved_backends()
        .expect("connections")
        .insert(account.clone(), server.clone());
    let setup = Setup {
        core,
        server,
        fake,
        account,
        _dir: dir,
    };
    setup.write("INBOX", "1");
    setup
}

#[tokio::test]
async fn a_sent_reply_flags_the_message_here_and_at_the_server() {
    let setup = setup().await;
    setup.draft(ComposeKind::Reply).await;
    assert!(!setup.row("INBOX").await, "written is not sent");
    assert!(setup.at_server().is_empty());

    setup.core.send_draft("e".into()).await.expect("send");

    assert!(setup.row("INBOX").await);
    assert_eq!(
        setup.at_server(),
        [("INBOX".into(), "1".into(), vec![Flag::Answered])]
    );
    assert_eq!(setup.pending().await, 0);
    let flags = setup
        .core
        .store()
        .unwrap()
        .thread_messages(&setup.inbox(), None, "t")
        .unwrap();
    assert_eq!(
        flags[0].flags, "gelesen,$wichtig,beantwortet",
        "the others stay"
    );
    assert!(
        setup.fake.events.lock().unwrap().iter().any(
            |event| matches!(event, Event::SyncFinished { folder_id, changed: true, .. }
                if *folder_id == setup.inbox())
        ),
        "the list learns about it"
    );
}

#[tokio::test]
async fn a_refused_reply_flags_nothing() {
    let setup = setup().await;
    setup.draft(ComposeKind::ReplyAll).await;
    setup.server.refuses_mail.store(true, Ordering::SeqCst);

    setup
        .core
        .send_draft("e".into())
        .await
        .expect_err("refused");
    setup
        .core
        .reply(setup.inbox(), "t".into(), "Am Montag.".into())
        .await
        .expect_err("refused");

    assert!(!setup.row("INBOX").await);
    assert!(setup.at_server().is_empty());
    assert_eq!(setup.pending().await, 0, "nothing waits in the queue");

    // The same draft, once the server takes it.
    setup.server.refuses_mail.store(false, Ordering::SeqCst);
    setup.core.send_draft("e".into()).await.expect("send");
    assert!(setup.row("INBOX").await);
}

#[tokio::test]
async fn without_a_connection_the_flag_waits_in_the_queue() {
    let setup = setup().await;
    setup.server.refuses_flags.store(true, Ordering::SeqCst);
    setup
        .core
        .reply(setup.inbox(), "t".into(), "Am Montag.".into())
        .await
        .expect("the mail is out, that is what counts");
    assert!(setup.row("INBOX").await);
    assert_eq!(setup.pending().await, 1);

    setup.server.refuses_flags.store(false, Ordering::SeqCst);
    setup
        .core
        .process_queue(setup.account.clone())
        .await
        .expect("queue");
    assert_eq!(
        setup.at_server(),
        [("INBOX".into(), "1".into(), vec![Flag::Answered])]
    );
    assert_eq!(setup.pending().await, 0);
}

#[tokio::test]
async fn a_forward_is_flagged_as_such_and_not_shown() {
    let setup = setup().await;
    setup.draft(ComposeKind::Forward).await;
    setup.core.send_draft("e".into()).await.expect("send");
    assert_eq!(
        setup.at_server(),
        [("INBOX".into(), "1".into(), vec![Flag::Forwarded])]
    );
    assert!(!setup.row("INBOX").await);
}

#[tokio::test]
async fn a_server_without_keywords_gets_no_forwarded_job_that_sticks() {
    let setup = setup().await;
    setup.server.without_keywords.store(true, Ordering::SeqCst);
    setup.draft(ComposeKind::Forward).await;
    setup.core.send_draft("e".into()).await.expect("send");
    assert!(setup.at_server().is_empty());
    assert_eq!(setup.pending().await, 0);
}

/// While the reply was being written, the mail went into the archive.
#[tokio::test]
async fn a_moved_message_is_found_by_its_message_id() {
    let setup = setup().await;
    setup.draft(ComposeKind::Reply).await;
    setup
        .core
        .adopt_reference("e", true)
        .await
        .expect("reference");
    setup
        .core
        .store()
        .unwrap()
        .forget_message(&format!("{}/1", setup.inbox()))
        .expect("forget");
    setup.write("Archiv", "9");

    setup.core.send_draft("e".into()).await.expect("send");
    assert_eq!(
        setup.at_server(),
        [("Archiv".into(), "9".into(), vec![Flag::Answered])]
    );
    assert!(setup.row("Archiv").await);
}
