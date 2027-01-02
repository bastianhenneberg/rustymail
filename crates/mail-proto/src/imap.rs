//! IMAP via `async-imap`.
//!
//! What deliberately does NOT happen here:
//!
//! - **No plaintext.** STARTTLS (143 for reading, 587 for sending) exists,
//!   but without fallback: if the server does not offer the upgrade, that is an
//!   error, and neither username nor password goes over the wire.
//!   A plaintext mode does not exist at all — not even for "local only",
//!   because exactly that switch later ends up in the UI and then someone
//!   ticks it.
//! - **No `\Seen` from reading.** Fetching uses `EXAMINE` and
//!   `BODY.PEEK[…]`. A client that flips unread to seen while previewing
//!   loses mail in everyday use — and nobody notices right away.

use std::collections::{HashMap, HashSet};
use std::future::Future;

use async_imap::Session;
use async_imap::types::NameAttribute;
use async_trait::async_trait;
use futures::StreamExt;
use mail_parser::{HeaderName, MessageParser};
use mail_send::smtp::AssertReply;
use rustls::pki_types::ServerName;
use tokio::net::TcpStream;
use tokio::sync::{Mutex, MutexGuard};
use tokio_rustls::TlsConnector;
use tokio_util::compat::{Compat, TokioAsyncReadCompatExt};

use crate::attachment;
use crate::auto_submitted;
use crate::connecting::{CONNECT_TIMEOUT, Restart};
use crate::mailbox_name;
use crate::sasl::XOauth2;
use crate::silence::{SILENCE, SilenceGuard, VERDICT};
use crate::tls::{self, Trust};
use crate::{
    AccountBackend, AccountMetadata, Address, AuthMethod, Backfill, Changes, Flag, Folder, Headers,
    IdList, Location, Lookup, Notice, Notifier, OutgoingServer, Page, ProtocolError, RawLookup,
    Result, ServerAccess, ServerHit, ServerSearch, SyncState, TlsMode, TokenSource, TrashDeletion,
    missing_ids,
};

mod metadata;

type TlsStream = SilenceGuard<tokio_rustls::client::TlsStream<TcpStream>>;
type GuardedStream = LivenessGuard<Compat<TlsStream>>;
type ServerSession = Session<GuardedStream>;
type Outbox = mail_send::SmtpClient<TlsStream>;

/// The stream under the IMAP session — with an eye on whether it is still alive.
///
/// async-imap reads every response up to the tagged completion line. If the
/// server hangs up before that, the stream ends **silently**: LIST returns an empty
/// list, EXAMINE a folder without UIDVALIDITY, NOOP an Ok. None of that
/// is an error, and yet everything is wrong — "no folders", "Sent
/// not found", and for the sync "all known mails deleted".
/// Found on 14.12.2026: GreenMail closes a reused
/// session after one or two minutes of idling.
///
/// The guard remembers when a read returns the end (0 bytes) or an error.
/// `with_session` turns that into a connection error, even if
/// async-imap reports Ok.
#[derive(Debug)]
struct LivenessGuard<S> {
    inner: S,
    closed: bool,
    /// What `ImapBackend::open_session` switched on. It holds for exactly
    /// this connection and therefore lives and dies with it.
    change_log: ChangeLog,
    /// Tests only: pretends the server hung up — reading returns
    /// the end, writes vanish. Exactly the silent end described above.
    #[cfg(feature = "test-support")]
    dropped: bool,
}

impl<S> LivenessGuard<S> {
    fn new(inner: S) -> Self {
        Self {
            inner,
            closed: false,
            change_log: ChangeLog::None,
            #[cfg(feature = "test-support")]
            dropped: false,
        }
    }

    #[cfg(feature = "test-support")]
    fn is_dropped(&self) -> bool {
        self.dropped
    }

    #[cfg(not(feature = "test-support"))]
    fn is_dropped(&self) -> bool {
        false
    }
}

impl GuardedStream {
    /// The error of a connection that is gone; `None` while it stands.
    fn why_lost(&self) -> Option<ProtocolError> {
        if !self.closed {
            None
        } else if self.inner.get_ref().fell_silent() {
            Some(ProtocolError::Unreachable(
                mail_texts::proto_no_response().to_owned(),
            ))
        } else {
            Some(connection_lost())
        }
    }

    /// How long the server may say nothing; `None`: as long as it likes.
    fn allow_silence(&mut self, limit: Option<std::time::Duration>) {
        self.inner.get_mut().set_limit(limit);
    }
}

impl<S: futures::io::AsyncRead + Unpin> futures::io::AsyncRead for LivenessGuard<S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buffer: &mut [u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let guard = self.get_mut();
        if guard.is_dropped() {
            guard.closed = true;
            return std::task::Poll::Ready(Ok(0));
        }
        let result = std::task::ready!(std::pin::Pin::new(&mut guard.inner).poll_read(cx, buffer));
        match &result {
            Ok(0) if !buffer.is_empty() => guard.closed = true,
            Err(_) => guard.closed = true,
            _ => {}
        }
        std::task::Poll::Ready(result)
    }
}

impl<S: futures::io::AsyncWrite + Unpin> futures::io::AsyncWrite for LivenessGuard<S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        data: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let guard = self.get_mut();
        if guard.is_dropped() {
            return std::task::Poll::Ready(Ok(data.len()));
        }
        let result = std::task::ready!(std::pin::Pin::new(&mut guard.inner).poll_write(cx, data));
        if result.is_err() {
            guard.closed = true;
        }
        std::task::Poll::Ready(result)
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let guard = self.get_mut();
        if guard.is_dropped() {
            return std::task::Poll::Ready(Ok(()));
        }
        std::pin::Pin::new(&mut guard.inner).poll_flush(cx)
    }

    fn poll_close(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_close(cx)
    }
}

/// How far the server keeps track of what changes in a folder (RFC 7162).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChangeLog {
    /// Not at all: flags are compared mail by mail.
    None,
    /// CONDSTORE: names the changed flags, not the deletions.
    Flags,
    /// QRESYNC: names both.
    FlagsAndDeletions,
}

/// Whether a command may be sent again after a connection error. Reading
/// yes — reading twice does no harm. Appending and moving no: whether the
/// server executed them before the break, nobody knows, and executed twice
/// the mail lies there twice or in the wrong folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RetryPolicy {
    Retry,
    NoRetry,
}

enum Step<T> {
    Finished(Result<T>),
    Again,
}

/// Runs a block on the kept session; rules in
/// `ImapBackend::after_command`.
///
/// A macro and not a function with a closure: an async closure that borrows
/// a `&mut ServerSession` is not provably `Send` for `async_trait`
/// ("higher-ranked lifetime error"). As a block in the calling `async fn`
/// that question does not arise. `return` in the block only leaves the block.
macro_rules! with_session {
    ($backend:expr, $retry_policy:expr, |$session:ident| $work:block) => {{
        let backend = $backend;
        let mut locked = backend.session().await?;
        let mut first_attempt = true;
        loop {
            if locked.is_none() {
                *locked = Some(backend.open_session().await?);
            }
            // Taken out for the duration of the command. If the caller drops
            // the future (deadline, cancellation), the session with its
            // half-read response is lost instead of staying kept. Otherwise
            // the next command reads the rest of the cancelled one as its
            // response: APPEND failed on that with "could not append mail to
            // mailbox", on GreenMail, Dovecot and Stalwart (Bug #1963).
            let mut held = locked.take().expect("just set");
            let result = {
                let $session: &mut ServerSession = &mut held;
                async $work.await
            };
            *locked = Some(held);
            match backend.after_command(&mut locked, result, $retry_policy, first_attempt) {
                Step::Finished(result) => break result,
                Step::Again => first_attempt = false,
            }
        }
    }};
}

/// The header fields a conversation list needs — and only those.
/// A list that fetches `BODY[]` pulls a few megabytes for 50 rows
/// over a mobile connection.
const HEADER_FIELDS: &str = "BODY.PEEK[HEADER.FIELDS \
    (SUBJECT FROM TO CC DATE MESSAGE-ID IN-REPLY-TO REFERENCES AUTO-SUBMITTED)]";

pub struct ImapBackend {
    access: ServerAccess,
    /// With XOAUTH2: where the token comes from. Without a source the fixed
    /// secret from the `ServerAccess` applies.
    token_source: Option<std::sync::Arc<dyn TokenSource>>,
    trust: Trust,
    /// One connection, reused. IMAP logins are expensive, and
    /// some providers count simultaneous connections strictly
    /// (Gmail: 15, then "Too many simultaneous connections").
    session: Mutex<Option<ServerSession>>,
    /// When the connection was last used. Servers close idle
    /// connections (RFC 9051 allows that after 30 minutes, some do it earlier),
    /// and one only notices at the next command — as an error.
    last_used: std::sync::Mutex<std::time::Instant>,
    backfill_timeout: std::time::Duration,
    connect_timeout: std::time::Duration,
    /// After this long without a byte a connection counts as dead.
    silence: std::time::Duration,
    restart: Restart,
}

/// How long one attempt to backfill older mail may take. Someone sits in front
/// of it watching the loading row; if the server falls silent mid-response,
/// it would otherwise spin forever. 200 headers are about 90 KB.
const BACKFILL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// How often `has_attachments` logs in again after an unreadable response. The
/// rest stays open until the next sync.
const MAX_ABORTS: usize = 5;

/// After this much silence the connection is checked with NOOP before the next
/// command. Shorter costs a round trip on every click, longer lets
/// more connections die unnoticed.
const CHECK_AFTER_IDLE: std::time::Duration = std::time::Duration::from_secs(60);

impl ImapBackend {
    pub fn new(access: ServerAccess) -> Self {
        Self {
            access,
            token_source: None,
            trust: Trust::Platform,
            session: Mutex::new(None),
            last_used: std::sync::Mutex::new(std::time::Instant::now()),
            backfill_timeout: BACKFILL_TIMEOUT,
            connect_timeout: CONNECT_TIMEOUT,
            silence: SILENCE,
            restart: Restart::default(),
        }
    }

    /// Tests only, against a local test server with a self-signed
    /// certificate.
    #[cfg(feature = "test-support")]
    pub fn new_unverified(access: ServerAccess) -> Self {
        Self {
            access,
            token_source: None,
            trust: Trust::Unverified,
            session: Mutex::new(None),
            last_used: std::sync::Mutex::new(std::time::Instant::now()),
            backfill_timeout: BACKFILL_TIMEOUT,
            connect_timeout: CONNECT_TIMEOUT,
            silence: SILENCE,
            restart: Restart::default(),
        }
    }

    /// Tests only: as if the connection had not been used for a long time.
    #[cfg(feature = "test-support")]
    pub fn pretend_long_idle(&self) {
        let now = std::time::Instant::now();
        *self.last_used.lock().expect("lock") = now - 2 * CHECK_AFTER_IDLE;
    }

    #[cfg(feature = "test-support")]
    pub fn with_backfill_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.backfill_timeout = timeout;
        self
    }

    #[cfg(feature = "test-support")]
    pub fn with_connect_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// Tests only: also how often the notifier checks its connection.
    #[cfg(feature = "test-support")]
    pub fn with_silence(mut self, silence: std::time::Duration) -> Self {
        self.silence = silence;
        self
    }

    /// Runs a login with a deadline, and anew after `restart_connecting`.
    /// Fetching the token stays outside: a refresh cancelled halfway can
    /// cost the refresh token.
    async fn connecting<T, F>(&self, host: &str, port: u16, attempt: impl Fn() -> F) -> Result<T>
    where
        F: Future<Output = Result<T>>,
    {
        self.restart
            .run(|| async {
                tokio::time::timeout(self.connect_timeout, attempt())
                    .await
                    .unwrap_or_else(|_| {
                        Err(ProtocolError::Unreachable(
                            mail_texts::proto_connect_timeout(host, port),
                        ))
                    })
            })
            .await
    }

    /// Fetches the access token here before every login, instead of taking the
    /// fixed secret from the `ServerAccess`.
    pub fn with_token_source(mut self, token_source: std::sync::Arc<dyn TokenSource>) -> Self {
        self.token_source = Some(token_source);
        self
    }

    /// Password or token for the next login.
    async fn secret(&self) -> Result<String> {
        match &self.token_source {
            Some(token_source) => token_source.token().await,
            None => Ok(self.access.secret.clone()),
        }
    }

    /// After a failed login: a secret worth ONE more attempt — or the
    /// error, if none is worth it. A provider may invalidate a token
    /// before it expires; a password, on the other hand, does not become
    /// more correct the second time.
    async fn fetch_second_secret(
        &self,
        first_secret: &str,
        error: ProtocolError,
    ) -> Result<String> {
        match (&self.token_source, &error) {
            (Some(token_source), ProtocolError::LoginRejected(_)) => token_source
                .after_rejection(first_secret)
                .await?
                .ok_or(error),
            _ => Err(error),
        }
    }

    async fn log_in(&self) -> Result<ServerSession> {
        let secret = self.secret().await?;
        match self.log_in_with(&secret).await {
            Ok(session) => Ok(session),
            Err(error) => {
                let secret = self.fetch_second_secret(&secret, error).await?;
                self.log_in_with(&secret).await
            }
        }
    }

    /// Logs in and switches on the server's change log, if it has one.
    ///
    /// Without being asked, not every server says that it has one: Dovecot
    /// leaves HIGHESTMODSEQ out of its answer to EXAMINE until some client
    /// has used CONDSTORE (measured with 2.4.5, #11673). ENABLE is only
    /// allowed before the first folder is opened (RFC 5161), hence here and
    /// not in `changes`.
    ///
    /// Not for the notifier: with QRESYNC the server reports a deletion as
    /// VANISHED instead of EXPUNGE, and it has no use for either.
    async fn open_session(&self) -> Result<ServerSession> {
        let mut session = self.log_in().await?;
        let capabilities = session.capabilities().await.map_err(convert_error)?;
        let (extension, change_log) = if !capabilities.has_str("ENABLE") {
            return Ok(session);
        } else if capabilities.has_str("QRESYNC") {
            ("QRESYNC", ChangeLog::FlagsAndDeletions)
        } else if capabilities.has_str("CONDSTORE") {
            ("CONDSTORE", ChangeLog::Flags)
        } else {
            return Ok(session);
        };
        match session
            .run_command_and_check_ok(format!("ENABLE {extension}"))
            .await
        {
            Ok(()) => session.get_mut().change_log = change_log,
            // Offered and then refused: go on without.
            Err(async_imap::error::Error::No(_) | async_imap::error::Error::Bad(_)) => {
                tracing::debug!(host = %self.access.host, extension, "ENABLE rejected");
            }
            Err(error) => return Err(convert_error(error)),
        }
        Ok(session)
    }

    async fn log_in_with(&self, secret: &str) -> Result<ServerSession> {
        self.connecting(&self.access.host, self.access.port, || {
            self.log_in_once(secret)
        })
        .await
    }

    async fn log_in_once(&self, secret: &str) -> Result<ServerSession> {
        #[cfg(feature = "test-support")]
        crate::test_net::check(&self.access.host)
            .map_err(|refused| ProtocolError::Unreachable(refused.to_string()))?;

        let mut tcp = TcpStream::connect((self.access.host.as_str(), self.access.port))
            .await
            .map_err(|error| {
                ProtocolError::Unreachable(format!(
                    "{}:{} — {error}",
                    self.access.host, self.access.port
                ))
            })?;
        // Without NODELAY the kernel holds back small writes until the ACK
        // of the previous one arrives — and the server delays its ACK by
        // up to 40 ms. IMAP is question-and-answer with small packets; measured
        // against GreenMail (14.12.2026) that cost ~40 ms per command, a
        // sync with flag fetch dropped from 170 to 88 ms. If setting it fails,
        // things go on slower, but correctly.
        if let Err(error) = tcp.set_nodelay(true) {
            tracing::debug!(%error, "TCP_NODELAY not set");
        }

        let name = ServerName::try_from(self.access.host.clone()).map_err(|_| {
            ProtocolError::Unreachable(mail_texts::proto_not_a_host_name(&self.access.host))
        })?;

        // With STARTTLS the wire speaks plaintext first: greeting,
        // CAPABILITY, STARTTLS — nothing else. The greeting has been read
        // after that; no second one comes over TLS.
        let starttls = self.access.tls_mode == TlsMode::Starttls;
        if starttls {
            negotiate_starttls(&mut tcp, &self.access.host, self.access.port).await?;
        }

        let config = tls::config(self.trust)
            .map_err(|error| ProtocolError::Unreachable(mail_texts::proto_tls_not_set_up(error)))?;

        let tls = TlsConnector::from(config)
            .connect(name, tcp)
            .await
            .map_err(|error| ProtocolError::Unreachable(format!("TLS: {error}")))?;

        let mut client = async_imap::Client::new(LivenessGuard::new(
            SilenceGuard::new(tls, self.silence).compat(),
        ));

        // The greeting must be read BEFORE the login. Otherwise
        // `authenticate` takes it for the start of the response and then skips
        // every continuation request of the server — and because Gmail rejects
        // an expired token with a continuation request, both sides waited for
        // each other forever (found on 14.12.2026).
        if !starttls
            && client
                .read_response()
                .await
                .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
                .is_none()
        {
            return Err(connection_lost());
        }

        // The error comes back as a tuple each time, with the client in it,
        // so that one could try again. We do not need it: a rejected
        // password does not become correct on the second attempt, and
        // an expired token must be renewed, not retried.
        let session = match self.access.auth_method {
            AuthMethod::Password => client
                .login(&self.access.username, secret)
                .await
                .map_err(|(error, _client)| self.login_error(error, secret))?,
            AuthMethod::XOauth2 => {
                let login = XOauth2::new(&self.access.username, secret);
                let mechanism = login.mechanism();
                match client.authenticate(mechanism, login).await {
                    Ok(session) => session,
                    // Gmail and Outlook answer an expired token
                    // with the same rejection as a wrong one.
                    Err((error, _client)) => return Err(self.login_error(error, secret)),
                }
            }
        };

        tracing::debug!(host = %self.access.host, "IMAP logged in");
        Ok(session)
    }

    /// The server said no to the login. A broken line or "try again later" is
    /// no rejection — otherwise a network dropout would mean "log in again".
    fn login_error(&self, error: async_imap::error::Error, secret: &str) -> ProtocolError {
        use async_imap::error::Error;
        let answer = match &error {
            Error::No(text) | Error::Bad(text) => spoken(text).unwrap_or_default(),
            _ => String::new(),
        };
        match convert_error(error) {
            later @ ProtocolError::Unreachable(_) => later,
            _ => self.login_rejected(secret, &answer),
        }
    }

    fn login_rejected(&self, secret: &str, answer: &str) -> ProtocolError {
        crate::refusal::login_rejected(
            self.access.auth_method,
            &self.access.username,
            secret,
            answer,
        )
    }

    async fn session(&self) -> Result<MutexGuard<'_, Option<ServerSession>>> {
        let mut locked = self.session.lock().await;

        // Silent for a long time? Then first ask whether the connection is
        // still up. If it does not answer, log in again instead of coming
        // back with an error the user did not cause.
        let idle_long = self
            .last_used
            .lock()
            .map(|last_used| last_used.elapsed() > CHECK_AFTER_IDLE)
            .unwrap_or(true);
        if idle_long {
            // Taken out: if someone cancels the wait, the session with the
            // open response is gone instead of being there for the next command.
            if let Some(mut session) = locked.take() {
                // A half-open connection (network change, expired NAT)
                // never answers, not even with an error.
                let response =
                    tokio::time::timeout(self.backfill_timeout / 3, session.noop()).await;
                // `noop()` reports Ok even if the server hung up long ago
                // (see `LivenessGuard`). Only the guard knows.
                if matches!(response, Ok(Ok(_))) && !session.get_ref().closed {
                    *locked = Some(session);
                } else {
                    tracing::debug!(host = %self.access.host, "IMAP connection was gone, logging in again");
                }
            }
        }

        if locked.is_none() {
            *locked = Some(self.open_session().await?);
        }
        if let Ok(mut last_used) = self.last_used.lock() {
            *last_used = std::time::Instant::now();
        }
        Ok(locked)
    }

    /// Decides after a command what happens to the session — the
    /// core of `with_session!`.
    ///
    /// Without this a dead session stays kept, and every further command
    /// fails on it ("Broken pipe") until the app restarts. If the
    /// guard has seen the end of the stream, the result is an error, even
    /// if async-imap says Ok: the response is incomplete then.
    ///
    /// `Step::Again` means: connection error on a retryable command in the
    /// first attempt — retry once with a fresh login.
    /// The user did not cause the break and should not see it.
    fn after_command<T>(
        &self,
        locked: &mut Option<ServerSession>,
        result: Result<T>,
        retry_policy: RetryPolicy,
        first_attempt: bool,
    ) -> Step<T> {
        let lost = locked
            .as_ref()
            .and_then(|session| session.get_ref().why_lost());
        let result = lost.map_or(result, Err);
        match result {
            Ok(value) => Step::Finished(Ok(value)),
            Err(error) => {
                // Discard, whatever the error: even after a NO a half-read
                // stream can sit in the buffer. One more login
                // is cheaper than a command that reads the response of the
                // previous one.
                *locked = None;
                let is_connection_error = matches!(error, ProtocolError::Unreachable(_));
                if is_connection_error && first_attempt && retry_policy == RetryPolicy::Retry {
                    tracing::debug!(host = %self.access.host, %error, "IMAP: logging in again and retrying");
                    Step::Again
                } else {
                    Step::Finished(Err(error))
                }
            }
        }
    }

    /// Tests only: lets the kept session die the way GreenMail
    /// lets it die after idling — silently.
    #[cfg(feature = "test-support")]
    pub async fn drop_session(&self) {
        if let Some(session) = self.session.lock().await.as_mut() {
            session.get_mut().dropped = true;
        }
    }

    /// A logged-in SMTP connection to the outgoing server.
    async fn outbox(&self) -> Result<Outbox> {
        let secret = self.secret().await?;
        match self.outbox_with(&secret).await {
            Ok(client) => Ok(client),
            Err(error) => {
                let secret = self.fetch_second_secret(&secret, error).await?;
                self.outbox_with(&secret).await
            }
        }
    }

    async fn outbox_with(&self, secret: &str) -> Result<Outbox> {
        let Some(target) = &self.access.send else {
            return Err(ProtocolError::Unexpected(
                mail_texts::proto_no_outbox().to_owned(),
            ));
        };
        self.connecting(&target.host, target.port, || {
            self.outbox_once(target, secret)
        })
        .await
    }

    async fn outbox_once(&self, target: &OutgoingServer, secret: &str) -> Result<Outbox> {
        // `new` checks the hostname and therefore returns a Result —
        // the error is a string, not an error type.
        let login = match self.access.auth_method {
            AuthMethod::Password => mail_send::Credentials::Plain {
                username: self.access.username.clone(),
                secret: secret.to_owned(),
            },
            AuthMethod::XOauth2 => mail_send::Credentials::XOauth2 {
                username: self.access.username.clone(),
                secret: secret.to_owned(),
            },
        };

        let builder = mail_send::SmtpClientBuilder::new(target.host.clone(), target.port)
            .map_err(|reason| ProtocolError::Unreachable(mail_texts::proto_outbox(reason)))?
            .implicit_tls(target.tls_mode == TlsMode::Tls)
            .credentials(login);

        #[cfg(feature = "test-support")]
        let builder = if self.trust == Trust::Unverified {
            builder.allow_invalid_certs()
        } else {
            builder
        };

        #[cfg(feature = "test-support")]
        crate::test_net::check(&target.host)
            .map_err(|refused| ProtocolError::Unreachable(refused.to_string()))?;

        let client = builder.connect().await.map_err(|error| match error {
            mail_send::Error::AuthenticationFailed(answer) => {
                self.login_rejected(secret, answer.message())
            }
            other => convert_smtp_error(other),
        })?;
        Ok(mail_send::SmtpClient {
            stream: SilenceGuard::new(client.stream, self.silence),
            // An hour per command and for the transfer; the guard notices
            // much earlier when nothing moves any more.
            timeout: client.timeout,
        })
    }

    /// All UIDs of a folder, descending.
    ///
    /// Yes, with 40,000 messages that fetches 40,000 numbers. IMAP cannot do
    /// "the newest 50" — there is no LIMIT, and sequence numbers shift
    /// as soon as someone deletes something. Once the sync (#9864) keeps the UIDs
    /// locally, this place does not ask the server at all any more; until then
    /// a list of numbers is the lesser evil compared to guessed windows.
    async fn uids_descending(
        session: &mut ServerSession,
        path: &str,
    ) -> Result<(Vec<u32>, SyncState)> {
        let mailbox = session.examine(path).await.map_err(convert_error)?;
        let sync_state = sync_state_from(&mailbox);
        let mut uids = find_uids(session, "ALL").await?;
        not_suddenly_empty(sync_state.count, &uids)?;
        uids.sort_unstable_by(|left, right| right.cmp(left));
        Ok((uids, sync_state))
    }

    #[cfg(feature = "test-support")]
    /// Permanently removes what is marked `\Deleted` in the folder
    /// (EXPUNGE). Tests only, which reproduce "deleted on another device"
    /// — the app itself moves to the trash.
    pub async fn sweep(&self, path: &str) -> Result<()> {
        with_session!(self, RetryPolicy::NoRetry, |session| {
            session.select(path).await.map_err(convert_error)?;
            let stream = session.expunge().await.map_err(convert_error)?;
            let mut stream = std::pin::pin!(stream);
            while let Some(response) = stream.next().await {
                response.map_err(convert_error)?;
            }
            Ok(())
        })
    }
}

#[cfg(feature = "test-support")]
impl ImapBackend {
    /// Creates a folder (CREATE); if it already exists, that is not an
    /// error. Tests only, which reproduce "moved on another device"
    /// and need a destination for it.
    pub async fn create_folder(&self, path: &str) -> Result<()> {
        with_session!(self, RetryPolicy::Retry, |session| {
            match session.create(path).await {
                Ok(()) | Err(async_imap::error::Error::No(_)) => Ok(()),
                Err(error) => Err(convert_error(error)),
            }
        })
    }
}

impl ImapBackend {
    /// Like `AccountBackend::notifier`, but with the own type — for tests
    /// that want to cut the notifier's connection.
    pub async fn imap_notifier(&self, path: &str) -> Result<Option<ImapNotifier>> {
        // Own login, NOT the kept session: during IDLE the connection
        // accepts no other command.
        let mut session = self.log_in().await?;
        let capabilities = session.capabilities().await.map_err(convert_error)?;
        if session.get_ref().closed {
            return Err(connection_lost());
        }
        if !capabilities.has_str("IDLE") {
            tracing::info!(host = %self.access.host, "server has no IDLE — polling remains");
            let _ = session.logout().await;
            return Ok(None);
        }
        // EXAMINE and not SELECT: the notifier never reads, and a folder
        // opened read-only cannot consume a `\Recent` either
        // that another device still wants to see.
        session.examine(path).await.map_err(convert_error)?;
        if session.get_ref().closed {
            return Err(connection_lost());
        }
        tracing::debug!(host = %self.access.host, %path, "IMAP notifier is up");
        Ok(Some(ImapNotifier {
            session: Some(session),
            silence: self.silence,
        }))
    }
}

/// The longest that ending an IDLE (DONE and the tagged response) may
/// take. A connection that died while the computer slept
/// takes DONE into the send buffer without complaint — and the response would only come
/// when TCP gives up after a quarter of an hour.
const IDLE_DONE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// The longest plaintext line accepted before the upgrade. The
/// greeting and CAPABILITY fit easily; anything longer is not an
/// IMAP server worth talking to.
const MAX_PLAINTEXT_LINE: usize = 8 * 1024;

/// The plaintext part of STARTTLS (RFC 3501 §6.2.1): read the greeting,
/// ask CAPABILITY, request STARTTLS. After that the wire belongs to TLS.
///
/// Reading is **byte by byte, unbuffered**. A buffer could hold bytes
/// that an attacker appended in plaintext after the `OK` — and
/// those would then count as the response of the encrypted server (the
/// hole known as "STARTTLS command injection"). This way nothing is left
/// on our side after the `OK`.
///
/// If STARTTLS is missing from CAPABILITY or the server refuses: error. No
/// LOGIN, no fallback.
async fn negotiate_starttls(tcp: &mut TcpStream, host: &str, port: u16) -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn line(tcp: &mut TcpStream) -> Result<String> {
        let mut line = Vec::new();
        loop {
            let byte = tcp.read_u8().await.map_err(|_| connection_lost())?;
            line.push(byte);
            if line.ends_with(b"\r\n") {
                line.truncate(line.len() - 2);
                return Ok(String::from_utf8_lossy(&line).into_owned());
            }
            if line.len() > MAX_PLAINTEXT_LINE {
                return Err(ProtocolError::Unexpected(
                    mail_texts::proto_overlong_line_before_starttls().to_owned(),
                ));
            }
        }
    }

    /// Sends a command and reads up to its tagged response.
    /// Returns the untagged lines and the completion line.
    async fn command(
        tcp: &mut TcpStream,
        cursor: &str,
        command: &str,
    ) -> Result<(Vec<String>, String)> {
        tcp.write_all(format!("{cursor} {command}\r\n").as_bytes())
            .await
            .map_err(|_| connection_lost())?;
        let mut untagged = Vec::new();
        loop {
            let line = line(tcp).await?;
            match line
                .strip_prefix(cursor)
                .and_then(|rest| rest.strip_prefix(' '))
            {
                Some(completion) => return Ok((untagged, completion.to_owned())),
                None => untagged.push(line),
            }
        }
    }

    let greeting = line(tcp).await?;
    if !greeting.starts_with("* OK") {
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_greeting_before_starttls(greeting),
        ));
    }

    let (capabilities, completion) = command(tcp, "s0", "CAPABILITY").await?;
    let offered = capabilities.iter().any(|line| {
        line.split_ascii_whitespace()
            .any(|word| word.eq_ignore_ascii_case("STARTTLS"))
    });
    if !completion.starts_with("OK") || !offered {
        return Err(ProtocolError::Unexpected(mail_texts::proto_no_starttls(
            host, port,
        )));
    }

    let (_, completion) = command(tcp, "s1", "STARTTLS").await?;
    if !completion.starts_with("OK") {
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_starttls_refused(host, port, completion),
        ));
    }
    Ok(())
}

fn connection_lost() -> ProtocolError {
    ProtocolError::Unreachable(mail_texts::proto_connection_closed().to_owned())
}

/// IMAP IDLE on a connection of its own.
pub struct ImapNotifier {
    /// `None` after a `wait` was cancelled or failed: the session
    /// was held by the IDLE handle then and went with it.
    session: Option<ServerSession>,
    /// So often the connection is checked, and so long it may stay silent
    /// outside of IDLE.
    silence: std::time::Duration,
}

impl ImapNotifier {
    /// Tests only: lets the connection die the way a server
    /// closes it silently.
    #[cfg(feature = "test-support")]
    pub fn drop_connection(&mut self) {
        if let Some(session) = self.session.as_mut() {
            session.get_mut().dropped = true;
        }
    }
}

#[async_trait]
impl Notifier for ImapNotifier {
    /// During IDLE silence is normal, so it proves nothing: Stalwart and
    /// GreenMail sent nothing at all in six minutes, Dovecot "Still here"
    /// every two (measured on 2026-12-26). Whether the connection still
    /// stands only shows when the server has to answer. That is why IDLE
    /// ends and begins again at this pace.
    async fn wait(&mut self, at_most: std::time::Duration) -> Result<Notice> {
        let end = tokio::time::Instant::now() + at_most;
        loop {
            let rest = end.saturating_duration_since(tokio::time::Instant::now());
            let notice = self.idle(rest.min(self.silence)).await?;
            if notice == Notice::Changed || rest <= self.silence {
                return Ok(notice);
            }
        }
    }
}

impl ImapNotifier {
    /// One IDLE, from its start to the answer to DONE.
    async fn idle(&mut self, at_most: std::time::Duration) -> Result<Notice> {
        let session = self.session.take().ok_or_else(|| {
            ProtocolError::Unreachable(mail_texts::proto_bell_interrupted().to_owned())
        })?;
        // What the server reports between two IDLEs — during DONE or before
        // the next IDLE gets its "+" — async-imap does not store as a
        // response but in `unsolicited_responses`. Whoever does not look
        // there loses the second of two mails delivered in quick
        // succession (found on 14.12.2026).
        let unsolicited = session.unsolicited_responses.clone();
        if missed(|| unsolicited.try_recv().is_ok()) {
            self.session = Some(session);
            return Ok(Notice::Changed);
        }
        let mut handle = session.idle();
        let begun = handle.init().await;
        if let Some(lost) = handle.as_mut().why_lost() {
            return Err(lost);
        }
        begun.map_err(convert_error)?;
        if missed(|| unsolicited.try_recv().is_ok()) {
            let session = finish_idle(handle).await?;
            self.session = Some(session);
            return Ok(Notice::Changed);
        }
        handle.as_mut().allow_silence(None);
        let response = {
            // Hold on to the stop button: if it is dropped, the wait ends
            // at once with "interrupted".
            let (wait, _stop) = handle.wait_with_timeout(at_most);
            wait.await
        };
        handle.as_mut().allow_silence(Some(self.silence));
        // async-imap reports the end of the stream as "manually interrupted" —
        // the same silence as with every other command. The guard knows.
        if handle.as_mut().closed {
            return Err(connection_lost());
        }
        let notice = match response.map_err(convert_error)? {
            async_imap::extensions::idle::IdleResponse::NewData(_) => Notice::Changed,
            async_imap::extensions::idle::IdleResponse::Timeout => Notice::Quiet,
            async_imap::extensions::idle::IdleResponse::ManualInterrupt => {
                return Err(connection_lost());
            }
        };
        let session = finish_idle(handle).await?;
        // What came until the end of DONE belongs to this ring: the
        // sync afterwards sees it anyway. That way the "RECENT" that
        // GreenMail sends after the "EXISTS" does not ring a second time.
        let arrived_late = missed(|| unsolicited.try_recv().is_ok());
        self.session = Some(session);
        Ok(if arrived_late {
            Notice::Changed
        } else {
            notice
        })
    }
}

/// Drains the channel of unsolicited responses. `true` if something was
/// in it — then something happened in the folder that no IDLE reported.
/// Better to sync once too often than to lose a mail.
///
/// Takes the receiving as a function: the channel is an `async_channel`, and
/// pulling in a dependency of its own just to name the type is not
/// worth it.
fn missed(mut drain_one: impl FnMut() -> bool) -> bool {
    let mut got_any = false;
    while drain_one() {
        got_any = true;
    }
    got_any
}

/// Send DONE and wait for the tagged response — with a deadline.
async fn finish_idle(
    handle: async_imap::extensions::idle::Handle<GuardedStream>,
) -> Result<ServerSession> {
    let session = tokio::time::timeout(IDLE_DONE_TIMEOUT, handle.done())
        .await
        .map_err(|_| ProtocolError::Unreachable(mail_texts::proto_idle_stuck().to_owned()))?
        .map_err(convert_error)?;
    if session.get_ref().closed {
        return Err(connection_lost());
    }
    Ok(session)
}

/// The changes path fetches at most this much new mail at once; the rest
/// comes with the next batch (`Changes::more`).
const MAX_NEW: u32 = 200;

/// The sync state from the response to EXAMINE/SELECT.
fn sync_state_from(mailbox: &async_imap::types::Mailbox) -> SyncState {
    SyncState {
        uidvalidity: mailbox.uid_validity,
        uidnext: mailbox.uid_next,
        count: Some(mailbox.exists),
        highestmodseq: mailbox.highest_modseq,
        state: None,
    }
}

/// A UID set in the compact IMAP notation: `3:7,9,12:14`.
///
/// The known UIDs of a folder are almost always contiguous, and 200
/// single numbers would be a command line of over a kilobyte.
/// Expects UIDs sorted ascending without duplicates.
fn uid_set(uids: &[u32]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut run: Option<(u32, u32)> = None;
    for &uid in uids {
        run = match run {
            Some((start, end)) if uid == end + 1 => Some((start, uid)),
            Some(finished) => {
                parts.push(set_part(finished));
                Some((uid, uid))
            }
            None => Some((uid, uid)),
        };
    }
    if let Some(finished) = run {
        parts.push(set_part(finished));
    }
    parts.join(",")
}

/// Like `uid_set`, spread over several commands. A folder in which a lot
/// was deleted has hardly any contiguous UIDs; with a few thousand
/// backfilled mails the line otherwise gets longer than a server accepts —
/// and then every sync fails. Servers must handle 8000 characters
/// (RFC 7162, section 4).
fn uid_sets(uids: &[u32]) -> Vec<String> {
    const MAX_SET_CHARS: usize = 7_500;
    let mut sets: Vec<String> = Vec::new();
    for part in uid_set(uids).split(',').filter(|part| !part.is_empty()) {
        match sets.last_mut() {
            Some(set) if set.len() + part.len() < MAX_SET_CHARS => {
                set.push(',');
                set.push_str(part);
            }
            _ => sets.push(part.to_owned()),
        }
    }
    sets
}

fn set_part((start, end): (u32, u32)) -> String {
    if start == end {
        start.to_string()
    } else {
        format!("{start}:{end}")
    }
}

#[async_trait]
impl AccountBackend for ImapBackend {
    async fn folders(&self) -> Result<Vec<Folder>> {
        with_session!(self, RetryPolicy::Retry, |session| {
            let mut stream = session
                .list(Some(""), Some("*"))
                .await
                .map_err(convert_error)?;
            let mut folders = Vec::new();
            while let Some(entry) = stream.next().await {
                let entry = entry.map_err(convert_error)?;

                // A folder that cannot hold anything is still interesting for a
                // folder list — it carries children. But one that cannot be
                // selected must not be clickable.
                let selectable = !entry
                    .attributes()
                    .iter()
                    .any(|attribute| matches!(attribute, NameAttribute::NoSelect));
                if !selectable {
                    continue;
                }

                let full_path = entry.name().to_owned();
                let delimiter = entry
                    .delimiter()
                    .and_then(|d| d.chars().next())
                    .unwrap_or('/');
                let parent = full_path
                    .rsplit_once(delimiter)
                    .map(|(parent, _)| parent.to_owned())
                    .filter(|parent| !parent.is_empty());
                folders.push(Folder {
                    name: mailbox_name::decode(
                        full_path.rsplit(delimiter).next().unwrap_or(&full_path),
                    ),
                    path: full_path,
                    delimiter,
                    parent,
                    total: 0,
                    unread: 0,
                    role: role_from_attributes(entry.attributes()),
                    uidvalidity: None,
                    highestmodseq: None,
                });
            }
            // There is always an inbox. Nothing at all is a rejected LIST,
            // which async-imap does not tell from an empty one.
            if folders.is_empty() {
                return Err(ProtocolError::Unexpected(
                    mail_texts::proto_folders_withheld().to_owned(),
                ));
            }

            Ok(folders)
        })
    }

    async fn unread(&self, paths: &[String]) -> Result<HashMap<String, u32>> {
        with_session!(self, RetryPolicy::Retry, |session| {
            tokio::time::timeout(self.backfill_timeout, count_unread(session, paths))
                .await
                .unwrap_or_else(|_| {
                    Err(ProtocolError::Unreachable(
                        mail_texts::proto_no_response().to_owned(),
                    ))
                })
        })
    }

    async fn headers(&self, path: &str, cursor: Option<&str>, count: u32) -> Result<Page> {
        with_session!(self, RetryPolicy::Retry, |session| {
            let (uids, sync_state) = Self::uids_descending(session, path).await?;
            let uidvalidity = sync_state.uidvalidity;
            // The sync state only applies to the first page: only from there
            // does the next sync start.
            let sync_state = cursor.is_none().then_some(sync_state);
            // With IMAP the cursor is the last UID delivered.
            let begin = match cursor.and_then(|value| value.parse::<u32>().ok()) {
                Some(bound) => uids
                    .iter()
                    .position(|&uid| uid < bound)
                    .unwrap_or(uids.len()),
                None => 0,
            };
            let window: Vec<u32> = uids
                .iter()
                .skip(begin)
                .take(count as usize)
                .copied()
                .collect();

            if window.is_empty() {
                return Ok(Page {
                    headers: Vec::new(),
                    next_cursor: None,
                    uidvalidity,
                    sync_state,
                });
            }

            let set = window
                .iter()
                .map(|uid| uid.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let query = format!("(UID FLAGS INTERNALDATE RFC822.SIZE {HEADER_FIELDS})");

            let mut stream = session.uid_fetch(set, query).await.map_err(convert_error)?;
            let mut headers = Vec::new();
            while let Some(response) = stream.next().await {
                let response = response.map_err(convert_error)?;
                if let Some(line) = from_fetch_response(&response) {
                    headers.push(line);
                }
            }
            drop(stream);
            // Without this a rejected FETCH counts as an empty folder, and
            // the core clears it on the device.
            complete_headers(session, &window, &mut headers).await?;

            // The server delivers in any order; the UI wants
            // newest first.
            //
            // Sorting is by the ORDER IN THE WINDOW, not by the
            // id: since the switch to JMAP that is a string,
            // and there "10" comes before "9". The window is already built
            // descending by UID — it is the right order, and keeping it costs
            // nothing.
            let order: std::collections::HashMap<String, usize> = window
                .iter()
                .enumerate()
                .map(|(index, uid)| (uid.to_string(), index))
                .collect();
            headers.sort_by_key(|line| order.get(&line.id).copied().unwrap_or(usize::MAX));

            let next_cursor = uids.get(begin + window.len()).map(|_| {
                window
                    .last()
                    .copied()
                    .expect("window is not empty")
                    .to_string()
            });

            Ok(Page {
                headers,
                next_cursor,
                uidvalidity,
                sync_state,
            })
        })
    }

    /// Searches downwards from the newest known UID, in windows that
    /// double until enough is missing. `UID SEARCH ALL` lists about 700 KB of
    /// numbers for 100,000 mails — per backfill, on the phone too.
    async fn backfill(
        &self,
        path: &str,
        known: &HashSet<String>,
        refetch: &HashSet<String>,
        count: u32,
    ) -> Result<Backfill> {
        let no_response = || ProtocolError::Unreachable(mail_texts::proto_no_response().to_owned());
        // Waiting for the session counts too: maybe another
        // command is stuck on it.
        drop(
            tokio::time::timeout(self.backfill_timeout, self.session())
                .await
                .map_err(|_| no_response())??,
        );
        with_session!(self, RetryPolicy::Retry, |session| {
            let fetch = fetch_missing(session, path, known, refetch, count);
            tokio::time::timeout(self.backfill_timeout, fetch)
                .await
                .unwrap_or_else(|_| Err(no_response()))
        })
    }

    async fn ids(&self, path: &str) -> Result<IdList> {
        with_session!(self, RetryPolicy::Retry, |session| {
            let (mut uids, sync_state) = Self::uids_descending(session, path).await?;
            uids.reverse();
            Ok(id_list(&uids, sync_state.uidvalidity, 1))
        })
    }

    /// Without new mail this is a single EXAMINE, no matter how full the folder
    /// is. Moving assigns a new, higher UID, so the search from the cursor
    /// covers that too.
    async fn new_ids(
        &self,
        path: &str,
        uidvalidity: Option<u32>,
        cursor: &str,
    ) -> Result<Option<IdList>> {
        let Ok(start_at) = cursor.parse::<u32>() else {
            return Ok(None);
        };
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(path).await.map_err(convert_error)?;
            if mailbox.uid_validity != uidvalidity {
                return Ok(None);
            }
            let mut uids = Vec::new();
            if mailbox.uid_next.is_none_or(|next| next > start_at) {
                uids = find_uids(session, &format!("UID {start_at}:*")).await?;
                // `n:*` names the highest UID even when it is below n.
                uids.retain(|uid| *uid >= start_at);
                uids.sort_unstable();
            }
            Ok(Some(id_list(&uids, uidvalidity, start_at)))
        })
    }

    async fn headers_of(
        &self,
        path: &str,
        uidvalidity: Option<u32>,
        ids: &[String],
    ) -> Result<Option<Vec<Headers>>> {
        let mut uids = ids
            .iter()
            .map(|id| to_uid(id))
            .collect::<Result<Vec<u32>>>()?;
        uids.sort_unstable();
        uids.dedup();
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(path).await.map_err(convert_error)?;
            if mailbox.uid_validity != uidvalidity {
                return Ok(None);
            }
            let mut headers = Vec::new();
            if !uids.is_empty() {
                headers = fetch_headers(session, &uids).await?;
            }
            if headers.is_empty() && !uids.is_empty() {
                not_rejected(session, &uids).await?;
            }
            Ok(Some(headers))
        })
    }

    async fn raw_message_at(&self, path: &str, location: &Location) -> Result<RawLookup> {
        let uid = to_uid(&location.id)?;
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(path).await.map_err(convert_error)?;
            if mailbox.uid_validity != location.uidvalidity {
                return Ok(RawLookup::UidValidityChanged);
            }
            let mut stream = session
                .uid_fetch(uid.to_string(), "BODY.PEEK[]")
                .await
                .map_err(convert_error)?;
            let mut raw = None;
            // Read to the end: after that the connection is free for the
            // question below.
            while let Some(response) = stream.next().await {
                let response = response.map_err(convert_error)?;
                if let Some(raw_data) = response.body() {
                    raw = Some(raw_data.to_vec());
                }
            }
            drop(stream);
            match raw {
                Some(raw) => Ok(RawLookup::Found(raw)),
                None => {
                    not_rejected(session, &[uid]).await?;
                    Ok(RawLookup::Gone)
                }
            }
        })
    }

    /// Asks for `BODYSTRUCTURE`, a few hundred bytes per mail.
    ///
    /// A nested response that imap-proto does not understand (say a
    /// file name with a wrong escape character) breaks off the stream, and
    /// the connection is gone. What came before counts; the next mail is
    /// probably the culprit and is asked on its own. What is not readable
    /// on its own either counts as without attachment until someone opens the
    /// mail — otherwise it would cost a new login on every sync.
    async fn has_attachments(&self, path: &str, ids: &[String]) -> Result<Vec<(String, bool)>> {
        let mut all: Vec<u32> = ids.iter().filter_map(|uid| uid.parse().ok()).collect();
        all.sort_unstable();
        let mut findings: Vec<(String, bool)> = Vec::new();
        let mut aborts = 0;
        let mut stack = vec![all];
        while let Some(uids) = stack.pop() {
            if uids.is_empty() {
                continue;
            }
            let mut fetched: HashMap<u32, Option<bool>> = HashMap::new();
            let mut unreadable = false;
            let result = with_session!(self, RetryPolicy::Retry, |session| {
                fetched.clear();
                let read = read_structures(session, path, &uids, &mut fetched, &mut unreadable);
                tokio::time::timeout(self.backfill_timeout, read)
                    .await
                    .unwrap_or_else(|_| {
                        Err(ProtocolError::Unexpected(
                            mail_texts::proto_no_response_bodystructure().to_owned(),
                        ))
                    })
            });
            if result.is_ok() {
                // Answered, but without a readable structure.
                for finding in fetched.values_mut() {
                    finding.get_or_insert(false);
                }
            }
            fetched.retain(|_, finding| finding.is_some());
            findings.extend(
                fetched
                    .iter()
                    .map(|(uid, finding)| (uid.to_string(), *finding == Some(true))),
            );
            match result {
                Ok(()) => continue,
                Err(error) if !unreadable => return Err(error),
                Err(_) => {}
            }
            let mut rest = uids;
            rest.retain(|uid| !fetched.contains_key(uid));
            if let [uid] = rest[..] {
                tracing::warn!(%path, uid, "mail structure not readable");
                findings.push((uid.to_string(), false));
                continue;
            }
            aborts += 1;
            if aborts == MAX_ABORTS {
                break;
            }
            let tail = rest.split_off(1.min(rest.len()));
            stack.extend([tail, rest]);
        }
        Ok(findings)
    }

    /// The changes path for IMAP.
    ///
    /// - **New** is whatever lies from the remembered UIDNEXT on: `UID FETCH n:*`.
    /// - **Flags and deletions** from the server's change log since the
    ///   remembered HIGHESTMODSEQ (`changed_since`): a few bytes, no matter
    ///   how many mails are on the device.
    /// - **Deletions with CONDSTORE alone** are not in the log. The count
    ///   tells whether there are any; only then does `UID SEARCH` ask which.
    /// - **Without a change log**, or without a usable HIGHESTMODSEQ, via the
    ///   known UIDs: `UID FETCH <known> (UID FLAGS)`, about 40 bytes per
    ///   mail. What the server does not return there no longer exists.
    async fn changes(
        &self,
        path: &str,
        sync_state: &SyncState,
        known: &[String],
    ) -> Result<Option<Changes>> {
        let (Some(old_uidnext), Some(old_count), Some(old_validity)) =
            (sync_state.uidnext, sync_state.count, sync_state.uidvalidity)
        else {
            return Ok(None);
        };
        let mut known_uids: Vec<u32> = known.iter().filter_map(|id| id.parse().ok()).collect();
        known_uids.sort_unstable();
        known_uids.dedup();
        if known_uids.is_empty() {
            return Ok(None);
        }

        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(path).await.map_err(convert_error)?;
            let mut now = sync_state_from(&mailbox);
            // A different folder under the same name: every known UID may
            // point to a foreign message. The full path decides that,
            // and it also cleans up.
            if now.uidvalidity != Some(old_validity) {
                return Ok(None);
            }
            let Some(uidnext) = now.uidnext else {
                return Ok(None);
            };

            let mut headers = Vec::new();
            if uidnext > old_uidnext {
                let query = format!("(UID FLAGS INTERNALDATE RFC822.SIZE {HEADER_FIELDS})");
                let mut new_ones: Vec<u32> = if uidnext - old_uidnext <= MAX_NEW {
                    (old_uidnext..uidnext).collect()
                } else {
                    // UIDs may have large holes: ask which there are.
                    find_uids(session, &format!("UID {old_uidnext}:*")).await?
                };
                new_ones.retain(|uid| (old_uidnext..uidnext).contains(uid));
                new_ones.sort_unstable();
                if let Some(&next) = new_ones.get(MAX_NEW as usize) {
                    new_ones.truncate(MAX_NEW as usize);
                    let mut stream = session
                        .uid_fetch(uid_set(&new_ones), query)
                        .await
                        .map_err(convert_error)?;
                    while let Some(response) = stream.next().await {
                        let response = response.map_err(convert_error)?;
                        // The server may report flags of others in between.
                        if response
                            .uid
                            .is_some_and(|uid| new_ones.binary_search(&uid).is_ok())
                        {
                            headers.extend(from_fetch_response(&response));
                        }
                    }
                    drop(stream);
                    complete_headers(session, &new_ones, &mut headers).await?;
                    // As if the folder ended here. Flags and deletions are
                    // the last batch's business: HIGHESTMODSEQ stays, and the
                    // count says how many were there without a deletion.
                    let sync_state = SyncState {
                        uidnext: Some(next),
                        count: Some(old_count + headers.len() as u32),
                        ..sync_state.clone()
                    };
                    return Ok(Some(Changes {
                        headers,
                        sync_state,
                        more: true,
                        ..Changes::default()
                    }));
                }
                let mut stream = session
                    .uid_fetch(format!("{old_uidnext}:*"), query)
                    .await
                    .map_err(convert_error)?;
                while let Some(response) = stream.next().await {
                    let response = response.map_err(convert_error)?;
                    // `n:*` returns the highest message even when it lies
                    // BELOW n — RFC 9051 wants it that way (`*` is the highest
                    // UID, and `n:*` is the same as `*:n`).
                    if response.uid.is_some_and(|uid| uid >= old_uidnext)
                        && let Some(line) = from_fetch_response(&response)
                    {
                        headers.push(line);
                    }
                }
                drop(stream);
                // From now on nobody asks below `uidnext` again: whatever
                // the FETCH left out would be missing for good (#2006).
                complete_headers(session, &new_ones, &mut headers).await?;
                headers.sort_by_key(|line| std::cmp::Reverse(line.id.parse::<u32>().unwrap_or(0)));
            }

            let nothing_missing = now.count == Some(old_count + headers.len() as u32);
            let log = match (sync_state.highestmodseq, now.highestmodseq) {
                (Some(old), Some(new)) if old == new => Some(LoggedChanges::default()),
                (Some(old), Some(new)) if old < new => {
                    changed_since(session, &known_uids, old).await?
                }
                // Never asked before, or the server started counting anew.
                _ => None,
            };
            let (flags, removed) = match log {
                Some(LoggedChanges {
                    flags,
                    vanished: Some(vanished),
                }) => {
                    let gone = |uid: &u32| vanished.iter().any(|range| range.contains(uid));
                    (flags, known_uids.iter().copied().filter(gone).collect())
                }
                Some(log) if nothing_missing => (log.flags, Vec::new()),
                Some(log) => (log.flags, no_longer_there(session, &known_uids).await?),
                None => {
                    let flags = fetch_flags(session, &known_uids).await?;
                    let answered: HashSet<u32> = flags.iter().map(|(uid, _)| *uid).collect();
                    // Gone is only what the search does not find. If the
                    // server rejects the FETCH, simply nothing comes, and
                    // without this question the whole folder would be
                    // "deleted".
                    let removed = if known_uids.iter().all(|uid| answered.contains(uid)) {
                        Vec::new()
                    } else {
                        no_longer_there(session, &known_uids).await?
                    };
                    // Rejected halfway: compare all of them again next time.
                    if answered.len() + removed.len() < known_uids.len() {
                        now.highestmodseq = None;
                    }
                    (flags, removed)
                }
            };
            // Everything here is gone, nothing new came, and yet there are
            // mails in the folder: possible if older ones were never fetched.
            // Then the server has to name at least one.
            if headers.is_empty() && removed.len() == known_uids.len() {
                let all = match now.count {
                    Some(0) => Vec::new(),
                    _ => find_uids(session, "ALL").await?,
                };
                not_suddenly_empty(now.count, &all)?;
            }
            let flags = flags
                .into_iter()
                .map(|(uid, flags)| (uid.to_string(), flags))
                .collect();
            let removed = removed.iter().map(u32::to_string).collect();

            Ok(Some(Changes {
                headers,
                flags,
                removed,
                sync_state: now,
                more: false,
            }))
        })
    }

    async fn raw_message(&self, path: &str, id: &str) -> Result<Vec<u8>> {
        with_session!(self, RetryPolicy::Retry, |session| {
            session.examine(path).await.map_err(convert_error)?;
            let mut stream = session
                .uid_fetch(id.to_owned(), "BODY.PEEK[]")
                .await
                .map_err(convert_error)?;

            while let Some(response) = stream.next().await {
                let response = response.map_err(convert_error)?;
                if let Some(raw_data) = response.body() {
                    return Ok(raw_data.to_vec());
                }
            }

            Err(ProtocolError::Unexpected(
                mail_texts::proto_message_without_content(id, path),
            ))
        })
    }

    async fn set_flags(&self, path: &str, id: &str, add: &[Flag], remove: &[Flag]) -> Result<()> {
        with_session!(self, RetryPolicy::Retry, |session| {
            // SELECT, not EXAMINE: writing needs a writable
            // folder.
            session.select(path).await.map_err(convert_error)?;

            for (ch, flags) in [('+', add), ('-', remove)] {
                if flags.is_empty() {
                    continue;
                }
                let list = flags.iter().map(to_imap_flag).collect::<Vec<_>>().join(" ");
                let mut stream = session
                    .uid_store(id.to_owned(), format!("{ch}FLAGS.SILENT ({list})"))
                    .await
                    .map_err(convert_error)?;
                // The stream MUST be drained, otherwise the server's response
                // stays in the buffer and lands as garbage before the next response.
                while let Some(response) = stream.next().await {
                    response.map_err(convert_error)?;
                }
            }

            Ok(())
        })
    }

    async fn move_message(&self, from: &str, id: &str, destination: &str) -> Result<()> {
        with_session!(self, RetryPolicy::NoRetry, |session| {
            session.select(from).await.map_err(convert_error)?;
            session
                .uid_mv(id.to_owned(), destination)
                .await
                .map_err(convert_error)
        })
    }

    async fn move_located(&self, from: &str, location: &Location, to: &str) -> Result<bool> {
        with_session!(self, RetryPolicy::NoRetry, |session| {
            let mailbox = session.select(from).await.map_err(convert_error)?;
            if let (Some(known), Some(now)) = (location.uidvalidity, mailbox.uid_validity)
                && known != now
            {
                return Ok(false);
            }
            session
                .uid_mv(&location.id, to)
                .await
                .map_err(convert_error)?;
            Ok(true)
        })
    }

    async fn append(&self, path: &str, raw: &[u8], received_at: i64, flags: &[Flag]) -> Result<()> {
        with_session!(self, RetryPolicy::NoRetry, |session| {
            let flag_list = (!flags.is_empty()).then(|| {
                format!(
                    "({})",
                    flags.iter().map(to_imap_flag).collect::<Vec<_>>().join(" ")
                )
            });

            // The date MUST go along. Without it the server sets the time of
            // the append, and a copied message carries the date of the
            // moving day — in a list sorted by date it slides to the top
            // and looks new.
            let date = crate::timestamp::to_imap_date(received_at);

            session
                .append(path, flag_list.as_deref(), Some(&date), raw)
                .await
                .map_err(convert_error)
        })
    }

    /// Per folder `EXAMINE` and `UID SEARCH`, then the headers of the
    /// newest `count` hits. Without ESEARCH/MULTISEARCH there is no other way
    /// than folder by folder; all on ONE connection.
    async fn search(&self, paths: &[String], query: &str, count: u32) -> Result<ServerSearch> {
        let parts = search_parts(query);
        if parts.is_empty() || paths.is_empty() {
            return Ok(ServerSearch::default());
        }
        with_session!(self, RetryPolicy::Retry, |session| {
            let mut result = ServerSearch::default();
            for path in paths {
                // async-imap reads a NO/BAD up to the tagged completion line:
                // the connection is clean afterwards, the next folder can
                // carry on with it.
                let mailbox = match session.examine(path).await {
                    Ok(mailbox) => mailbox,
                    Err(
                        async_imap::error::Error::No(reason)
                        | async_imap::error::Error::Bad(reason),
                    ) => {
                        tracing::info!(%path, %reason, "folder cannot be opened for searching");
                        result.rejected.push(path.clone());
                        continue;
                    }
                    Err(error) => return Err(convert_error(error)),
                };
                if session.get_ref().closed {
                    return Err(connection_lost());
                }
                let mut uids = match search_uids(session, &parts).await? {
                    Ok(uids) => uids,
                    Err(reason) => {
                        tracing::info!(%path, %reason, "folder rejects the search");
                        result.rejected.push(path.clone());
                        continue;
                    }
                };
                uids.sort_unstable_by(|left, right| right.cmp(left));
                uids.truncate(count.max(1) as usize);
                if uids.is_empty() {
                    continue;
                }
                for headers in fetch_headers(session, &uids).await? {
                    result.hits.push(ServerHit {
                        path: path.clone(),
                        headers,
                        uidvalidity: mailbox.uid_validity,
                    });
                }
            }
            Ok(result)
        })
    }

    async fn find_by_message_id(&self, path: &str, message_id: &str) -> Result<Lookup> {
        // It stands in quotes in the command; whatever could escape them
        // does not get in at all. Then nobody is asked.
        if message_id.is_empty()
            || !message_id
                .chars()
                .all(|ch| ch.is_ascii_graphic() && !matches!(ch, '"' | '\\'))
        {
            return Ok(Lookup::Unclear);
        }
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(path).await.map_err(convert_error)?;
            let found: Vec<u32> = session
                .uid_search(format!("HEADER Message-ID \"{message_id}\""))
                .await
                .map_err(convert_error)?
                .into_iter()
                .collect();
            // HEADER searches for a substring: "xa1@rustymail" would also match
            // a search for "a1@rustymail". What is deleted or moved afterwards
            // must be exactly this one.
            let mut matches_found = if found.is_empty() {
                Vec::new()
            } else {
                exact_matches(session, uid_set(&found), message_id).await?
            };
            // Stalwart does not search the Message-ID header unless
            // someone there turns on header indexing: the
            // search is always empty (#1964, measured on 21.12.2026, also
            // against mail.peppermint-digital.com). So a "no" from the search
            // means nothing; then we compare ourselves. An empty result
            // is only certain after that if the whole folder was looked through.
            let mut whole = true;
            if matches_found.is_empty() {
                (matches_found, whole) =
                    compare_locally(session, mailbox.exists, message_id).await?;
            }
            matches_found.sort_unstable();
            let locations = matches_found
                .into_iter()
                .map(|uid| Location {
                    id: uid.to_string(),
                    uidvalidity: mailbox.uid_validity,
                })
                .collect::<Vec<_>>();
            Ok(if locations.is_empty() && !whole {
                Lookup::Unclear
            } else {
                Lookup::from_locations(locations)
            })
        })
    }

    async fn delete_permanently(&self, path: &str, location: &Location) -> Result<bool> {
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.select(path).await.map_err(convert_error)?;
            if mailbox.uid_validity != location.uidvalidity {
                return Ok(false);
            }
            let uid = &location.id;
            let capabilities = session.capabilities().await.map_err(convert_error)?;
            // With Gmail a folder is a label: EXPUNGE in "Drafts"
            // only removes the label, and the version stays (with the
            // default "archive") in "All Mail". Gmail only deletes
            // permanently what is deleted in the trash.
            if capabilities.has_str("X-GM-EXT-1")
                && let Some(trash) = find_trash(session).await?
                && trash != path
            {
                let move_message = capabilities.has_str("MOVE");
                gmail_delete_via_trash(session, uid, &trash, move_message).await?;
                return Ok(true);
            }
            {
                let mut stream = session
                    .uid_store(uid, "+FLAGS.SILENT (\\Deleted)")
                    .await
                    .map_err(convert_error)?;
                while let Some(response) = stream.next().await {
                    response.map_err(convert_error)?;
                }
            }
            if capabilities.has_str("UIDPLUS") {
                let stream = session.uid_expunge(uid).await.map_err(convert_error)?;
                let mut stream = std::pin::pin!(stream);
                while let Some(response) = stream.next().await {
                    response.map_err(convert_error)?;
                }
                return Ok(true);
            }
            // Without UIDPLUS there is only the bare EXPUNGE, and that clears
            // away EVERYTHING marked as deleted in the folder — including what
            // another program has only just marked. So never; the
            // version stays marked until someone empties the folder.
            // The drafts list skips marked ones.
            Ok(true)
        })
    }

    /// Only the given UIDs: what fell into the trash after the person was
    /// asked stays. The search afterwards tells what is really gone; an
    /// EXPUNGE answers OK even if the server kept something.
    async fn delete_from_trash(
        &self,
        path: &str,
        uidvalidity: Option<u32>,
        ids: &[String],
    ) -> Result<Option<TrashDeletion>> {
        let mut uids = ids
            .iter()
            .map(|id| to_uid(id))
            .collect::<Result<Vec<u32>>>()?;
        uids.sort_unstable();
        uids.dedup();
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.select(path).await.map_err(convert_error)?;
            if mailbox.uid_validity != uidvalidity {
                return Ok(None);
            }
            let capabilities = session.capabilities().await.map_err(convert_error)?;
            let uidplus = capabilities.has_str("UIDPLUS");
            let mut left: HashSet<u32> = HashSet::new();
            for set in uid_sets(&uids) {
                if uidplus {
                    mark_and_expunge(session, &set).await?;
                } else {
                    expunge_without_uidplus(session, &set, &uids).await?;
                }
                left.extend(find_uids(session, &format!("UID {set}")).await?);
                // A lost connection looks like an empty answer.
                if session.get_ref().closed {
                    return Err(connection_lost());
                }
            }
            Ok(Some(TrashDeletion {
                gone: uids
                    .iter()
                    .filter(|uid| !left.contains(uid))
                    .map(u32::to_string)
                    .collect(),
                refused: (!left.is_empty())
                    .then(|| mail_texts::proto_trash_kept_by_server().to_owned()),
            }))
        })
    }

    async fn create_drafts_folder(&self) -> Result<String> {
        with_session!(self, RetryPolicy::Retry, |session| {
            // "Drafts", not "Entwürfe": every program recognises that name
            // even without SPECIAL-USE, and it needs no modified UTF-7.
            match session.create("Drafts").await {
                Ok(()) => Ok("Drafts".to_owned()),
                // Some servers (Courier, older Cyrus) only allow folders
                // below the inbox.
                Err(async_imap::error::Error::No(_)) => {
                    session
                        .create("INBOX.Drafts")
                        .await
                        .map_err(convert_error)?;
                    Ok("INBOX.Drafts".to_owned())
                }
                Err(error) => Err(convert_error(error)),
            }
        })
    }

    async fn create_sent_folder(&self) -> Result<String> {
        // "Sent" for the same reason as "Drafts" above.
        with_session!(self, RetryPolicy::Retry, |session| {
            match session.create("Sent").await {
                Ok(()) => Ok("Sent".to_owned()),
                Err(async_imap::error::Error::No(_)) => {
                    session.create("INBOX.Sent").await.map_err(convert_error)?;
                    Ok("INBOX.Sent".to_owned())
                }
                Err(error) => Err(convert_error(error)),
            }
        })
    }

    async fn supports_own_keywords(&self, path: &str) -> Result<bool> {
        let path = path.to_owned();
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(&path).await.map_err(convert_error)?;
            Ok(mailbox
                .permanent_flags
                .iter()
                .any(|flag| matches!(flag, async_imap::types::Flag::MayCreate)))
        })
    }

    async fn ensure_folder(&self, name: &str) -> Result<String> {
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(ProtocolError::Unexpected(
                mail_texts::proto_folder_name_not_allowed(name),
            ));
        }
        let name = name.to_owned();
        with_session!(self, RetryPolicy::Retry, |session| {
            // If it exists already, it is there — no matter under which of the
            // two paths. Look first, then create: a NO to CREATE does not say
            // whether the folder already exists or is forbidden.
            let mut present = Vec::new();
            {
                let mut stream = session
                    .list(Some(""), Some("*"))
                    .await
                    .map_err(convert_error)?;
                while let Some(entry) = stream.next().await {
                    present.push(entry.map_err(convert_error)?.name().to_owned());
                }
            }
            let under_inbox = format!("INBOX.{name}");
            if present.contains(&name) {
                return Ok(name.clone());
            }
            if present.contains(&under_inbox) {
                return Ok(under_inbox);
            }
            match session.create(&name).await {
                Ok(()) => Ok(name.clone()),
                // As with the drafts folder: some servers only allow folders
                // below the inbox.
                Err(async_imap::error::Error::No(_)) => {
                    session.create(&under_inbox).await.map_err(convert_error)?;
                    Ok(under_inbox)
                }
                Err(error) => Err(convert_error(error)),
            }
        })
    }

    async fn create_folder_below(&self, parent: &Folder, name: &str) -> Result<()> {
        let name = mailbox_name::encode(name);
        let path = format!("{}{}{name}", parent.path, parent.delimiter);
        with_session!(self, RetryPolicy::Retry, |session| {
            session.create(&path).await.map_err(convert_error)?;
            // Many programs show subscribed folders only. The folder is there
            // either way.
            if let Err(error) = session.subscribe(&path).await {
                tracing::debug!(%error, "new folder not subscribed");
            }
            Ok(())
        })
    }

    async fn account_metadata(&self, key: &str) -> Result<AccountMetadata> {
        with_session!(self, RetryPolicy::Retry, |session| {
            metadata::read(session, key).await
        })
    }

    async fn set_account_metadata(&self, key: &str, value: Option<&str>) -> Result<bool> {
        with_session!(self, RetryPolicy::Retry, |session| {
            metadata::write(session, key, value).await
        })
    }

    async fn send(&self, raw: &[u8], sender: &str, recipients: &[String]) -> Result<()> {
        let mut client = self.outbox().await?;
        submit(&mut client, raw, sender, recipients)
            .await
            .map_err(convert_smtp_error)
    }

    fn restart_connecting(&self) {
        self.restart.ring();
    }

    async fn notifier(&self, path: &str) -> Result<Option<Box<dyn Notifier>>> {
        Ok(self
            .imap_notifier(path)
            .await?
            .map(|notifier| Box::new(notifier) as Box<dyn Notifier>))
    }

    async fn check_connection(&self) -> Result<()> {
        self.folders().await?;
        // `connect` logs in (EHLO, AUTH) — nothing is sent.
        let client = self.outbox().await?;
        if let Err(error) = client.quit().await {
            tracing::debug!(%error, "QUIT after the check rejected");
        }
        Ok(())
    }
}

/// The role of a folder from the SPECIAL-USE attributes (RFC 6154) — not
/// from the name. A folder "Archiv" can be an ordinary one, and
/// "[Gmail]/All Mail" is none, although it sounds like one.
///
/// **The typed variants first.** `imap-proto` translates `\Sent`,
/// `\Drafts`, `\Trash`, `\Junk`, `\Archive`, `\All` and `\Flagged` into
/// enum values of their own — they do NOT end up in `Extension`. Whoever only
/// looks there silently throws away every role and does not notice:
/// a server without SPECIAL-USE (GreenMail, say) behaves the same way.
/// Found on 12.11.2026 against the real Stalwart, which sends all four.
/// The folder with SPECIAL-USE `\Trash` — with Gmail, depending on the language,
/// "[Gmail]/Trash", "[Gmail]/Papierkorb" … The name does not give it away.
async fn find_trash(session: &mut ServerSession) -> Result<Option<String>> {
    let mut stream = session
        .list(Some(""), Some("*"))
        .await
        .map_err(convert_error)?;
    let mut found = None;
    while let Some(entry) = stream.next().await {
        let entry = entry.map_err(convert_error)?;
        if found.is_none()
            && entry
                .attributes()
                .iter()
                .any(|attribute| matches!(attribute, NameAttribute::Trash))
        {
            found = Some(entry.name().to_owned());
        }
    }
    Ok(found)
}

/// Deletes a message at Gmail so that it also vanishes from "All
/// Mail": move it to the trash, delete it there.
/// The selected folder is the one `uid` lies in.
///
/// Sources (Google for Developers): the IMAP settings of a
/// Gmail account know only `archive`, `trash` and `deleteForever`
/// (`expungeBehavior`) for "marked as deleted and expunged from the last
/// visible folder", plus `autoExpunge`
/// (developers.google.com/workspace/gmail/api/reference/rest/v1/ImapSettings).
/// IMAP cannot see how the account is set up — the path via the
/// trash works for every setting. In the trash the message is found again
/// via X-GM-MSGID, which does not change when moving
/// (developers.google.com/workspace/gmail/imap/imap-extensions).
///
/// The order matters: setting `\Deleted` in the drafts folder first
/// would mean, with Gmail's "Auto-Expunge" (the default), that the message
/// is immediately only archived — and no longer in the folder it
/// was supposed to be moved from.
async fn gmail_delete_via_trash(
    session: &mut ServerSession,
    uid: &str,
    trash: &str,
    move_message: bool,
) -> Result<()> {
    let mut id = None;
    {
        let stream = session
            .uid_fetch(uid, "(UID X-GM-MSGID)")
            .await
            .map_err(convert_error)?;
        let mut stream = std::pin::pin!(stream);
        while let Some(response) = stream.next().await {
            let response = response.map_err(convert_error)?;
            if let Some(gm_id) = response.gmail_msg_id() {
                id = Some(*gm_id);
            }
        }
    }
    // No longer there: already deleted, by whatever path.
    let Some(id) = id else {
        return Ok(());
    };

    if move_message {
        session.uid_mv(uid, trash).await.map_err(convert_error)?;
    } else {
        // Without MOVE: copy and remove here. At Gmail that only removes
        // the label "Drafts" — the copy in the trash carries the message.
        session.uid_copy(uid, trash).await.map_err(convert_error)?;
        mark_and_expunge(session, uid).await?;
    }

    session.select(trash).await.map_err(convert_error)?;
    let matches_found = session
        .uid_search(format!("X-GM-MSGID {id}"))
        .await
        .map_err(convert_error)?;
    let mut matches_found: Vec<u32> = matches_found.into_iter().collect();
    matches_found.sort_unstable();
    if matches_found.is_empty() {
        return Ok(());
    }
    let set = matches_found
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    mark_and_expunge(session, &set).await
}

/// Removes `set` with the bare EXPUNGE, which takes everything marked
/// `\Deleted` along. What another program marked and is not in `ours` loses
/// the mark for that moment and gets it back. If the connection dies in
/// between, a mark is missing afterwards, never a message.
async fn expunge_without_uidplus(
    session: &mut ServerSession,
    set: &str,
    ours: &[u32],
) -> Result<()> {
    let mut foreign = find_uids(session, "DELETED").await?;
    if session.get_ref().closed {
        return Err(connection_lost());
    }
    foreign.retain(|uid| !ours.contains(uid));
    foreign.sort_unstable();
    let foreign = uid_sets(&foreign);
    for part in &foreign {
        store_flags(session, part, "-FLAGS.SILENT (\\Deleted)").await?;
    }
    store_flags(session, set, "+FLAGS.SILENT (\\Deleted)").await?;
    {
        let stream = session.expunge().await.map_err(convert_error)?;
        let mut stream = std::pin::pin!(stream);
        while let Some(response) = stream.next().await {
            response.map_err(convert_error)?;
        }
    }
    for part in &foreign {
        store_flags(session, part, "+FLAGS.SILENT (\\Deleted)").await?;
    }
    Ok(())
}

async fn store_flags(session: &mut ServerSession, set: &str, change: &str) -> Result<()> {
    let mut stream = session
        .uid_store(set, change)
        .await
        .map_err(convert_error)?;
    while let Some(response) = stream.next().await {
        response.map_err(convert_error)?;
    }
    Ok(())
}

/// Set `\Deleted` and remove exactly these UIDs (UID EXPUNGE, UIDPLUS —
/// Gmail supports it).
async fn mark_and_expunge(session: &mut ServerSession, set: &str) -> Result<()> {
    {
        let mut stream = session
            .uid_store(set, "+FLAGS.SILENT (\\Deleted)")
            .await
            .map_err(convert_error)?;
        while let Some(response) = stream.next().await {
            response.map_err(convert_error)?;
        }
    }
    let stream = session.uid_expunge(set).await.map_err(convert_error)?;
    let mut stream = std::pin::pin!(stream);
    while let Some(response) = stream.next().await {
        response.map_err(convert_error)?;
    }
    Ok(())
}

fn role_from_attributes(attributes: &[NameAttribute<'_>]) -> Option<String> {
    attributes.iter().find_map(|attribute| {
        let role = match attribute {
            NameAttribute::Sent => "sent",
            NameAttribute::Drafts => "drafts",
            NameAttribute::Trash => "trash",
            NameAttribute::Junk => "junk",
            NameAttribute::Archive => "archive",
            NameAttribute::All => "all",
            NameAttribute::Flagged => "flagged",
            // For servers that send attributes of their own. Here the
            // backslash is still in front.
            NameAttribute::Extension(value) => {
                let value = value.trim_start_matches('\\').to_ascii_lowercase();
                return matches!(
                    value.as_str(),
                    "sent" | "drafts" | "trash" | "junk" | "archive" | "all" | "flagged"
                )
                .then_some(value);
            }
            _ => return None,
        };
        Some(role.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rejection_reads_like_the_server_said_it() {
        use async_imap::error::Error;
        let words = |code: Option<&str>, info: Option<&str>| {
            convert_error(Error::No(format!("code: {code:?}, info: {info:?}")))
        };
        let refused = words(Some("TryCreate"), Some("No folder \"Trash\""));
        assert!(
            matches!(refused, ProtocolError::Unexpected(text) if text == "No folder \"Trash\"")
        );
        let later = words(None, Some("[LIMIT] Too many requests"));
        assert!(matches!(later, ProtocolError::Unreachable(text) if text.starts_with("[LIMIT]")));
        let silent = words(None, None);
        assert!(
            matches!(silent, ProtocolError::Unexpected(text) if text == "code: None, info: None")
        );
    }

    #[test]
    fn the_sender_has_name_and_address() {
        let read_from = |from: &str| {
            let raw = format!("From: {from}\r\nSubject: x\r\n\r\n");
            sender(
                &MessageParser::default()
                    .parse_headers(raw.as_bytes())
                    .expect("header"),
            )
        };
        let want = |name: Option<&str>| (name.map(str::to_owned), "a@b.example".to_owned());
        assert_eq!(
            read_from("\"Sommer, Lena\" <a@b.example>"),
            want(Some("Sommer, Lena"))
        );
        assert_eq!(
            read_from("=?utf-8?q?=C3=96zlem_=C3=9Cnal?= <a@b.example>"),
            want(Some("Özlem Ünal"))
        );
        assert_eq!(read_from("a@b.example"), want(None));
        assert_eq!(read_from("\" \" <a@b.example>"), want(None));
    }

    #[test]
    fn recipients_come_with_names_even_from_groups() {
        let raw = "To: =?utf-8?q?=C3=96zlem_=C3=9Cnal?= <o@b.example>, a@b.example\r\n\
                   Cc: Team: \"Muster, Max\" <m@b.example>, e@b.example;\r\n\r\n";
        let header = MessageParser::default()
            .parse_headers(raw.as_bytes())
            .expect("header");
        let want = |name: Option<&str>, address: &str| Address {
            name: name.map(str::to_owned),
            address: address.to_owned(),
        };
        assert_eq!(
            addresses(header.to()),
            [
                want(Some("Özlem Ünal"), "o@b.example"),
                want(None, "a@b.example")
            ]
        );
        assert_eq!(
            addresses(header.cc()),
            [
                want(Some("Muster, Max"), "m@b.example"),
                want(None, "e@b.example")
            ]
        );
        assert_eq!(addresses(None), []);
    }

    #[test]
    fn uid_sets_become_ranges() {
        assert_eq!(uid_set(&[1, 2, 3, 5, 7, 8]), "1:3,5,7:8");
        assert_eq!(uid_set(&[42]), "42");
        assert_eq!(uid_set(&[]), "");
    }

    #[test]
    fn long_uid_sets_are_split_over_several_commands() {
        assert_eq!(uid_sets(&[]), Vec::<String>::new());
        assert_eq!(uid_sets(&[3, 4, 5, 9]), ["3:5,9"]);
        // Every second UID is missing: nothing can be merged.
        let uids: Vec<u32> = (0..10_000).map(|n| 100_000 + 2 * n).collect();
        let sets = uid_sets(&uids);
        assert!(sets.len() > 1);
        assert!(sets.iter().all(|set| set.len() <= 7_500));
        let roundtrip: Vec<u32> = sets
            .iter()
            .flat_map(|set| set.split(','))
            .map(|uid| uid.parse().unwrap())
            .collect();
        assert_eq!(roundtrip, uids);
    }

    #[test]
    fn the_typed_attributes_are_recognised() {
        // Exactly the case that failed silently: imap-proto returns `\Sent` as
        // a variant of its own, not as Extension.
        assert_eq!(
            role_from_attributes(&[NameAttribute::Sent]).as_deref(),
            Some("sent")
        );
        assert_eq!(
            role_from_attributes(&[NameAttribute::Trash]).as_deref(),
            Some("trash")
        );
        assert_eq!(
            role_from_attributes(&[NameAttribute::Drafts]).as_deref(),
            Some("drafts")
        );
        assert_eq!(
            role_from_attributes(&[NameAttribute::Junk]).as_deref(),
            Some("junk")
        );
    }

    #[test]
    fn unknown_attributes_via_the_extension() {
        assert_eq!(
            role_from_attributes(&[NameAttribute::Extension("\\Archive".into())]).as_deref(),
            Some("archive")
        );
    }

    #[test]
    fn ordinary_attributes_give_no_role() {
        assert_eq!(
            role_from_attributes(&[NameAttribute::NoInferiors, NameAttribute::Unmarked]),
            None
        );
        assert_eq!(role_from_attributes(&[]), None);
    }
}

fn to_imap_flag(flag: &Flag) -> String {
    match flag {
        Flag::Seen => "\\Seen".to_owned(),
        Flag::Flagged => "\\Flagged".to_owned(),
        Flag::Answered => "\\Answered".to_owned(),
        Flag::Draft => "\\Draft".to_owned(),
        Flag::Deleted => "\\Deleted".to_owned(),
        // $Forwarded is a keyword, not a system flag — without
        // backslash.
        Flag::Forwarded => "$Forwarded".to_owned(),
        Flag::Keyword(name) => name.clone(),
    }
}

fn from_imap_flag(flag: &async_imap::types::Flag<'_>) -> Flag {
    use async_imap::types::Flag as ImapFlag;
    match flag {
        ImapFlag::Seen => Flag::Seen,
        ImapFlag::Flagged => Flag::Flagged,
        ImapFlag::Answered => Flag::Answered,
        ImapFlag::Draft => Flag::Draft,
        ImapFlag::Deleted => Flag::Deleted,
        ImapFlag::Custom(name) if name.eq_ignore_ascii_case("$forwarded") => Flag::Forwarded,
        ImapFlag::Custom(name) => Flag::Keyword(name.to_string()),
        other_value => Flag::Keyword(format!("{other_value:?}")),
    }
}

/// Display name and address of the first sender.
fn sender(header: &mail_parser::Message<'_>) -> (Option<String>, String) {
    let first = header.from().and_then(|list| list.first());
    let name = first
        .and_then(|person| person.name())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    let address = first
        .and_then(|person| person.address())
        .unwrap_or_default();
    (name, address.to_owned())
}

/// All with an address. `mailboxes()` resolves groups ("Team: a@x, b@x;").
fn addresses(list: Option<mail_parser::AddressList<'_>>) -> Vec<Address> {
    let Some(list) = list else {
        return Vec::new();
    };
    list.mailboxes()
        .filter_map(|person| {
            Some(Address {
                name: person
                    .name()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned),
                address: person.address()?.to_owned(),
            })
        })
        .collect()
}

fn from_fetch_response(response: &async_imap::types::Fetch) -> Option<Headers> {
    let uid = response.uid?;
    let id = uid.to_string();
    let raw_header = response.header().unwrap_or_default();

    // Parsing uses `mail-parser`, not ENVELOPE: subject lines
    // come as `=?UTF-8?B?…?=` and in charsets that were fashionable before
    // 1998. Getting that right once is worth a library.
    let parsed = MessageParser::default().parse_headers(raw_header);

    let (subject, (from_name, from), sent_at, message_id, in_reply_to, references) = match &parsed {
        Some(header) => (
            header.subject().unwrap_or_default().to_owned(),
            sender(header),
            header.date().map(|date| date.to_timestamp() * 1000),
            header.message_id().map(str::to_owned),
            header
                .in_reply_to()
                .and_then(|list| list.first().map(|value| value.to_string())),
            header
                .references()
                .map(|list| list.iter().map(|value| value.to_string()).collect())
                .unwrap_or_default(),
        ),
        None => (
            String::new(),
            (None, String::new()),
            None,
            None,
            None,
            Vec::new(),
        ),
    };

    let received_at = response.internal_date().map(|date| date.timestamp_millis());
    let auto_submitted = parsed
        .as_ref()
        .and_then(|header| header.headers().get(HeaderName::AutoSubmitted))
        .map(|field| String::from_utf8_lossy(field.raw_value()).into_owned());

    Some(Headers {
        id,
        message_id,
        in_reply_to,
        references,
        subject,
        from_name,
        from,
        to: addresses(parsed.as_ref().and_then(|header| header.to())),
        cc: addresses(parsed.as_ref().and_then(|header| header.cc())),
        // Without a Date header take the server's received date. A
        // message without both does not exist; one without Date does.
        sent_at: sent_at.or(received_at).unwrap_or(0),
        received_at,
        auto_submitted: auto_submitted::keyword(auto_submitted.as_deref()),
        size: response.size.unwrap_or(0),
        flags: response.flags().map(|flag| from_imap_flag(&flag)).collect(),
    })
}

/// Hands over one mail. By hand instead of `SmtpClient::send`, because the
/// server may take longer for its verdict than for anything before it.
async fn submit(
    client: &mut Outbox,
    raw: &[u8],
    sender: &str,
    recipients: &[String],
) -> mail_send::Result<()> {
    let parameters = mail_send::smtp::message::Parameters::new();
    client.mail_from(sender, &parameters).await?;
    for recipient in recipients {
        client.rcpt_to(recipient, &parameters).await?;
    }
    client.cmd(b"DATA\r\n").await?.assert_code(354)?;
    client.write_message(raw).await?;
    client.stream.set_limit(Some(VERDICT));
    client.read().await?.assert_positive_completion()
}

fn convert_smtp_error(error: mail_send::Error) -> ProtocolError {
    use mail_send::Error;
    match error {
        Error::Io(inner) => ProtocolError::Unreachable(inner.to_string()),
        Error::AuthenticationFailed(inner) => ProtocolError::LoginRejected(inner.to_string()),
        Error::UnexpectedReply(response) => ProtocolError::Unexpected(format!("{response:?}")),
        other_value => ProtocolError::Unreachable(other_value.to_string()),
    }
}

/// A piece of a search command: text that stands in the line as is, or a
/// literal (RFC 3501 §4.3) whose bytes may only follow after the server's
/// continuation request.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SearchPart {
    Text(String),
    Literal(String),
}

/// At most this many words go to the server — as with the local search.
const MAX_SEARCH_TERMS: usize = 8;

/// The search keys for `UID SEARCH`: one `TEXT` per word (header and text of the
/// message, substring), all must match.
///
/// The words stay as typed — no folding, no
/// lowercasing: the server compares itself (mostly case-insensitively,
/// but only for ASCII). Pure ASCII goes as a quoted string;
/// everything else as a literal, because a quoted string
/// may only carry 7-bit characters. Then
/// `CHARSET UTF-8` goes in front — and only then, because some servers
/// reject the addition where it would not be needed.
fn search_parts(query: &str) -> Vec<SearchPart> {
    let mut words: Vec<String> = Vec::new();
    for word in query.split_whitespace() {
        let word: String = word.chars().filter(|ch| !ch.is_control()).collect();
        if word.is_empty() || words.contains(&word) {
            continue;
        }
        words.push(word);
        if words.len() == MAX_SEARCH_TERMS {
            break;
        }
    }
    if words.is_empty() {
        return Vec::new();
    }

    let mut parts = Vec::new();
    let mut line = String::new();
    if words.iter().any(|word| !word.is_ascii()) {
        line.push_str("CHARSET UTF-8 ");
    }
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            line.push(' ');
        }
        line.push_str("TEXT ");
        if word.is_ascii() {
            line.push('"');
            for ch in word.chars() {
                if matches!(ch, '"' | '\\') {
                    line.push('\\');
                }
                line.push(ch);
            }
            line.push('"');
        } else {
            parts.push(SearchPart::Text(std::mem::take(&mut line)));
            parts.push(SearchPart::Literal(word.clone()));
        }
    }
    if !line.is_empty() {
        parts.push(SearchPart::Text(line));
    }
    parts
}

/// The lines as they go over the wire: every line except the
/// last ends with the length `{n}` of the literal that starts the next
/// line.
fn search_lines(parts: &[SearchPart]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::from("UID SEARCH ");
    for part in parts {
        match part {
            SearchPart::Text(text) => line.push_str(text),
            SearchPart::Literal(word) => {
                line.push_str(&format!("{{{}}}", word.len()));
                lines.push(std::mem::take(&mut line));
                line.push_str(word);
            }
        }
    }
    lines.push(line);
    lines
}

/// `UID SEARCH` with literals, driven by hand: async-imap sends a
/// command as one line and knows no literals in it. After every line
/// that ends with `{n}`, the client waits for the continuation request `+` — without
/// the LITERAL+ extension it must not send the bytes before that.
///
/// Outer: a connection error; inner: `Err(reason)` when the server rejected
/// the command (`NO`/`BAD`, e.g. `BADCHARSET`). Afterwards the
/// connection is clean: reading goes up to its own completion line.
async fn search_uids(
    session: &mut ServerSession,
    parts: &[SearchPart],
) -> Result<std::result::Result<Vec<u32>, String>> {
    use async_imap::imap_proto::{MailboxDatum, Response, Status};

    let lines = search_lines(parts);
    let mut lines = lines.iter();
    let first_entry = lines.next().expect("at least one line");
    let cursor = session
        .run_command(first_entry)
        .await
        .map_err(convert_error)?;
    let mut uids = Vec::new();

    for line in lines {
        // Wait for the continuation request. The completion line may come
        // instead: then the server refused before it wanted to see the
        // literal.
        loop {
            let response = session
                .read_response()
                .await
                .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
                .ok_or_else(connection_lost)?;
            match response.parsed() {
                Response::Continue(_) => break,
                Response::Done {
                    tag,
                    status,
                    outcome,
                } if *tag == cursor => {
                    let reason = outcome
                        .information
                        .as_deref()
                        .unwrap_or_default()
                        .to_owned();
                    return Ok(Err(match status {
                        Status::Ok => mail_texts::proto_literal_not_accepted().to_owned(),
                        _ => reason,
                    }));
                }
                _ => {}
            }
        }
        session
            .run_command_untagged(line)
            .await
            .map_err(convert_error)?;
    }

    loop {
        let response = session
            .read_response()
            .await
            .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
            .ok_or_else(connection_lost)?;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Search(found)) => uids.extend(found),
            Response::Done {
                tag,
                status,
                outcome,
            } if *tag == cursor => {
                return Ok(match status {
                    Status::Ok => Ok(uids),
                    _ => Err(outcome
                        .information
                        .as_deref()
                        .unwrap_or_default()
                        .to_owned()),
                });
            }
            // EXISTS, FLAGS and other things the server reports on the side.
            _ => {}
        }
    }
}

/// See `backfill`, on an open session.
async fn fetch_missing(
    session: &mut ServerSession,
    path: &str,
    known: &HashSet<String>,
    refetch: &HashSet<String>,
    count: u32,
) -> Result<Backfill> {
    let newest = known.iter().filter_map(|id| id.parse::<u32>().ok()).max();
    let mailbox = session.examine(path).await.map_err(convert_error)?;
    let uidvalidity = mailbox.uid_validity;
    let mut uids: Vec<u32> = Vec::new();
    let mut until = newest.unwrap_or(0);
    let mut width = known.len() as u32 + 2 * count;
    let (mut missing, mut complete) = (Vec::new(), true);
    while until > 0 {
        let start_at = until.saturating_sub(width).max(1);
        let mut window = find_uids(session, &format!("UID {start_at}:{until}")).await?;
        window.sort_unstable_by(|left, right| right.cmp(left));
        uids.extend(window);
        (missing, complete) = missing_ids(uids.iter().map(u32::to_string), known, refetch, count);
        if !complete {
            break;
        }
        until = start_at - 1;
        width = width.saturating_mul(2);
    }

    let mut fetch: Vec<u32> = missing.iter().filter_map(|uid| uid.parse().ok()).collect();
    fetch.sort_unstable();
    let mut headers = match fetch.as_slice() {
        [] => Vec::new(),
        uids => fetch_headers(session, uids).await?,
    };
    // A rejected FETCH looks like an empty one.
    if headers.is_empty() && !fetch.is_empty() {
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_headers_withheld().to_owned(),
        ));
    }
    complete &= headers.len() == fetch.len();
    headers.sort_by_key(|line| std::cmp::Reverse(line.id.parse::<u32>().unwrap_or(0)));
    Ok(Backfill {
        headers,
        complete,
        uidvalidity,
    })
}

/// `uids` ascending; `start_at`: the previous cursor, it never goes back.
fn id_list(uids: &[u32], uidvalidity: Option<u32>, start_at: u32) -> IdList {
    let after_last = uids.last().map_or(start_at, |uid| uid.saturating_add(1));
    IdList {
        ids: uids.iter().map(u32::to_string).collect(),
        uidvalidity,
        cursor: Some(after_last.max(start_at).to_string()),
    }
}

fn to_uid(id: &str) -> Result<u32> {
    id.parse()
        .map_err(|_| ProtocolError::Unexpected(mail_texts::proto_not_a_uid(id)))
}

/// The server has just counted mails in this folder and now names none.
/// Whoever believed that would clear the folder on the device.
fn not_suddenly_empty(exists: Option<u32>, uids: &[u32]) -> Result<()> {
    if uids.is_empty() && exists.is_some_and(|count| count > 0) {
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_messages_withheld().to_owned(),
        ));
    }
    Ok(())
}

/// Adds to `headers` those of `wanted` that are missing there although the
/// server has them.
///
/// async-imap does not tell a rejected FETCH from an empty one (Stalwart:
/// "[LIMIT] Too many requests"), and GreenMail may name a UID in UIDNEXT
/// before the message can be fetched. Costs nothing if none is missing, and
/// one small SEARCH if some were deleted.
///
/// An error if the server rejects. A single message it accepts the question
/// for but never answers must not stop the folder: it is left out.
async fn complete_headers(
    session: &mut ServerSession,
    wanted: &[u32],
    headers: &mut Vec<Headers>,
) -> Result<()> {
    let mut withheld = still_missing(session, wanted, headers).await?;
    if withheld.is_empty() {
        return Ok(());
    }
    tracing::debug!(count = withheld.len(), "FETCH left messages out, once more");
    let again = fetch_headers(session, &withheld).await?;
    headers.extend(again.into_iter().filter(|line| {
        line.id
            .parse()
            .is_ok_and(|uid: u32| withheld.binary_search(&uid).is_ok())
    }));
    withheld = still_missing(session, &withheld, headers).await?;
    if withheld.is_empty() {
        return Ok(());
    }
    if !fetch_accepted(session, &withheld).await? {
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_messages_withheld().to_owned(),
        ));
    }
    tracing::warn!(uids = ?withheld, "the server lists messages it does not hand out");
    Ok(())
}

/// Those of `wanted` that are not in `headers`, but in the open folder.
async fn still_missing(
    session: &mut ServerSession,
    wanted: &[u32],
    headers: &[Headers],
) -> Result<Vec<u32>> {
    let here: HashSet<&str> = headers.iter().map(|line| line.id.as_str()).collect();
    let mut missing: Vec<u32> = wanted
        .iter()
        .copied()
        .filter(|uid| !here.contains(uid.to_string().as_str()))
        .collect();
    missing.sort_unstable();
    let gone: HashSet<u32> = no_longer_there(session, &missing)
        .await?
        .into_iter()
        .collect();
    missing.retain(|uid| !gone.contains(uid));
    Ok(missing)
}

/// Whether the server answers a FETCH on these UIDs with OK.
async fn fetch_accepted(session: &mut ServerSession, uids: &[u32]) -> Result<bool> {
    use async_imap::imap_proto::{Response, Status};

    for set in uid_sets(uids) {
        let tag = session
            .run_command(format!("UID FETCH {set} (UID)"))
            .await
            .map_err(convert_error)?;
        loop {
            let response = session
                .read_response()
                .await
                .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
                .ok_or_else(connection_lost)?;
            match response.parsed() {
                Response::Done {
                    tag: done, status, ..
                } if *done == tag => {
                    if *status != Status::Ok {
                        return Ok(false);
                    }
                    break;
                }
                _ => {}
            }
        }
    }
    Ok(true)
}

/// A FETCH brought nothing. With async-imap a rejected one looks exactly like
/// one on deleted messages; the search knows the difference.
async fn not_rejected(session: &mut ServerSession, uids: &[u32]) -> Result<()> {
    for set in uid_sets(uids) {
        if !find_uids(session, &format!("UID {set}")).await?.is_empty() {
            return Err(ProtocolError::Unexpected(
                mail_texts::proto_messages_withheld().to_owned(),
            ));
        }
    }
    Ok(())
}

/// `UID SEARCH` with fixed keys. `uid_search` from async-imap returns an
/// empty set for a `NO` — "the folder is empty" instead of "the
/// server does not feel like it right now".
async fn find_uids(session: &mut ServerSession, key: &str) -> Result<Vec<u32>> {
    search_uids(session, &[SearchPart::Text(key.to_owned())])
        .await?
        .map_err(|reason| ProtocolError::Unexpected(mail_texts::proto_search_rejected(reason)))
}

/// `STATUS (UNSEEN)` for every folder, sent in one go: with twenty folders
/// one after the other would be twenty round trips. In groups, so that
/// neither side waits for the other to empty its buffer.
///
/// A folder that is refused (deleted in the meantime, no right to look) is
/// missing from the answer, the others count.
async fn count_unread(
    session: &mut ServerSession,
    paths: &[String],
) -> Result<HashMap<String, u32>> {
    use async_imap::imap_proto::{MailboxDatum, Response, StatusAttribute};

    let mut unread = HashMap::new();
    for group in paths.chunks(50) {
        let mut last = None;
        for path in group {
            // As the server named it in LIST. A line break would end the
            // command; no folder is called that.
            if path.contains(['\r', '\n']) {
                continue;
            }
            let quoted = path.replace('\\', "\\\\").replace('"', "\\\"");
            let command = format!("STATUS \"{quoted}\" (UNSEEN)");
            last = Some(session.run_command(command).await.map_err(convert_error)?);
        }
        while let Some(expected) = &last {
            let response = session
                .read_response()
                .await
                .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
                .ok_or_else(connection_lost)?;
            match response.parsed() {
                Response::MailboxData(MailboxDatum::Status { mailbox, status }) => {
                    for attribute in status {
                        if let StatusAttribute::Unseen(count) = attribute {
                            unread.insert(mailbox.to_string(), *count);
                        }
                    }
                }
                // The server answers in the order of the commands.
                Response::Done { tag, .. } if tag == expected => break,
                _ => {}
            }
        }
    }
    Ok(unread)
}

/// UIDs with their complete flags.
type UidFlags = Vec<(u32, Vec<Flag>)>;

/// The flags of these UIDs. Deleted ones are missing from the answer — and
/// all of them if the server rejects the command.
async fn fetch_flags(session: &mut ServerSession, uids: &[u32]) -> Result<UidFlags> {
    let mut flags = Vec::new();
    for set in uid_sets(uids) {
        let mut stream = session
            .uid_fetch(set, "(UID FLAGS)")
            .await
            .map_err(convert_error)?;
        while let Some(response) = stream.next().await {
            let response = response.map_err(convert_error)?;
            if let Some(uid) = response.uid {
                flags.push((
                    uid,
                    response.flags().map(|flag| from_imap_flag(&flag)).collect(),
                ));
            }
        }
    }
    Ok(flags)
}

/// Which of these UIDs the open folder no longer has.
async fn no_longer_there(session: &mut ServerSession, uids: &[u32]) -> Result<Vec<u32>> {
    let mut present: HashSet<u32> = HashSet::new();
    for set in uid_sets(uids) {
        present.extend(find_uids(session, &format!("UID {set}")).await?);
    }
    Ok(uids
        .iter()
        .copied()
        .filter(|uid| !present.contains(uid))
        .collect())
}

/// What the server's change log names.
#[derive(Default)]
struct LoggedChanges {
    flags: UidFlags,
    /// The deleted UIDs, possibly with others the folder never had.
    /// `None`: the log does not name deletions (CONDSTORE without QRESYNC).
    vanished: Option<Vec<std::ops::RangeInclusive<u32>>>,
}

/// What the change log of the open folder says about the range of these UIDs
/// (sorted ascending) since `modseq`. `None`: the server keeps none, or it
/// rejects the question; then everything has to be compared.
///
/// Driven by hand: async-imap neither hands out VANISHED nor tells a rejected
/// FETCH from one without changes, and that would lose them for good, because
/// the next question starts at the new HIGHESTMODSEQ.
async fn changed_since(
    session: &mut ServerSession,
    uids: &[u32],
    modseq: u64,
) -> Result<Option<LoggedChanges>> {
    use async_imap::imap_proto::{AttributeValue, Response, Status};

    let (Some(first), Some(last)) = (uids.first(), uids.last()) else {
        return Ok(None);
    };
    let (modifier, mut vanished) = match session.get_ref().change_log {
        ChangeLog::None => return Ok(None),
        ChangeLog::Flags => ("", None),
        ChangeLog::FlagsAndDeletions => (" VANISHED", Some(Vec::new())),
    };
    let tag = session
        .run_command(format!(
            "UID FETCH {first}:{last} (UID FLAGS) (CHANGEDSINCE {modseq}{modifier})"
        ))
        .await
        .map_err(convert_error)?;
    let mut flags = Vec::new();
    loop {
        let response = session
            .read_response()
            .await
            .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
            .ok_or_else(connection_lost)?;
        match response.parsed() {
            Response::Fetch(_, attributes) => {
                let mut uid = None;
                let mut list = None;
                for attribute in attributes {
                    match attribute {
                        AttributeValue::Uid(value) => uid = Some(*value),
                        AttributeValue::Flags(words) => {
                            list = Some(
                                words
                                    .iter()
                                    .map(|word| from_imap_flag(&word.to_string().into()))
                                    .collect(),
                            );
                        }
                        _ => {}
                    }
                }
                flags.extend(uid.zip(list));
            }
            Response::Vanished { uids, .. } => {
                if let Some(vanished) = &mut vanished {
                    vanished.extend(uids.iter().cloned());
                }
            }
            Response::Done {
                tag: done, status, ..
            } if *done == tag => {
                if *status == Status::Ok {
                    return Ok(Some(LoggedChanges { flags, vanished }));
                }
                tracing::debug!("CHANGEDSINCE rejected, comparing all flags");
                return Ok(None);
            }
            _ => {}
        }
    }
}

/// This many of the newest messages does `compare_locally` look at,
/// `LOCAL_COMPARE_PAGE` per fetch. More costs a few hundred kilobytes and seconds
/// per lookup. What we look for has almost always only just been stored: a draft,
/// a copy in "Sent".
const MAX_LOCAL_COMPARE: u32 = 5_000;
const LOCAL_COMPARE_PAGE: u32 = 500;

/// The UIDs of the messages in the open folder whose Message-ID is exactly
/// `message_id`, searched among the newest `MAX_LOCAL_COMPARE`.
/// Only that one header is fetched, from the newest page downwards.
///
/// Exactly means: the same id, not a part of it. The second value
/// says whether the whole folder was looked through. If the message lies further
/// back, the list is empty and that value `false`: unclear, never "a different one".
async fn compare_locally(
    session: &mut ServerSession,
    count: u32,
    message_id: &str,
) -> Result<(Vec<u32>, bool)> {
    let lower_bound = count.saturating_sub(MAX_LOCAL_COMPARE).saturating_add(1);
    let mut matches_found = Vec::new();
    let mut end = count;
    while end >= lower_bound && end > 0 {
        let start = end.saturating_sub(LOCAL_COMPARE_PAGE - 1).max(lower_bound);
        let stream = session
            .fetch(format!("{start}:{end}"), MESSAGE_ID_FETCH)
            .await
            .map_err(convert_error)?;
        matches_found.extend(with_message_id(stream, message_id).await?);
        end = start - 1;
    }
    Ok((matches_found, lower_bound <= 1))
}

const MESSAGE_ID_FETCH: &str = "(UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])";

/// Of the UIDs in `set`, those whose Message-ID is exactly `message_id`.
async fn exact_matches(
    session: &mut ServerSession,
    set: String,
    message_id: &str,
) -> Result<Vec<u32>> {
    let stream = session
        .uid_fetch(set, MESSAGE_ID_FETCH)
        .await
        .map_err(convert_error)?;
    with_message_id(stream, message_id).await
}

/// The UIDs of the responses to `MESSAGE_ID_FETCH` whose Message-ID is exactly
/// `message_id` (searched with or without angle brackets).
async fn with_message_id(
    stream: impl futures::Stream<Item = async_imap::error::Result<async_imap::types::Fetch>>,
    message_id: &str,
) -> Result<Vec<u32>> {
    let wanted = message_id.trim_start_matches('<').trim_end_matches('>');
    let mut stream = std::pin::pin!(stream);
    let mut matches_found = Vec::new();
    while let Some(response) = stream.next().await {
        let response = response.map_err(convert_error)?;
        let Some(uid) = response.uid else { continue };
        let same = MessageParser::default()
            .parse_headers(response.header().unwrap_or_default())
            .is_some_and(|header| header.message_id() == Some(wanted));
        if same {
            matches_found.push(uid);
        }
    }
    Ok(matches_found)
}

/// The headers of given UIDs of the open folder.
async fn fetch_headers(session: &mut ServerSession, uids: &[u32]) -> Result<Vec<Headers>> {
    let set = uids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let mut stream = session
        .uid_fetch(
            set,
            format!("(UID FLAGS INTERNALDATE RFC822.SIZE {HEADER_FIELDS})"),
        )
        .await
        .map_err(convert_error)?;
    let mut headers = Vec::new();
    while let Some(response) = stream.next().await {
        let response = response.map_err(convert_error)?;
        if let Some(line) = from_fetch_response(&response) {
            headers.push(line);
        }
    }
    Ok(headers)
}

/// See `has_attachments`, on an open session. `unreadable`: the error is
/// a response that imap-proto does not understand.
async fn read_structures(
    session: &mut ServerSession,
    path: &str,
    uids: &[u32],
    fetched: &mut HashMap<u32, Option<bool>>,
    unreadable: &mut bool,
) -> Result<()> {
    session.examine(path).await.map_err(convert_error)?;
    for set in uid_sets(uids) {
        let mut stream = session
            .uid_fetch(set, "(UID BODYSTRUCTURE)")
            .await
            .map_err(convert_error)?;
        while let Some(response) = stream.next().await {
            let response = match response {
                Ok(response) => response,
                Err(async_imap::error::Error::Io(inner))
                    if inner.to_string().contains("during parsing of") =>
                {
                    *unreadable = true;
                    // Without the wording: it contains the response, i.e. mail.
                    return Err(ProtocolError::Unexpected(
                        mail_texts::proto_bodystructure_unreadable().to_owned(),
                    ));
                }
                Err(error) => return Err(convert_error(error)),
            };
            let Some(uid) = response.uid else { continue };
            // In between the server may report changed flags without
            // the structure: that is not a finding yet.
            let finding = fetched.entry(uid).or_default();
            if let Some(structure) = response.bodystructure() {
                *finding = Some(attachment::in_bodystructure(structure));
            }
        }
    }
    Ok(())
}

/// What the server said, without async-imap's packaging (`code: Some(TryCreate),
/// info: Some("No such folder")`): a person reads this. If there is nothing in
/// it, or it looks different some day, all of it.
fn server_words(text: &str) -> String {
    spoken(text).unwrap_or_else(|| text.to_owned())
}

fn spoken(text: &str) -> Option<String> {
    text.split_once("info: Some(\"")
        .and_then(|(_, rest)| rest.strip_suffix("\")"))
        .map(|words| words.replace("\\\"", "\"").replace("\\\\", "\\"))
        .filter(|words| !words.trim().is_empty())
}

fn convert_error(error: async_imap::error::Error) -> ProtocolError {
    use async_imap::error::Error;
    match error {
        Error::Io(inner) => ProtocolError::Unreachable(inner.to_string()),
        Error::ConnectionLost => {
            ProtocolError::Unreachable(mail_texts::proto_connection_lost().to_owned())
        }
        Error::No(text) | Error::Bad(text) => {
            let text = server_words(&text);
            // RFC 5530: not now, but later. That is no refusal. Stalwart says
            // "[LIMIT] Too many requests, retry in 16 seconds".
            if ["[UNAVAILABLE]", "[INUSE]", "[LIMIT]"]
                .iter()
                .any(|code| text.to_uppercase().contains(code))
            {
                ProtocolError::Unreachable(text)
            } else {
                ProtocolError::Unexpected(text)
            }
        }
        other_value => ProtocolError::Unexpected(other_value.to_string()),
    }
}
