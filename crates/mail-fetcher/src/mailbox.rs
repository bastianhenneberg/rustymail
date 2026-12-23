//! The mail server as the rules need it.
//!
//! As a contract ([`Mailbox`]), so that the procedure can be tested without a
//! server. The one real implementation is [`ServerMailbox`]: every question
//! has a timeout, and after every error the account starts with a new
//! connection.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use mail_proto::AccountBackend;
use thiserror::Error;

use crate::claim;
use crate::draft::{self, Draft, Presence, SaveOutcome};
use crate::error::{self, Error};
use crate::handover_state::{self, HandoverState, Inheritance};
use crate::inbox::{self, InboxMail, InboxPosition, InboxRead, InboxRound};

/// A short question. The protocol itself has no timeout for IMAP: if the
/// server goes silent, it would wait forever.
pub const TIMEOUT: Duration = Duration::from_secs(90);
/// Much to read: a large attachment, or the whole inbox after a
/// renumbering.
pub const LONG_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Why it did not work with the mail server. The reason is free of the
/// password.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MailboxError {
    #[error("{0}")]
    Login(String),
    #[error("{0}")]
    Unreachable(String),
    /// The server is there, but this does not work. Trying again hardly helps.
    #[error("{0}")]
    Failed(String),
}

pub type MailboxResult<T> = std::result::Result<T, MailboxError>;

/// What [`crate::rules`] and reading from the mail server need.
#[async_trait]
pub trait Mailbox: Send + Sync {
    /// See [`claim::is_valid`].
    async fn claim_is_valid(&self, account_id: &str, claim: Option<&str>) -> MailboxResult<bool>;
    /// Stores at the server what was handed over under the own claim.
    async fn store_handover_state(
        &self,
        account_id: &str,
        claim: &str,
        state: &HandoverState,
    ) -> MailboxResult<()>;
    /// The same for the last time: the own claim is no longer valid.
    async fn hand_over_state(
        &self,
        account_id: &str,
        claim: &str,
        state: Option<&HandoverState>,
    ) -> MailboxResult<()>;
    async fn delete_handover_state(&self, account_id: &str, claim: &str) -> MailboxResult<()>;
    /// Makes pending again in `position` what the previous claims left
    /// pending.
    async fn inherit(
        &self,
        account_id: &str,
        predecessors: &[String],
        position: &mut InboxPosition,
    ) -> MailboxResult<Inheritance>;
    async fn find_new(
        &self,
        account_id: &str,
        position: &mut InboxPosition,
    ) -> MailboxResult<InboxRound>;
    async fn size(
        &self,
        account_id: &str,
        position: &InboxPosition,
        mail: &InboxMail,
    ) -> MailboxResult<Option<u32>>;
    async fn read(
        &self,
        account_id: &str,
        position: &InboxPosition,
        mail: &InboxMail,
    ) -> MailboxResult<InboxRead>;
}

/// Where the inbox is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxLocation {
    /// It is called `INBOX`. Holds for every IMAP server.
    Inbox,
    /// The folder with the role `inbox`. For JMAP, where it has no fixed
    /// name; costs one more question.
    ByRole,
}

/// A connection to an account.
#[derive(Clone)]
pub struct Connection {
    pub backend: Arc<dyn AccountBackend>,
    pub inbox: InboxLocation,
}

/// Where the connections come from. Only the service knows server and
/// password.
pub trait Connector: Send + Sync {
    /// Always a fresh connection, with the current password.
    fn connect(&self, account_id: &str) -> MailboxResult<Connection>;
    /// So that it does not remain in any error text.
    fn secret(&self, account_id: &str) -> Option<String>;
}

/// The mailbox at the real server.
pub struct ServerMailbox<C> {
    pub connector: C,
    /// One per account, so that a break-off only affects this account.
    connections: Mutex<HashMap<String, Connection>>,
}

impl<C: Connector> ServerMailbox<C> {
    pub fn new(connector: C) -> Self {
        Self {
            connector,
            connections: Mutex::default(),
        }
    }

    fn connections(&self) -> MutexGuard<'_, HashMap<String, Connection>> {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Logs in and reads nothing.
    pub async fn check_connection(&self, account_id: &str) -> MailboxResult<()> {
        self.ask(account_id, TIMEOUT, |connection| async move {
            connection.backend.folders().await?;
            Ok(())
        })
        .await
    }

    /// Runs `work` on the account's connection. After every error the
    /// account starts with a new one. After the timeout it MUST: half an
    /// answer may still be waiting on the old one. Likewise if the caller
    /// gives up in the middle; that is why it is not among the remembered
    /// ones meanwhile.
    async fn ask<T, F>(
        &self,
        account_id: &str,
        timeout: Duration,
        work: impl FnOnce(Connection) -> F,
    ) -> MailboxResult<T>
    where
        F: Future<Output = error::Result<T>>,
    {
        let remembered = self.connections().remove(account_id);
        let connection = match remembered {
            Some(connection) => connection,
            None => self.connector.connect(account_id)?,
        };
        let result = with_timeout(timeout, work(connection.clone()))
            .await
            .map_err(|error| self.scrub(account_id, error))?;
        self.connections().insert(account_id.to_owned(), connection);
        Ok(result)
    }

    /// Saves a reply. To be called once per action; an error means nothing
    /// happened. On a connection of its own: the reply should not wait until
    /// the inbox has loaded a large attachment.
    pub async fn save_draft(&self, account_id: &str, draft: &Draft) -> MailboxResult<SaveOutcome> {
        let connection = self.connector.connect(account_id)?;
        let save = draft::save(connection.backend.as_ref(), draft);
        match tokio::time::timeout(TIMEOUT, save).await {
            Ok(Ok(SaveOutcome::Unclear { reason })) => Ok(SaveOutcome::Unclear {
                reason: self
                    .scrub(account_id, Error::Unexpected { reason })
                    .to_string(),
            }),
            Ok(result) => result.map_err(|error| self.scrub(account_id, error)),
            // Went silent in the middle of saving: only looking tells whether
            // it arrived.
            Err(_) => Ok(match self.presence(account_id, &draft.message_id).await {
                Ok(Presence::Present) => SaveOutcome::Saved,
                Ok(Presence::Absent | Presence::Unclear) | Err(_) => SaveOutcome::Unclear {
                    reason: "Der Mailserver antwortete beim Ablegen nicht.".into(),
                },
            }),
        }
    }

    /// Is this action's reply in "Drafts"? See [`draft::presence`].
    pub async fn draft_presence(
        &self,
        account_id: &str,
        action_id: &str,
    ) -> MailboxResult<Presence> {
        let message_id =
            draft::message_id(action_id).map_err(|error| self.scrub(account_id, error))?;
        self.presence(account_id, &message_id).await
    }

    async fn presence(&self, account_id: &str, message_id: &str) -> MailboxResult<Presence> {
        let connection = self.connector.connect(account_id)?;
        with_timeout(
            TIMEOUT,
            draft::presence(connection.backend.as_ref(), message_id),
        )
        .await
        .map_err(|error| self.scrub(account_id, error))
    }

    /// A server may repeat in its refusal what it was sent, and the refusal
    /// goes into the log and to the receiver of the mails.
    fn scrub(&self, account_id: &str, error: Error) -> MailboxError {
        let secret = self.connector.secret(account_id);
        let reason = without_secret(&error.to_string(), secret.as_deref());
        match error {
            Error::LoginRejected { .. } => MailboxError::Login(reason),
            Error::Unreachable { .. } => MailboxError::Unreachable(reason),
            _ => MailboxError::Failed(reason),
        }
    }
}

#[async_trait]
impl<C: Connector> Mailbox for ServerMailbox<C> {
    async fn claim_is_valid(&self, account_id: &str, claim: Option<&str>) -> MailboxResult<bool> {
        self.ask(account_id, TIMEOUT, |connection| async move {
            claim::is_valid(connection.backend.as_ref(), claim).await
        })
        .await
    }

    async fn store_handover_state(
        &self,
        account_id: &str,
        claim: &str,
        state: &HandoverState,
    ) -> MailboxResult<()> {
        self.ask(account_id, TIMEOUT, |connection| async move {
            handover_state::store(connection.backend.as_ref(), claim, state).await
        })
        .await
    }

    async fn hand_over_state(
        &self,
        account_id: &str,
        claim: &str,
        state: Option<&HandoverState>,
    ) -> MailboxResult<()> {
        self.ask(account_id, TIMEOUT, |connection| async move {
            handover_state::hand_over(connection.backend.as_ref(), claim, state).await
        })
        .await
    }

    async fn delete_handover_state(&self, account_id: &str, claim: &str) -> MailboxResult<()> {
        self.ask(account_id, TIMEOUT, |connection| async move {
            handover_state::delete(connection.backend.as_ref(), claim).await
        })
        .await
    }

    async fn inherit(
        &self,
        account_id: &str,
        predecessors: &[String],
        position: &mut InboxPosition,
    ) -> MailboxResult<Inheritance> {
        self.ask(account_id, TIMEOUT, |connection| async move {
            handover_state::inherit(connection.backend.as_ref(), predecessors, position).await
        })
        .await
    }

    async fn find_new(
        &self,
        account_id: &str,
        position: &mut InboxPosition,
    ) -> MailboxResult<InboxRound> {
        self.ask(account_id, LONG_TIMEOUT, |connection| async move {
            let round = inbox::find_new(&connection, position).await?;
            if round.renumbered {
                tracing::warn!(
                    account_id,
                    pending = position.pending.len(),
                    "the server renumbered the inbox"
                );
            }
            Ok(round)
        })
        .await
    }

    async fn size(
        &self,
        account_id: &str,
        position: &InboxPosition,
        mail: &InboxMail,
    ) -> MailboxResult<Option<u32>> {
        self.ask(account_id, TIMEOUT, |connection| async move {
            inbox::size(connection.backend.as_ref(), position, mail).await
        })
        .await
    }

    async fn read(
        &self,
        account_id: &str,
        position: &InboxPosition,
        mail: &InboxMail,
    ) -> MailboxResult<InboxRead> {
        self.ask(account_id, LONG_TIMEOUT, |connection| async move {
            inbox::read(connection.backend.as_ref(), position, mail).await
        })
        .await
    }
}

async fn with_timeout<T>(
    timeout: Duration,
    work: impl Future<Output = error::Result<T>>,
) -> error::Result<T> {
    tokio::time::timeout(timeout, work)
        .await
        .unwrap_or_else(|_| {
            Err(Error::Unreachable {
                reason: "Der Mailserver antwortet nicht.".into(),
            })
        })
}

pub fn without_secret(text: &str, secret: Option<&str>) -> String {
    match secret {
        Some(secret) if !secret.is_empty() => text.replace(secret, "•••"),
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_mailbox::TestMailbox;

    struct Connections;

    impl Connector for Connections {
        fn connect(&self, _: &str) -> MailboxResult<Connection> {
            Ok(Connection {
                backend: Arc::new(TestMailbox::new()),
                inbox: InboxLocation::Inbox,
            })
        }
        fn secret(&self, _: &str) -> Option<String> {
            Some("s3cret".into())
        }
    }

    fn remembered(mailbox: &ServerMailbox<Connections>) -> Option<Connection> {
        mailbox.connections().get("a").cloned()
    }

    #[tokio::test]
    async fn after_a_break_off_the_account_starts_with_a_new_connection() {
        let mailbox = ServerMailbox::new(Connections);
        assert!(!mailbox.claim_is_valid("a", Some("m")).await.unwrap());
        let first = remembered(&mailbox).expect("an intact connection stays");

        let silent = mailbox.ask("a", TIMEOUT, |connection| async move {
            assert!(Arc::ptr_eq(&connection.backend, &first.backend));
            std::future::pending::<error::Result<()>>().await
        });
        let aborted = tokio::time::timeout(Duration::from_millis(50), silent).await;
        assert!(aborted.is_err());
        assert!(remembered(&mailbox).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn if_the_server_goes_silent_the_question_ends_after_its_timeout() {
        let mailbox = ServerMailbox::new(Connections);
        let start = tokio::time::Instant::now();
        let silent = mailbox.ask("a", TIMEOUT, |_| {
            std::future::pending::<error::Result<()>>()
        });
        assert!(matches!(silent.await, Err(MailboxError::Unreachable(_))));
        assert_eq!(start.elapsed().as_secs(), TIMEOUT.as_secs());
        assert!(remembered(&mailbox).is_none());
    }

    #[tokio::test]
    async fn if_the_server_repeats_the_password_it_is_not_in_the_error() {
        let mailbox = ServerMailbox::new(Connections);
        let refusal = mailbox.ask("a", TIMEOUT, |_| async {
            Err::<(), _>(Error::LoginRejected {
                reason: "LOGIN a s3cret".into(),
            })
        });
        assert_eq!(
            refusal.await,
            Err(MailboxError::Login(
                "Anmeldung abgelehnt: LOGIN a •••".into()
            ))
        );
    }

    /// Always the same mailbox.
    struct Same(Arc<TestMailbox>);

    impl Connector for Same {
        fn connect(&self, _: &str) -> MailboxResult<Connection> {
            Ok(Connection {
                backend: self.0.clone(),
                inbox: InboxLocation::Inbox,
            })
        }
        fn secret(&self, _: &str) -> Option<String> {
            None
        }
    }

    #[tokio::test]
    async fn a_draft_not_found_for_sure_is_unclear() {
        let mail = Arc::new(draft::tests::drafts_without_reliable_search());
        draft::tests::more_than_one_page(&mail).await;
        let mailbox = ServerMailbox::new(Same(mail));
        assert_eq!(
            mailbox.draft_presence("a", "a1").await.unwrap(),
            Presence::Unclear
        );
    }
}
