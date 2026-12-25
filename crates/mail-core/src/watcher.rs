//! New mail without anyone clicking.
//!
//! One watcher per account keeps the inbox fresh and, less often, the other
//! folders. It listens to the server's notifier (IMAP IDLE, JMAP push) and
//! polls on a schedule where no notifier rings. What it finds goes the
//! ordinary way: `Core::sync` writes it into the contents and reports
//! `SyncFinished` to the UI's listener.
//!
//! **The platform starts and stops it.** On the desktop it runs as long as
//! the window is open. iOS and Android do not let an app in the background
//! keep a connection open; there the shell ends the `Watch` when the app
//! goes into the background, and starts it again when it comes back (what
//! arrives meanwhile rings through `push`, where server and platform can).
//! Android lets it keep running as long as
//! notifications are on — until the system cuts the process off from the
//! network (from Android 15 after seconds, `docs/MOBIL.md`). That is why the
//! watcher carries no state that would have to survive being ended: started
//! anew, it syncs once and then listens again.
//!
//! **The intervals.**
//! - Shown folder and — without a notifier — inbox: **60 s.** A minute is
//!   the wait that one still experiences as "right away" for mail. Shorter
//!   would only bring requests without result for a quiet mailbox: since
//!   #11388 a sync without change costs one small request (Stalwart ~20 ms),
//!   but every request wakes the radio and the server.
//! - All other folders synced at least once: **5 min.** New mail only lands
//!   in them through server rules, and minutes are enough for their counters
//!   in the sidebar. It is one request per folder — with twenty folders on a
//!   one-minute interval that would be twenty a minute for almost never
//!   anything.
//! - With a notifier, the inbox, as long as it is not on screen, gets a
//!   safety check every **25 min** instead of the interval — in the same go
//!   in which the IDLE is renewed before the 30 minutes after which a server
//!   may drop it (RFC 2177). If it is on screen, the one-minute interval
//!   stays: the notifier brings new mail in seconds, but not every server
//!   reports in IDLE what another device changes in flags (GreenMail does
//!   not, measured on 2026-12-14).
//!
//! **Sleep.** When the computer sleeps, the notifier's connection often dies
//! silently — it then waits for an IDLE that nobody serves any more. The
//! watcher therefore compares the wall clock with the monotonic clock
//! (which stands still during sleep) every 15 s. If the wall clock jumps,
//! the computer was away: new notifier, sync everything at once. `nudge`
//! does the second part when the platform calls for it (window in front
//! again, app in the foreground).
//!
//! **Waiting for a connection.** Coming back is also when a connection begun
//! in the background may still be hanging (Bug #2020, `connecting` in
//! `mail-proto`). The loop is waiting for it then and reads no commands, so
//! `nudge` lets it begin anew directly, past the loop.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use mail_proto::{Notice, Notifier};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::error::Result;

/// How often what happens. A struct of its own, so that tests can work with
/// milliseconds instead of minutes.
#[derive(Debug, Clone)]
pub(crate) struct Intervals {
    /// Shown folder, and the inbox when no notifier rings.
    pub shown: Duration,
    /// The other synced folders.
    pub others: Duration,
    /// Longest wait of an IDLE, after which it is renewed; also the safety
    /// check on the inbox despite a notifier.
    pub renew: Duration,
    /// How often a jump of the wall clock (sleep) is checked for.
    pub check_awake: Duration,
    /// From this much lead of the wall clock the computer counts as woken up.
    pub jump_from: Duration,
    /// Wait after the first failed attempt to get a notifier; then doubled
    /// up to `backoff_max`.
    pub backoff_start: Duration,
    pub backoff_max: Duration,
    /// A notifier that lived this briefly counts as a failed attempt —
    /// otherwise a server that drops every new connection right away builds
    /// a login loop without a pause.
    pub short_lived: Duration,
    /// Ask for a notifier at all. Off only in tests that check the
    /// interval.
    pub push: bool,
}

impl Default for Intervals {
    fn default() -> Self {
        Self {
            shown: Duration::from_secs(60),
            others: Duration::from_secs(5 * 60),
            renew: Duration::from_secs(25 * 60),
            check_awake: Duration::from_secs(15),
            jump_from: Duration::from_secs(30),
            backoff_start: Duration::from_secs(5),
            backoff_max: Duration::from_secs(5 * 60),
            short_lived: Duration::from_secs(2),
            push: true,
        }
    }
}

enum Command {
    Show(Option<String>),
    Nudge,
    Stop,
}

/// A running watcher. When the last reference to it is dropped, it ends —
/// a forgotten watch keeps no connection open.
#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Watch {
    commands: mpsc::UnboundedSender<Command>,
    post_office: Arc<dyn PostOffice>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl Watch {
    /// Which folder is on screen right now. It is polled on the short
    /// interval, even if it is not the inbox. `None`: none.
    pub fn show_folder(&self, folder_id: Option<String>) {
        let _ = self.commands.send(Command::Show(folder_id));
    }

    /// Sync now instead of waiting for the interval — when the window is in
    /// front again or the app comes into the foreground. A connection that has
    /// been hanging since the background is begun anew.
    pub fn nudge(&self) {
        self.post_office.restart_connecting();
        let _ = self.commands.send(Command::Nudge);
    }

    /// End and close the notifier's connection. On mobile, before the app
    /// goes into the background. After that the watch does nothing more.
    pub fn stop(&self) {
        let _ = self.commands.send(Command::Stop);
    }
}

/// What the watcher needs from the core. A trait of its own, so that the
/// scheduling rules can be tested without a server and without minutes.
#[async_trait]
pub(crate) trait PostOffice: Send + Sync {
    /// Does the core still exist? If not, the watcher ends.
    fn is_alive(&self) -> bool;
    /// Whoever is waiting for a connection to the server begins it anew.
    fn restart_connecting(&self);
    /// Id and server path of the inbox.
    async fn inbox(&self) -> Result<(String, String)>;
    async fn notifier(&self, path: &str) -> Result<Option<Box<dyn Notifier>>>;
    async fn sync(&self, folder_id: &str) -> Result<()>;
    fn synced_folders(&self) -> Result<Vec<String>>;
    /// Fetch the unread numbers of all folders, also of those never synced.
    async fn refresh_unread(&self) -> Result<()>;
}

pub(crate) fn start(post_office: Arc<dyn PostOffice>, intervals: Intervals) -> Watch {
    let (commands, recipients) = mpsc::unbounded_channel();
    tokio::spawn(run_loop(post_office.clone(), intervals, recipients));
    Watch {
        commands,
        post_office,
    }
}

/// Notices whether the computer has slept: during sleep the monotonic clock
/// stands still, the wall clock keeps running.
struct Clock {
    wall: SystemTime,
    monotonic: Instant,
}

impl Clock {
    fn new() -> Self {
        Self {
            wall: SystemTime::now(),
            monotonic: Instant::now(),
        }
    }

    fn woke_up(&mut self, since: Duration) -> bool {
        let (wall, monotonic) = (SystemTime::now(), Instant::now());
        let jump = sleep_jump(
            wall.duration_since(self.wall).unwrap_or_default(),
            monotonic.duration_since(self.monotonic),
            since,
        );
        self.wall = wall;
        self.monotonic = monotonic;
        jump
    }
}

/// Whether the wall clock has run ahead of the monotonic one by more than
/// `since`. A wall clock that jumps back (time sync) is not sleep.
fn sleep_jump(wall: Duration, monotonic: Duration, since: Duration) -> bool {
    wall > monotonic + since
}

struct WatcherState {
    intervals: Intervals,
    inbox: Option<(String, String)>,
    inbox_attempt: Instant,
    shown: Option<String>,
    push_possible: bool,
    notifier_attempt: Instant,
    failed_attempts: u32,
    inbox_due: Instant,
    shown_due: Instant,
    others_due: Instant,
}

enum Outcome {
    Notifier(mail_proto::Result<Notice>),
    WokeUp,
    Retry,
    End,
}

impl WatcherState {
    fn new(intervals: Intervals) -> Self {
        let now = Instant::now();
        Self {
            inbox: None,
            inbox_attempt: now,
            shown: None,
            push_possible: intervals.push,
            notifier_attempt: now,
            failed_attempts: 0,
            // Everything once at startup: since the last run something may
            // have arrived anywhere.
            inbox_due: now,
            shown_due: now + intervals.shown,
            others_due: now,
            intervals,
        }
    }

    fn backoff(&self) -> Duration {
        match self.failed_attempts {
            0 => Duration::ZERO,
            n => self
                .intervals
                .backoff_start
                .saturating_mul(1 << (n - 1).min(16))
                .min(self.intervals.backoff_max),
        }
    }

    fn all_due(&mut self) {
        let now = Instant::now();
        self.inbox_due = now;
        self.shown_due = now;
        self.others_due = now;
    }

    fn inbox_id(&self) -> Option<&str> {
        self.inbox.as_ref().map(|(id, _)| id.as_str())
    }

    /// The shown folder, if it is not the inbox.
    fn shown_own(&self) -> Option<&str> {
        self.shown
            .as_deref()
            .filter(|shown| Some(*shown) != self.inbox_id())
    }

    /// With a notifier the inbox needs no interval — unless it is on screen.
    /// Not every server reports in IDLE what another device changes in flags
    /// (GreenMail for one does not, measured on 2026-12-14); the "seen" from
    /// the phone should still arrive in the open list within a minute.
    fn inbox_interval(&self, has_notifier: bool) -> Duration {
        let shown = self.shown.is_some() && self.shown.as_deref() == self.inbox_id();
        if has_notifier && !shown {
            self.intervals.renew
        } else {
            self.intervals.shown
        }
    }

    fn wants_notifier(&self, has_notifier: bool) -> bool {
        !has_notifier && self.push_possible && self.inbox.is_some()
    }

    fn next_deadline(&self, has_notifier: bool) -> Instant {
        let mut deadline = Instant::now() + self.intervals.check_awake;
        if self.inbox.is_some() {
            deadline = deadline.min(self.inbox_due).min(self.others_due);
        } else {
            deadline = deadline.min(self.inbox_attempt);
        }
        if self.shown_own().is_some() {
            deadline = deadline.min(self.shown_due);
        }
        if self.wants_notifier(has_notifier) {
            deadline = deadline.min(self.notifier_attempt);
        }
        deadline
    }

    async fn sync_due(&mut self, post_office: &dyn PostOffice, has_notifier: bool) {
        let Some(inbox) = self.inbox_id().map(str::to_owned) else {
            return;
        };
        let now = Instant::now();
        if now >= self.inbox_due {
            sync(post_office, &inbox).await;
            self.inbox_due = Instant::now() + self.inbox_interval(has_notifier);
        }
        if let Some(shown) = self.shown_own().map(str::to_owned)
            && now >= self.shown_due
        {
            sync(post_office, &shown).await;
            self.shown_due = Instant::now() + self.intervals.shown;
        }
        if now >= self.others_due {
            let shown = self.shown.clone();
            match post_office.synced_folders() {
                Ok(folder) => {
                    for folder_id in folder {
                        if folder_id != inbox && Some(&folder_id) != shown.as_ref() {
                            sync(post_office, &folder_id).await;
                        }
                    }
                }
                Err(error) => tracing::debug!(%error, "folder list for the interval missing"),
            }
            if let Err(error) = post_office.refresh_unread().await {
                tracing::debug!(%error, "unread numbers not refreshed");
            }
            self.others_due = Instant::now() + self.intervals.others;
        }
    }
}

/// An error here is not one for the user: offline or a server hiccup, the
/// next interval tries again.
async fn sync(post_office: &dyn PostOffice, folder_id: &str) {
    if let Err(error) = post_office.sync(folder_id).await {
        tracing::debug!(%folder_id, %error, "background sync failed");
    }
}

async fn run_loop(
    post_office: Arc<dyn PostOffice>,
    intervals: Intervals,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    let mut state = WatcherState::new(intervals);
    let mut clock = Clock::new();
    let mut notifier: Option<Box<dyn Notifier>> = None;
    let mut notifier_since = Instant::now();

    loop {
        if !post_office.is_alive() {
            return;
        }
        let now = Instant::now();

        if state.inbox.is_none() && now >= state.inbox_attempt {
            match post_office.inbox().await {
                Ok(inbox) => {
                    state.inbox = Some(inbox);
                    state.failed_attempts = 0;
                }
                Err(error) => {
                    state.failed_attempts += 1;
                    tracing::debug!(%error, "inbox not determined");
                    state.inbox_attempt =
                        Instant::now() + state.backoff().max(state.intervals.backoff_start);
                }
            }
        }

        if state.wants_notifier(notifier.is_some())
            && Instant::now() >= state.notifier_attempt
            && let Some((_, path)) = state.inbox.clone()
        {
            match post_office.notifier(&path).await {
                Ok(Some(new)) => {
                    notifier = Some(new);
                    notifier_since = Instant::now();
                    // What came during the time without a notifier, nobody
                    // reported.
                    state.inbox_due = Instant::now();
                }
                Ok(None) => state.push_possible = false,
                Err(error) => {
                    state.failed_attempts += 1;
                    let pause = state.backoff();
                    tracing::debug!(%error, ?pause, "no notifier — polling until then");
                    state.notifier_attempt = Instant::now() + pause;
                }
            }
        }

        let has_notifier = notifier.is_some();
        state.sync_due(&*post_office, has_notifier).await;

        let outgoing = {
            let renew = state.intervals.renew;
            let wait = async {
                match notifier.as_mut() {
                    Some(notifier) => notifier.wait(renew).await,
                    None => std::future::pending().await,
                }
            };
            tokio::pin!(wait);
            loop {
                let deadline = state.next_deadline(has_notifier);
                tokio::select! {
                    result = &mut wait => break Outcome::Notifier(result),
                    command = commands.recv() => match command {
                        None | Some(Command::Stop) => break Outcome::End,
                        Some(Command::Show(folder)) => {
                            state.shown = folder;
                            // The UI syncs the folder change itself; the
                            // interval starts after that.
                            let interval = Instant::now() + state.intervals.shown;
                            state.shown_due = interval;
                            state.inbox_due = state.inbox_due.min(
                                Instant::now() + state.inbox_interval(has_notifier),
                            );
                        }
                        Some(Command::Nudge) => {
                            state.inbox_due = Instant::now();
                            state.shown_due = Instant::now();
                            // The pauses belong to the network of before.
                            state.failed_attempts = 0;
                            state.notifier_attempt = Instant::now();
                            state.inbox_attempt = Instant::now();
                            state.sync_due(&*post_office, has_notifier).await;
                        }
                    },
                    _ = tokio::time::sleep_until(deadline) => {
                        if clock.woke_up(state.intervals.jump_from) {
                            break Outcome::WokeUp;
                        }
                        if !post_office.is_alive() {
                            break Outcome::End;
                        }
                        let now = Instant::now();
                        if (state.inbox.is_none() && now >= state.inbox_attempt)
                            || (state.wants_notifier(has_notifier) && now >= state.notifier_attempt)
                        {
                            break Outcome::Retry;
                        }
                        state.sync_due(&*post_office, has_notifier).await;
                    }
                }
            }
        };

        match outgoing {
            Outcome::End => return,
            Outcome::Notifier(Ok(Notice::Changed)) => {
                // The inbox at once. The shown folder too: with JMAP the
                // notifier covers the whole account, and a mail that another
                // device moved into this folder should not be missing for a
                // minute.
                state.inbox_due = Instant::now();
                state.shown_due = Instant::now();
                state.failed_attempts = 0;
            }
            Outcome::Notifier(Ok(Notice::Quiet)) => state.failed_attempts = 0,
            Outcome::Notifier(Err(error)) => {
                notifier = None;
                if notifier_since.elapsed() < state.intervals.short_lived {
                    state.failed_attempts += 1;
                } else {
                    state.failed_attempts = 0;
                }
                let pause = state.backoff();
                tracing::info!(%error, ?pause, "notifier lost — reconnecting");
                state.notifier_attempt = Instant::now() + pause;
                // Without a notifier the interval applies again, not the long
                // timeout that applied with a notifier.
                state.inbox_due = state.inbox_due.min(Instant::now() + state.intervals.shown);
            }
            Outcome::WokeUp => {
                tracing::info!("computer was asleep — reconnecting and syncing");
                notifier = None;
                state.failed_attempts = 0;
                state.notifier_attempt = Instant::now();
                state.all_due();
            }
            Outcome::Retry => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    /// A notifier whose ringing the test triggers. `None` in the channel
    /// means: connection gone.
    struct TestNotifier {
        rings: mpsc::UnboundedReceiver<Option<()>>,
    }

    #[async_trait]
    impl Notifier for TestNotifier {
        async fn wait(&mut self, at_most: Duration) -> mail_proto::Result<Notice> {
            match tokio::time::timeout(at_most, self.rings.recv()).await {
                Err(_) => Ok(Notice::Quiet),
                Ok(Some(Some(()))) => Ok(Notice::Changed),
                Ok(_) => Err(mail_proto::ProtocolError::Unreachable("weg".into())),
            }
        }
    }

    #[derive(Default)]
    struct TestOffice {
        synced: Mutex<Vec<String>>,
        unread_refreshed: AtomicU32,
        notify: AtomicU32,
        /// The test puts the sender of the next notifier here.
        rings: Mutex<Option<mpsc::UnboundedSender<Option<()>>>>,
        supports_push: AtomicBool,
        notifier_fails: AtomicBool,
        /// The next notifier hangs until `restart_connecting`.
        notifier_hangs: AtomicBool,
        restarts: tokio::sync::Notify,
    }

    #[async_trait]
    impl PostOffice for TestOffice {
        fn is_alive(&self) -> bool {
            true
        }
        fn restart_connecting(&self) {
            self.restarts.notify_waiters();
        }
        async fn inbox(&self) -> Result<(String, String)> {
            Ok(("k/INBOX".into(), "INBOX".into()))
        }
        async fn notifier(&self, _path: &str) -> Result<Option<Box<dyn Notifier>>> {
            if !self.supports_push.load(Ordering::SeqCst) {
                return Ok(None);
            }
            self.notify.fetch_add(1, Ordering::SeqCst);
            if self.notifier_hangs.load(Ordering::SeqCst) {
                self.restarts.notified().await;
            }
            if self.notifier_fails.load(Ordering::SeqCst) {
                return Err(crate::CoreError::Unreachable {
                    reason: "aus".into(),
                });
            }
            let (sender, rings) = mpsc::unbounded_channel();
            *self.rings.lock().unwrap() = Some(sender);
            Ok(Some(Box::new(TestNotifier { rings })))
        }
        async fn sync(&self, folder_id: &str) -> Result<()> {
            self.synced.lock().unwrap().push(folder_id.to_owned());
            Ok(())
        }
        async fn refresh_unread(&self) -> Result<()> {
            self.unread_refreshed.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn synced_folders(&self) -> Result<Vec<String>> {
            Ok(vec![
                "k/INBOX".into(),
                "k/Archiv".into(),
                "k/Gesendet".into(),
            ])
        }
    }

    impl TestOffice {
        fn number(&self, folder: &str) -> usize {
            self.synced
                .lock()
                .unwrap()
                .iter()
                .filter(|o| *o == folder)
                .count()
        }
        fn rings(&self, value: Option<()>) {
            self.rings
                .lock()
                .unwrap()
                .as_ref()
                .expect("notifier is up")
                .send(value)
                .unwrap();
        }
    }

    fn fast() -> Intervals {
        Intervals {
            shown: Duration::from_millis(200),
            others: Duration::from_millis(600),
            renew: Duration::from_secs(60),
            check_awake: Duration::from_millis(50),
            jump_from: Duration::from_secs(30),
            backoff_start: Duration::from_millis(100),
            backoff_max: Duration::from_millis(400),
            short_lived: Duration::from_millis(50),
            push: true,
        }
    }

    async fn wait(ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }

    #[tokio::test]
    async fn without_a_notifier_on_the_tick_and_the_others_less_often() {
        let office = Arc::new(TestOffice::default());
        let watch = start(office.clone(), fast());
        watch.show_folder(Some("k/Archiv".into()));
        wait(1000).await;
        watch.stop();
        let (inbox, archive, sent) = (
            office.number("k/INBOX"),
            office.number("k/Archiv"),
            office.number("k/Gesendet"),
        );
        // Inbox and shown folder about every 200 ms, Gesendet every 600.
        assert!((4..=7).contains(&inbox), "inbox {inbox}");
        assert!((3..=7).contains(&archive), "Archiv {archive}");
        assert!((1..=2).contains(&sent), "Gesendet {sent}");
        // The numbers of all folders in the same round.
        assert_eq!(
            office.unread_refreshed.load(Ordering::SeqCst) as usize,
            sent
        );
        assert_eq!(office.notify.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn with_a_notifier_no_tick_on_the_inbox_but_at_once_when_it_rings() {
        let office = Arc::new(TestOffice::default());
        office.supports_push.store(true, Ordering::SeqCst);
        let watch = start(office.clone(), fast());
        wait(500).await;
        // Once to catch up when the notifier came — then nothing more.
        assert_eq!(
            office.number("k/INBOX"),
            1,
            "{:?}",
            office.synced.lock().unwrap()
        );

        office.rings(Some(()));
        wait(30).await;
        assert_eq!(office.number("k/INBOX"), 2, "right after the ring");
        assert_eq!(office.notify.load(Ordering::SeqCst), 1, "the same notifier");

        // On screen the inbox gets the interval despite the notifier —
        // for flags that the server does not report in IDLE.
        watch.show_folder(Some("k/INBOX".into()));
        wait(500).await;
        assert!(
            (3..=5).contains(&office.number("k/INBOX")),
            "{}",
            office.number("k/INBOX")
        );
        watch.stop();
    }

    #[tokio::test]
    async fn a_lost_notifier_is_replaced_and_catches_up() {
        let office = Arc::new(TestOffice::default());
        office.supports_push.store(true, Ordering::SeqCst);
        let watch = start(office.clone(), fast());
        wait(100).await;
        assert_eq!(office.number("k/INBOX"), 1);

        // Connection gone: new one at once, and the inbox is caught up.
        office.rings(None);
        wait(60).await;
        assert_eq!(office.notify.load(Ordering::SeqCst), 2);
        assert_eq!(office.number("k/INBOX"), 2);

        // The server lets nobody in for a while: interval instead of
        // notifier, with a growing pause between the attempts.
        office.notifier_fails.store(true, Ordering::SeqCst);
        office.rings(None);
        wait(1000).await;
        let attempts = office.notify.load(Ordering::SeqCst) - 2;
        // Pauses 0 (lost notifier), then 100, 200, 400, 400 … ms.
        assert!((3..=5).contains(&attempts), "attempts {attempts}");
        assert!(office.number("k/INBOX") >= 5, "interval keeps running");

        office.notifier_fails.store(false, Ordering::SeqCst);
        wait(500).await;
        let before = office.number("k/INBOX");
        office.rings(Some(()));
        wait(30).await;
        assert_eq!(
            office.number("k/INBOX"),
            before + 1,
            "the new notifier rings"
        );
        watch.stop();
    }

    #[tokio::test]
    async fn nudge_syncs_at_once_and_stop_stops() {
        let office = Arc::new(TestOffice::default());
        let mut intervals = fast();
        intervals.shown = Duration::from_secs(60);
        intervals.others = Duration::from_secs(60);
        let watch = start(office.clone(), intervals);
        wait(50).await;
        let before = office.number("k/INBOX");
        watch.nudge();
        wait(30).await;
        assert_eq!(office.number("k/INBOX"), before + 1);

        drop(watch);
        wait(30).await;
        let after = office.synced.lock().unwrap().len();
        wait(100).await;
        assert_eq!(office.synced.lock().unwrap().len(), after, "stopped");
    }

    /// Bug #2020: the connection dies in the background, the next one hangs —
    /// and coming back has to bring the new mail at once.
    #[tokio::test]
    async fn nudge_frees_a_notifier_that_hangs() {
        let office = Arc::new(TestOffice::default());
        office.supports_push.store(true, Ordering::SeqCst);
        let watch = start(office.clone(), fast());
        wait(100).await;
        office.notifier_hangs.store(true, Ordering::SeqCst);
        office.rings(None);
        wait(500).await;
        assert_eq!(office.notify.load(Ordering::SeqCst), 2, "it is hanging");
        let before = office.number("k/INBOX");

        watch.nudge();
        wait(50).await;
        assert!(office.number("k/INBOX") > before, "nothing synced");
    }

    #[tokio::test]
    async fn nudge_ends_the_pause_before_the_next_notifier() {
        let office = Arc::new(TestOffice::default());
        office.supports_push.store(true, Ordering::SeqCst);
        office.notifier_fails.store(true, Ordering::SeqCst);
        let mut intervals = fast();
        intervals.backoff_start = Duration::from_secs(60);
        intervals.backoff_max = Duration::from_secs(60);
        let watch = start(office.clone(), intervals);
        wait(100).await;
        assert_eq!(office.notify.load(Ordering::SeqCst), 1);

        office.notifier_fails.store(false, Ordering::SeqCst);
        watch.nudge();
        wait(50).await;
        assert_eq!(office.notify.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn sleep_is_a_jump_of_the_wall_clock() {
        let since = Duration::from_secs(30);
        let s = Duration::from_secs;
        assert!(!sleep_jump(s(15), s(15), since));
        assert!(!sleep_jump(s(40), s(15), since), "25 s lead: no sleep");
        assert!(sleep_jump(s(3600), s(15), since));
        assert!(!sleep_jump(s(0), s(15), since), "clock set back");
    }
}
