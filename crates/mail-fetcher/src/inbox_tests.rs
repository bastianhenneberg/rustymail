use std::sync::{Arc, Mutex};

use mail_proto::{Flag, Folder, IdList, Page, ProtocolError};

use super::*;
/// An inbox, the oldest mail first: id and number of the mail.
#[derive(Default)]
struct Inner {
    mails: Vec<(String, u32)>,
    uidvalidity: Option<u32>,
    /// Like JMAP with `cannotCalculateChanges`: the cursor never helps.
    no_shortcut: bool,
    headers_rejected: bool,
    /// This often the whole folder was listed.
    listed: usize,
}

struct Server(Mutex<Inner>);

impl Server {
    fn change(&self, how: impl FnOnce(&mut Inner)) {
        how(&mut self.0.lock().unwrap());
    }
}

#[async_trait::async_trait]
impl AccountBackend for Server {
    async fn folders(&self) -> mail_proto::Result<Vec<Folder>> {
        Ok(vec![Folder {
            path: "m1".into(),
            name: "Inbox".into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: Some("inbox".into()),
            uidvalidity: None,
            highestmodseq: None,
        }])
    }
    async fn ids(&self, _: &str) -> mail_proto::Result<IdList> {
        let mut inner = self.0.lock().unwrap();
        inner.listed += 1;
        Ok(IdList {
            ids: inner.mails.iter().map(|(k, _)| k.clone()).collect(),
            uidvalidity: inner.uidvalidity,
            cursor: Some(inner.mails.len().to_string()),
        })
    }
    async fn new_ids(
        &self,
        _: &str,
        uidvalidity: Option<u32>,
        cursor: &str,
    ) -> mail_proto::Result<Option<IdList>> {
        let inner = self.0.lock().unwrap();
        if inner.no_shortcut || inner.uidvalidity != uidvalidity {
            return Ok(None);
        }
        let from: usize = cursor.parse().unwrap();
        Ok(Some(IdList {
            ids: inner.mails[from..].iter().map(|(k, _)| k.clone()).collect(),
            uidvalidity,
            cursor: Some(inner.mails.len().to_string()),
        }))
    }
    async fn headers_of(
        &self,
        _: &str,
        _: Option<u32>,
        ids: &[String],
    ) -> mail_proto::Result<Option<Vec<Headers>>> {
        assert!(ids.len() <= HEADERS_PER_REQUEST);
        let inner = self.0.lock().unwrap();
        if inner.headers_rejected {
            return Err(ProtocolError::Unexpected("Test".into()));
        }
        let asked = inner.mails.iter().filter(|(k, _)| ids.contains(k));
        Ok(Some(asked.map(|(k, n)| header(k, *n)).collect()))
    }
    async fn raw_message_at(&self, _: &str, location: &Location) -> mail_proto::Result<RawLookup> {
        let inner = self.0.lock().unwrap();
        if inner.uidvalidity != location.uidvalidity {
            return Ok(RawLookup::UidValidityChanged);
        }
        let mail = inner.mails.iter().find(|(k, _)| *k == location.id);
        Ok(mail.map_or(RawLookup::Gone, |(_, n)| {
            RawLookup::Found(format!("Mail {n}").into_bytes())
        }))
    }

    async fn headers(&self, _: &str, _: Option<&str>, _: u32) -> mail_proto::Result<Page> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn set_flags(&self, _: &str, _: &str, _: &[Flag], _: &[Flag]) -> mail_proto::Result<()> {
        Ok(())
    }
    async fn move_message(&self, _: &str, _: &str, _: &str) -> mail_proto::Result<()> {
        Ok(())
    }
    async fn append(&self, _: &str, _: &[u8], _: i64, _: &[Flag]) -> mail_proto::Result<()> {
        Ok(())
    }
    async fn find_by_message_id(&self, _: &str, _: &str) -> mail_proto::Result<mail_proto::Lookup> {
        Ok(mail_proto::Lookup::Absent)
    }
    async fn delete_permanently(&self, _: &str, _: &Location) -> mail_proto::Result<bool> {
        Ok(true)
    }
    async fn create_drafts_folder(&self) -> mail_proto::Result<String> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
        Ok(())
    }
}

fn header(id: &str, number: u32) -> Headers {
    Headers {
        id: id.to_owned(),
        message_id: Some(format!("m{number}@x")),
        in_reply_to: None,
        references: Vec::new(),
        subject: format!("Mail {number}"),
        from_name: None,
        from: "eva@x.example".into(),
        to: Vec::new(),
        cc: Vec::new(),
        sent_at: i64::from(number),
        received_at: None,
        auto_submitted: "no".into(),
        size: 1,
        flags: Vec::new(),
    }
}

struct Setup {
    connection: Connection,
    server: Arc<Server>,
}

impl Setup {
    fn new(inbox: InboxLocation, inner: Inner) -> Self {
        let server = Arc::new(Server(Mutex::new(inner)));
        Self {
            connection: Connection {
                backend: server.clone(),
                inbox,
            },
            server,
        }
    }

    fn imap(mails: impl Iterator<Item = u32>) -> Self {
        Self::new(
            InboxLocation::Inbox,
            Inner {
                mails: mails.map(|n| (n.to_string(), n)).collect(),
                uidvalidity: Some(1),
                ..Inner::default()
            },
        )
    }

    async fn initial_position(&self) -> InboxPosition {
        initial_position(&self.connection)
            .await
            .expect("initial position")
    }

    async fn round(&self, position: &mut InboxPosition) -> InboxRound {
        find_new(&self.connection, position).await.expect("round")
    }

    /// One round, and hand over everything pending.
    async fn fetch(&self, position: &mut InboxPosition) -> Vec<String> {
        self.round(position).await;
        let mut texts = Vec::new();
        for mail in position.pending.clone() {
            match read(&*self.connection.backend, position, &mail).await {
                Ok(InboxRead::Message(message)) => {
                    assert_eq!(message.id, checksum(&message.raw));
                    texts.push(String::from_utf8(message.raw).unwrap());
                    position.done(&mail);
                }
                other => panic!("{other:?}"),
            }
        }
        texts
    }
}

fn texts(numbers: impl Iterator<Item = u32>) -> Vec<String> {
    numbers.map(|n| format!("Mail {n}")).collect()
}

#[tokio::test]
async fn after_a_pause_every_mail_comes_exactly_once() {
    let setup = Setup::imap(1..=30);
    let mut position = setup.initial_position().await;
    assert!(setup.fetch(&mut position).await.is_empty(), "all old");

    setup
        .server
        .change(|i| i.mails.extend((31..=480).map(|n| (n.to_string(), n))));
    assert_eq!(setup.fetch(&mut position).await, texts(31..=480));
    assert!(setup.fetch(&mut position).await.is_empty());
    let listed = setup.server.0.lock().unwrap().listed;
    assert_eq!(listed, 1, "list everything only when switching on");
}

/// The cursor is already behind both, only the younger one is done.
#[tokio::test]
async fn a_stuck_mail_does_not_get_lost() {
    let setup = Setup::imap(1..=3);
    let mut position = setup.initial_position().await;
    setup
        .server
        .change(|i| i.mails.extend([("4".into(), 4), ("5".into(), 5)]));
    assert_eq!(setup.round(&mut position).await.new, 2);
    let younger = position.pending[1].clone();
    position.done(&younger);

    assert_eq!(setup.round(&mut position).await.new, 0);
    assert_eq!(setup.fetch(&mut position).await, texts(4..=4));
}

/// Present 1..=5, plus 6 fetched and 7 found but not fetched. Then the server
/// renumbers, and 8 is added.
#[tokio::test]
async fn a_new_uidvalidity_brings_nothing_twice_and_loses_nothing() {
    let setup = Setup::imap(1..=5);
    let mut position = setup.initial_position().await;
    setup.server.change(|i| i.mails.push(("6".into(), 6)));
    assert_eq!(setup.fetch(&mut position).await, texts(6..=6));
    setup.server.change(|i| i.mails.push(("7".into(), 7)));
    setup.round(&mut position).await;
    let seven = position.pending[0].clone();

    setup.server.change(|i| {
        i.uidvalidity = Some(2);
        // UID 7 is another mail now.
        i.mails = (1..=8).map(|n| ((n + 1).to_string(), n)).collect();
    });
    let result = read(&*setup.connection.backend, &position, &seven).await;
    assert_eq!(result.expect("read"), InboxRead::Renumbered);

    let mut copy = position.clone();
    assert!(setup.round(&mut copy).await.renumbered);
    assert_eq!(setup.fetch(&mut position).await, texts(7..=8));
    assert_eq!(position.uidvalidity, Some(2));
    assert!(setup.fetch(&mut position).await.is_empty());
}

#[tokio::test]
async fn of_two_equal_mails_the_second_is_new() {
    let setup = Setup::imap(1..=1);
    let mut position = setup.initial_position().await;
    setup.server.change(|i| {
        i.uidvalidity = Some(2);
        i.mails = vec![("10".into(), 1), ("11".into(), 1)];
    });
    setup.round(&mut position).await;
    let pending: Vec<_> = position.pending.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(pending, ["11"]);
}

/// JMAP: ids without order, and the server cannot name changes.
#[tokio::test]
async fn ids_as_text_and_without_shortcut() {
    let inner = Inner {
        mails: vec![("zz".into(), 1), ("b".into(), 2)],
        no_shortcut: true,
        ..Inner::default()
    };
    let setup = Setup::new(InboxLocation::ByRole, inner);
    let mut position = setup.initial_position().await;
    assert_eq!(position.path, "m1");
    // Moved in with an old date: it is in front of all others.
    setup.server.change(|i| {
        i.mails.insert(0, ("mm".into(), 3));
        i.mails.push(("a".into(), 4));
    });
    assert_eq!(setup.fetch(&mut position).await, texts(3..=4));
    assert!(setup.fetch(&mut position).await.is_empty());

    // The server moved: all ids are new.
    setup.server.change(|i| {
        i.mails = (1..=5).map(|n| (format!("new{n}"), n)).collect();
    });
    assert_eq!(setup.fetch(&mut position).await, texts(5..=5));
}

/// Without headers, after a renumbering everything old would be new and go
/// out.
#[tokio::test]
async fn a_refusal_is_an_error_and_leaves_the_position_as_it_is() {
    let setup = Setup::imap(1..=3);
    let mut position = setup.initial_position().await;
    let before = position.clone();
    setup.server.change(|i| {
        i.mails.push(("4".into(), 4));
        i.headers_rejected = true;
    });
    assert!(initial_position(&setup.connection).await.is_err());
    assert!(find_new(&setup.connection, &mut position).await.is_err());
    assert_eq!(position, before);

    setup.server.change(|i| i.headers_rejected = false);
    assert_eq!(setup.fetch(&mut position).await, texts(4..=4));
}

#[tokio::test]
async fn what_is_gone_does_not_stay_pending() {
    let setup = Setup::imap(1..=1);
    let mut position = setup.initial_position().await;
    setup.server.change(|i| i.mails.push(("2".into(), 2)));
    setup.round(&mut position).await;
    let mail = position.pending[0].clone();
    setup.server.change(|i| i.mails.truncate(1));
    let result = read(&*setup.connection.backend, &position, &mail).await;
    assert_eq!(result.expect("read"), InboxRead::Gone);
    position.gone(&mail);
    assert!(position.pending.is_empty() && !position.known.contains_key("2"));
}
