//! How long building a connection may take, and how to begin it anew.
//!
//! Android takes the network away from an app some five seconds after it
//! left the screen. A connection begun then waits for an answer to packets
//! nobody sends, and coming back does not help it: the kernel sends the next
//! SYN on its own schedule, up to a minute later (Bug #2020, measured on
//! 2026-12-25: 45 s in the background, new mail 31 s after the return).
//! Meanwhile the watcher and everybody who needs the session wait with it.

use std::future::Future;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

/// The longest a connection may take until the server has accepted the
/// login. Without a limit TCP gives up after more than two minutes, a server
/// that falls silent during TLS never.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// An attempt younger than this goes on: it was begun with the network that
/// is there now, or its next SYN is only a moment away.
const RESTART_FROM: Duration = Duration::from_secs(2);

/// Lets the platform begin waiting attempts anew.
#[derive(Default)]
pub(crate) struct Restart {
    bell: Notify,
}

impl Restart {
    /// Attempts that have been waiting for a while begin anew.
    pub(crate) fn ring(&self) {
        self.bell.notify_waiters();
    }

    /// Runs `attempt`, and from the start again whenever it rings.
    ///
    /// Only for what may be dropped halfway and sent twice: logging in and
    /// reading, never a command that changes something.
    pub(crate) async fn run<T, F>(&self, attempt: impl Fn() -> F) -> T
    where
        F: Future<Output = T>,
    {
        loop {
            let begun = Instant::now();
            let running = attempt();
            tokio::pin!(running);
            loop {
                tokio::select! {
                    result = &mut running => return result,
                    () = self.bell.notified() => {
                        if begun.elapsed() >= RESTART_FROM {
                            tracing::debug!(waited = ?begun.elapsed(), "connecting anew");
                            break;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[tokio::test]
    async fn only_an_attempt_that_waits_for_a_while_begins_anew() {
        let restart = Restart::default();
        let attempts = AtomicU32::new(0);
        let run = restart.run(|| async {
            // The first one hangs, the second one answers.
            if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                std::future::pending::<()>().await;
            }
        });
        tokio::pin!(run);

        let short = Duration::from_millis(100);
        assert!(tokio::time::timeout(short, &mut run).await.is_err());
        restart.ring();
        assert!(tokio::time::timeout(short, &mut run).await.is_err());
        assert_eq!(attempts.load(Ordering::SeqCst), 1, "too young to restart");

        assert!(tokio::time::timeout(RESTART_FROM, &mut run).await.is_err());
        restart.ring();
        assert!(tokio::time::timeout(short, &mut run).await.is_ok());
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
    }
}
