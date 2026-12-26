//! How long the other side may say nothing before the connection counts as
//! dead.
//!
//! A connection that stands and carries nothing (network change, expired
//! NAT, a server that hangs) ends neither with a FIN nor with an error: TCP
//! has nothing to complain about as long as there is nothing to send.
//! Measured on 2026-12-26 with a relay that falls silent: folder lists,
//! IDLE, downloads and sending were all still waiting after 400 s (#12011).
//!
//! The limit is on **silence**, not on the whole answer. A 20 MB attachment
//! over a slow line takes minutes and is fine as long as bytes arrive.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Sleep};

/// The longest a server may think without sending a single byte. Longer than
/// two JMAP pings (30 s each); Dovecot reports progress on a long search by
/// itself.
pub(crate) const SILENCE: Duration = Duration::from_secs(60);

/// What the server may take to accept a mail after its last byte: it checks
/// for spam and viruses meanwhile. RFC 5321 §4.5.3.2.6 asks for ten minutes,
/// because whoever gives up too early sends the mail twice.
pub(crate) const VERDICT: Duration = Duration::from_secs(10 * 60);

/// The slowest line that still counts as one, in bytes per second.
const SLOWEST: u64 = 16 * 1024;

/// What a write can leave behind in the kernel's send buffer (the usual upper
/// limit under Linux). It counts as written but is still on its way.
const SEND_BUFFER: u64 = 4 * 1024 * 1024;

/// What the slowest line needs for `bytes`.
pub(crate) fn transfer_time(bytes: u64) -> Duration {
    Duration::from_secs(bytes / SLOWEST)
}

/// A stream that reports `TimedOut` when the other side falls silent.
///
/// The clock runs only while somebody waits for the stream, and every byte
/// that gets through starts it anew. A connection nobody uses does not
/// expire.
#[derive(Debug)]
pub(crate) struct SilenceGuard<S> {
    inner: S,
    /// `None`: silence is fine, as during IDLE.
    limit: Option<Duration>,
    /// Runs while a read or write is waiting.
    clock: Option<Pin<Box<Sleep>>>,
    /// Written since something was last read.
    unanswered: u64,
    fell_silent: bool,
}

impl<S> SilenceGuard<S> {
    pub(crate) fn new(inner: S, limit: Duration) -> Self {
        Self {
            inner,
            limit: Some(limit),
            clock: None,
            unanswered: 0,
            fell_silent: false,
        }
    }

    pub(crate) fn set_limit(&mut self, limit: Option<Duration>) {
        self.limit = limit;
        self.clock = None;
    }

    /// Whether the stream was given up because nothing came.
    pub(crate) fn fell_silent(&self) -> bool {
        self.fell_silent
    }

    /// Called when the stream has nothing yet: is it over?
    fn waiting<T>(&mut self, cx: &mut Context<'_>) -> Poll<std::io::Result<T>> {
        let Some(limit) = self.limit else {
            return Poll::Pending;
        };
        let clock = self.clock.get_or_insert_with(|| {
            let allowed = limit + transfer_time(self.unanswered.min(SEND_BUFFER));
            Box::pin(tokio::time::sleep_until(Instant::now() + allowed))
        });
        ready!(clock.as_mut().poll(cx));
        self.fell_silent = true;
        Poll::Ready(Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            mail_texts::proto_no_response(),
        )))
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for SilenceGuard<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let guard = self.get_mut();
        match Pin::new(&mut guard.inner).poll_read(cx, buffer) {
            Poll::Ready(result) => {
                guard.clock = None;
                guard.unanswered = 0;
                Poll::Ready(result)
            }
            Poll::Pending => guard.waiting(cx),
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for SilenceGuard<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let guard = self.get_mut();
        match Pin::new(&mut guard.inner).poll_write(cx, data) {
            Poll::Ready(result) => {
                guard.clock = None;
                if let Ok(written) = &result {
                    guard.unanswered += *written as u64;
                }
                Poll::Ready(result)
            }
            Poll::Pending => guard.waiting(cx),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let guard = self.get_mut();
        match Pin::new(&mut guard.inner).poll_flush(cx) {
            Poll::Ready(result) => {
                guard.clock = None;
                Poll::Ready(result)
            }
            Poll::Pending => guard.waiting(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let guard = self.get_mut();
        match Pin::new(&mut guard.inner).poll_shutdown(cx) {
            Poll::Ready(result) => Poll::Ready(result),
            Poll::Pending => guard.waiting(cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    const LIMIT: Duration = Duration::from_millis(200);

    async fn ends<T>(work: impl Future<Output = T>) -> T {
        tokio::time::timeout(25 * LIMIT, work)
            .await
            .expect("waits without end")
    }

    #[tokio::test]
    async fn silence_ends_a_read_and_a_blocked_write() {
        let (near, _far) = tokio::io::duplex(16);
        let mut stream = SilenceGuard::new(near, LIMIT);
        let error = ends(stream.read_u8()).await.expect_err("nothing came");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(stream.fell_silent());

        let (near, _far) = tokio::io::duplex(16);
        let mut stream = SilenceGuard::new(near, LIMIT);
        let error = ends(stream.write_all(&[0; 64]))
            .await
            .expect_err("nobody reads");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    }

    /// Ten pieces with pauses: together far longer than the limit.
    #[tokio::test]
    async fn a_slow_stream_is_not_silent() {
        let (near, mut far) = tokio::io::duplex(16);
        let mut stream = SilenceGuard::new(near, LIMIT);
        let sender = async {
            for _ in 0..10 {
                tokio::time::sleep(LIMIT / 2).await;
                far.write_all(&[1; 8]).await.expect("written");
            }
        };
        let mut received = [0; 80];
        let both = async { tokio::join!(sender, stream.read_exact(&mut received)) };
        let (_, result) = ends(both).await;
        result.expect("slow, not silent");
    }

    #[tokio::test]
    async fn without_a_limit_silence_is_fine() {
        let (near, _far) = tokio::io::duplex(16);
        let mut stream = SilenceGuard::new(near, LIMIT);
        stream.set_limit(None);
        let read = tokio::time::timeout(3 * LIMIT, stream.read_u8()).await;
        assert!(read.is_err(), "still waiting");
    }
}
