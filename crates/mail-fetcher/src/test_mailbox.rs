//! A mailbox in memory for unit tests that fails exactly where a real server
//! only fails by chance: in the middle of saving, or between writing and
//! reading back.

use std::collections::HashMap;
use std::sync::Mutex;

use mail_proto::{
    AccountBackend, AccountMetadata, Flag, Folder, Headers, IdList, Location, Lookup, Page,
    ProtocolError, Result,
};

/// What goes wrong on the next write.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The connection breaks, nothing arrived.
    BreaksBefore,
    /// The connection breaks, but what was written is there.
    BreaksAfter,
    /// Like `BreaksBefore`, and afterwards the server does not answer at all.
    StaysGone,
    Login,
}

#[derive(Default)]
struct State {
    /// Message-IDs of the saved messages.
    mails: Vec<String>,
    notes: HashMap<String, String>,
    note_after: Option<String>,
    fault: Option<Fault>,
    gone: bool,
}

pub(crate) struct TestMailbox {
    state: Mutex<State>,
    /// The search by Message-ID finds nothing (the index lags behind).
    pub search_blind: bool,
    pub supports_notes: bool,
    /// What [`AccountBackend::folders`] reports. Without one, an error.
    pub folders: Option<Vec<Folder>>,
}

impl TestMailbox {
    pub fn new() -> Self {
        Self {
            state: Mutex::default(),
            search_blind: false,
            supports_notes: true,
            folders: None,
        }
    }

    /// Another device overwrites the note right after this one.
    pub fn note_after(&self, value: String) {
        self.state.lock().unwrap().note_after = Some(value);
    }

    pub fn inject(&self, fault: Fault) {
        self.state.lock().unwrap().fault = Some(fault);
    }

    /// How many messages are really at the server.
    pub fn saved(&self) -> usize {
        self.state.lock().unwrap().mails.len()
    }
}

impl State {
    fn reachable(&self) -> Result<()> {
        if self.gone {
            return Err(ProtocolError::Unreachable("gone".into()));
        }
        Ok(())
    }

    /// Writes if the fault allows it, and reports the fault afterwards.
    fn write(&mut self, what: impl FnOnce(&mut Self)) -> Result<()> {
        self.reachable()?;
        let fault = self.fault.take();
        if matches!(fault, None | Some(Fault::BreaksAfter)) {
            what(self);
        }
        match fault {
            None => Ok(()),
            Some(Fault::Login) => Err(ProtocolError::LoginRejected("no".into())),
            Some(fault) => {
                self.gone = fault == Fault::StaysGone;
                Err(ProtocolError::Unreachable("broken".into()))
            }
        }
    }
}

#[async_trait::async_trait]
impl AccountBackend for TestMailbox {
    async fn headers(&self, _: &str, _: Option<&str>, count: u32) -> Result<Page> {
        let state = self.state.lock().unwrap();
        state.reachable()?;
        Ok(Page {
            headers: state
                .mails
                .iter()
                .enumerate()
                .rev()
                .take(count as usize)
                .map(|(position, message_id)| Headers {
                    id: (position + 1).to_string(),
                    message_id: Some(message_id.clone()),
                    in_reply_to: None,
                    references: Vec::new(),
                    subject: String::new(),
                    from_name: None,
                    from: String::new(),
                    to: Vec::new(),
                    cc: Vec::new(),
                    sent_at: 0,
                    received_at: None,
                    auto_submitted: "no".into(),
                    size: 0,
                    flags: Vec::new(),
                })
                .collect(),
            // Like a server: a cursor means more is coming.
            next_cursor: (state.mails.len() > count as usize).then(|| "next".to_owned()),
            uidvalidity: Some(1),
            sync_state: None,
        })
    }

    async fn append(&self, _: &str, raw: &[u8], _: i64, _: &[Flag]) -> Result<()> {
        let message_id = mail_parser::MessageParser::default()
            .parse(raw)
            .and_then(|mail| mail.message_id().map(|id| id.to_string()))
            .expect("Message-ID");
        self.state
            .lock()
            .unwrap()
            .write(|state| state.mails.push(message_id))
    }

    async fn find_by_message_id(&self, _: &str, wanted: &str) -> Result<Lookup> {
        let state = self.state.lock().unwrap();
        state.reachable()?;
        // Like Stalwart: the search says nothing, so nothing is certain.
        if self.search_blind {
            return Ok(Lookup::Unclear);
        }
        Ok(Lookup::from_locations(
            state
                .mails
                .iter()
                .enumerate()
                .filter(|(_, message_id)| *message_id == wanted)
                .map(|(position, _)| Location {
                    id: (position + 1).to_string(),
                    uidvalidity: Some(1),
                })
                .collect(),
        ))
    }

    async fn account_metadata(&self, key: &str) -> Result<AccountMetadata> {
        let state = self.state.lock().unwrap();
        state.reachable()?;
        Ok(match (self.supports_notes, state.notes.get(key)) {
            (false, _) => AccountMetadata::Unsupported,
            (true, None) => AccountMetadata::Empty,
            (true, Some(value)) => AccountMetadata::Value(value.clone()),
        })
    }

    async fn set_account_metadata(&self, key: &str, value: Option<&str>) -> Result<bool> {
        if !self.supports_notes {
            return Ok(false);
        }
        self.state.lock().unwrap().write(|state| {
            let value = state.note_after.take().or_else(|| value.map(str::to_owned));
            match value {
                Some(value) => state.notes.insert(key.to_owned(), value),
                None => state.notes.remove(key),
            };
        })?;
        Ok(true)
    }

    async fn ids(&self, _: &str) -> Result<IdList> {
        self.state.lock().unwrap().reachable()?;
        Ok(IdList {
            ids: Vec::new(),
            uidvalidity: Some(1),
            cursor: Some("1".into()),
        })
    }

    async fn folders(&self) -> Result<Vec<Folder>> {
        self.folders
            .clone()
            .ok_or(ProtocolError::NotImplemented("Test"))
    }
    async fn raw_message(&self, _: &str, _: &str) -> Result<Vec<u8>> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn set_flags(&self, _: &str, _: &str, _: &[Flag], _: &[Flag]) -> Result<()> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn move_message(&self, _: &str, _: &str, _: &str) -> Result<()> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn delete_permanently(&self, _: &str, _: &Location) -> Result<bool> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn create_drafts_folder(&self) -> Result<String> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn send(&self, _: &[u8], _: &str, _: &[String]) -> Result<()> {
        panic!("nothing is ever sent here")
    }
}
