//! Neue Post, ohne dass jemand klickt.
//!
//! Ein Beobachter je Konto hält den Eingang frisch und, seltener, die
//! übrigen Ordner. Er hört auf die Klingel des Servers (IMAP IDLE, JMAP-Push)
//! und fragt im Takt nach, wo keine Klingel läutet. Was er findet, geht den
//! gewöhnlichen Weg: `Kern::abgleichen` schreibt es in den Bestand und meldet
//! `AbgleichFertig` an den Hörer der Oberfläche.
//!
//! **Die Plattform startet und stoppt ihn.** Auf dem Desktop läuft er, solange
//! das Fenster offen ist. iOS und Android lassen eine App im Hintergrund
//! keine Verbindung offen halten; dort beendet die Hülle die `Beobachtung`,
//! wenn die App in den Hintergrund geht, und startet sie beim Zurückkommen
//! neu (Push über APNs/FCM ist ein eigener Auftrag). Android lässt sie
//! weiterlaufen, solange Benachrichtigungen an sind — bis das System dem
//! Prozess das Netz sperrt (ab Android 15 nach Sekunden, `docs/MOBIL.md`). Deshalb trägt der
//! Beobachter keinen Zustand, der ein Beenden überdauern müsste: Neu
//! gestartet, gleicht er einmal ab und hört dann wieder zu.
//!
//! **Die Takte.**
//! - Gezeigter Ordner und — ohne Klingel — Eingang: **60 s.** Eine Minute ist
//!   die Wartezeit, die man bei Post noch als „gleich" erlebt. Kürzer brächte
//!   bei einem ruhigen Postfach nur Anfragen ohne Ergebnis: Ein Abgleich ohne
//!   Änderung kostet seit #11388 eine kleine Anfrage (Stalwart ~20 ms), aber
//!   jede Anfrage weckt Funk und Server.
//! - Alle übrigen schon einmal abgeglichenen Ordner: **5 min.** In sie fällt
//!   neue Post nur über Serverregeln, und für ihre Zähler in der Seitenleiste
//!   reichen Minuten. Je Ordner ist es eine Anfrage — bei zwanzig Ordnern im
//!   Minutentakt wären das zwanzig in der Minute für fast nie etwas.
//! - Mit Klingel bekommt der Eingang, solange er nicht auf dem Schirm ist,
//!   statt des Takts alle **25 min** eine Sicherheitsfrage — im selben Zug,
//!   in dem das IDLE vor den 30 Minuten erneuert wird, nach denen ein Server
//!   es verwerfen darf (RFC 2177). Ist er auf dem Schirm, bleibt es beim
//!   Minutentakt: Die Klingel bringt neue Post in Sekunden, aber nicht jeder
//!   Server meldet im IDLE, was ein anderes Gerät an Flaggen ändert
//!   (GreenMail nicht, gemessen am 14.12.2026).
//!
//! **Schlaf.** Schläft der Rechner, stirbt die Verbindung der Klingel oft
//! still — sie wartet dann auf ein IDLE, das niemand mehr bedient. Der
//! Beobachter vergleicht deshalb alle 15 s die Wanduhr mit der monotonen Uhr
//! (die im Schlaf steht). Springt die Wanduhr, war der Rechner weg: Klingel
//! neu, alles sofort abgleichen. `anstossen` tut das Zweite auf Zuruf der
//! Plattform (Fenster wieder vorn, App im Vordergrund).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use mail_proto::{Notifier, Notice};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::error::Result;

/// Wie oft was geschieht. Eigene Struktur, damit Tests mit Millisekunden
/// arbeiten können statt mit Minuten.
#[derive(Debug, Clone)]
pub(crate) struct Intervals {
    /// Gezeigter Ordner, und der Eingang, wenn keine Klingel läutet.
    pub shown: Duration,
    /// Die übrigen abgeglichenen Ordner.
    pub others: Duration,
    /// Höchste Wartezeit eines IDLE, danach wird es erneuert; zugleich die
    /// Sicherheitsfrage am Eingang trotz Klingel.
    pub renew: Duration,
    /// Wie oft auf einen Sprung der Wanduhr (Schlaf) geprüft wird.
    pub check_awake: Duration,
    /// Ab so viel Vorsprung der Wanduhr gilt der Rechner als aufgewacht.
    pub jump_from: Duration,
    /// Wartezeit nach dem ersten gescheiterten Versuch, eine Klingel zu
    /// bekommen; danach verdoppelt bis `rueckoff_hoechstens`.
    pub backoff_start: Duration,
    pub backoff_max: Duration,
    /// Eine Klingel, die so kurz lebte, zählt als gescheiterter Versuch —
    /// sonst baut ein Server, der jede neue Verbindung gleich wieder kappt,
    /// eine Anmeldeschleife ohne Pause.
    pub short_lived: Duration,
    /// Überhaupt nach einer Klingel fragen. Aus nur in Tests, die den Takt
    /// prüfen.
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

/// Ein laufender Beobachter. Fällt der letzte Verweis darauf, endet er —
/// eine vergessene Beobachtung hält keine Verbindung offen.
#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Watch {
    commands: mpsc::UnboundedSender<Command>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl Watch {
    /// Welcher Ordner gerade auf dem Schirm ist. Er wird im kurzen Takt
    /// nachgefragt, auch wenn er nicht der Eingang ist. `None`: keiner.
    pub fn show_folder(&self, folder_id: Option<String>) {
        let _ = self.commands.send(Command::Show(folder_id));
    }

    /// Jetzt abgleichen, statt auf den Takt zu warten — wenn das Fenster
    /// wieder vorn ist oder die App in den Vordergrund kommt.
    pub fn nudge(&self) {
        let _ = self.commands.send(Command::Nudge);
    }

    /// Beenden und die Verbindung der Klingel schliessen. Auf Mobil, bevor
    /// die App in den Hintergrund geht. Danach tut die Beobachtung nichts mehr.
    pub fn stop(&self) {
        let _ = self.commands.send(Command::Stop);
    }
}

/// Was der Beobachter vom Kern braucht. Ein eigenes Merkmal, damit sich die
/// Ablaufregeln ohne Server und ohne Minuten prüfen lassen.
#[async_trait]
pub(crate) trait PostOffice: Send + Sync {
    /// Gibt es den Kern noch? Wenn nicht, endet der Beobachter.
    fn is_alive(&self) -> bool;
    /// Kennung und Serverpfad des Eingangs.
    async fn inbox(&self) -> Result<(String, String)>;
    async fn notifier(&self, path: &str) -> Result<Option<Box<dyn Notifier>>>;
    async fn sync(&self, folder_id: &str) -> Result<()>;
    fn synced_folders(&self) -> Result<Vec<String>>;
}

pub(crate) fn start(post_office: Arc<dyn PostOffice>, intervals: Intervals) -> Watch {
    let (commands, recipients) = mpsc::unbounded_channel();
    tokio::spawn(run_loop(post_office, intervals, recipients));
    Watch { commands }
}

/// Merkt, ob der Rechner geschlafen hat: Im Schlaf steht die monotone Uhr,
/// die Wanduhr läuft weiter.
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

/// Ob die Wanduhr der monotonen um mehr als `ab` vorausgelaufen ist. Eine
/// Wanduhr, die zurückspringt (Zeitabgleich), ist kein Schlaf.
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
            // Beim Start einmal alles: Seit dem letzten Lauf kann überall
            // etwas gekommen sein.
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

    /// Der gezeigte Ordner, wenn er nicht der Eingang ist.
    fn shown_own(&self) -> Option<&str> {
        self.shown
            .as_deref()
            .filter(|shown| Some(*shown) != self.inbox_id())
    }

    /// Mit Klingel braucht der Eingang keinen Takt — ausser er ist auf dem
    /// Schirm. Nicht jeder Server meldet im IDLE, was ein anderes Gerät an
    /// Flaggen ändert (GreenMail etwa nicht, gemessen am 14.12.2026); das
    /// „gelesen" vom Telefon soll in der offenen Liste trotzdem binnen einer
    /// Minute ankommen.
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
                Err(error) => tracing::debug!(%error, "Ordnerliste für den Takt fehlt"),
            }
            self.others_due = Instant::now() + self.intervals.others;
        }
    }
}

/// Ein Fehler hier ist keiner für den Benutzer: Offline oder ein
/// Serverschluckauf, der nächste Takt versucht es wieder.
async fn sync(post_office: &dyn PostOffice, folder_id: &str) {
    if let Err(error) = post_office.sync(folder_id).await {
        tracing::debug!(%folder_id, %error, "Abgleich im Hintergrund gescheitert");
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
                    tracing::debug!(%error, "Eingang nicht ermittelt");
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
                    // Was in der Zeit ohne Klingel kam, hat niemand gemeldet.
                    state.inbox_due = Instant::now();
                }
                Ok(None) => state.push_possible = false,
                Err(error) => {
                    state.failed_attempts += 1;
                    let pause = state.backoff();
                    tracing::debug!(%error, ?pause, "keine Klingel — bis dahin Takt");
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
                            // Den Ordnerwechsel gleicht die Oberfläche selbst
                            // ab; der Takt beginnt danach.
                            let interval = Instant::now() + state.intervals.shown;
                            state.shown_due = interval;
                            state.inbox_due = state.inbox_due.min(
                                Instant::now() + state.inbox_interval(has_notifier),
                            );
                        }
                        Some(Command::Nudge) => {
                            state.inbox_due = Instant::now();
                            state.shown_due = Instant::now();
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
                // Der Eingang sofort. Der gezeigte Ordner auch: Bei JMAP
                // gilt die Klingel dem ganzen Konto, und eine Mail, die ein
                // anderes Gerät in diesen Ordner verschoben hat, soll nicht
                // eine Minute fehlen.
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
                tracing::info!(%error, ?pause, "Klingel verloren — neu verbinden");
                state.notifier_attempt = Instant::now() + pause;
                // Ohne Klingel gilt wieder der Takt, nicht die lange Frist,
                // die mit Klingel galt.
                state.inbox_due = state.inbox_due.min(Instant::now() + state.intervals.shown);
            }
            Outcome::WokeUp => {
                tracing::info!("Rechner war im Schlaf — neu verbinden und abgleichen");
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

    /// Eine Klingel, deren Läuten der Test auslöst. `None` im Kanal heisst:
    /// Verbindung weg.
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
        notify: AtomicU32,
        /// Der Test legt hier den Sender der jeweils nächsten Klingel ab.
        rings: Mutex<Option<mpsc::UnboundedSender<Option<()>>>>,
        supports_push: AtomicBool,
        notifier_fails: AtomicBool,
    }

    #[async_trait]
    impl PostOffice for TestOffice {
        fn is_alive(&self) -> bool {
            true
        }
        async fn inbox(&self) -> Result<(String, String)> {
            Ok(("k/INBOX".into(), "INBOX".into()))
        }
        async fn notifier(&self, _path: &str) -> Result<Option<Box<dyn Notifier>>> {
            if !self.supports_push.load(Ordering::SeqCst) {
                return Ok(None);
            }
            self.notify.fetch_add(1, Ordering::SeqCst);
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
                .expect("Klingel steht")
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
        // Eingang und gezeigter Ordner etwa alle 200 ms, Gesendet alle 600.
        assert!((4..=7).contains(&inbox), "Eingang {inbox}");
        assert!((3..=7).contains(&archive), "Archiv {archive}");
        assert!((1..=2).contains(&sent), "Gesendet {sent}");
        assert_eq!(office.notify.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn with_a_notifier_no_tick_on_the_inbox_but_at_once_when_it_rings() {
        let office = Arc::new(TestOffice::default());
        office.supports_push.store(true, Ordering::SeqCst);
        let watch = start(office.clone(), fast());
        wait(500).await;
        // Einmal zum Nachholen, als die Klingel kam — dann nichts mehr.
        assert_eq!(
            office.number("k/INBOX"),
            1,
            "{:?}",
            office.synced.lock().unwrap()
        );

        office.rings(Some(()));
        wait(30).await;
        assert_eq!(office.number("k/INBOX"), 2, "sofort nach dem Läuten");
        assert_eq!(office.notify.load(Ordering::SeqCst), 1, "dieselbe Klingel");

        // Auf dem Schirm bekommt der Eingang trotz Klingel den Takt —
        // für Flaggen, die der Server im IDLE nicht meldet.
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

        // Verbindung weg: sofort neu, und der Eingang wird nachgeholt.
        office.rings(None);
        wait(60).await;
        assert_eq!(office.notify.load(Ordering::SeqCst), 2);
        assert_eq!(office.number("k/INBOX"), 2);

        // Der Server lässt eine Weile niemanden herein: Takt statt Klingel,
        // mit wachsender Pause zwischen den Versuchen.
        office.notifier_fails.store(true, Ordering::SeqCst);
        office.rings(None);
        wait(1000).await;
        let attempts = office.notify.load(Ordering::SeqCst) - 2;
        // Pausen 0 (verlorene Klingel), dann 100, 200, 400, 400 … ms.
        assert!((3..=5).contains(&attempts), "Versuche {attempts}");
        assert!(office.number("k/INBOX") >= 5, "Takt läuft weiter");

        office.notifier_fails.store(false, Ordering::SeqCst);
        wait(500).await;
        let before = office.number("k/INBOX");
        office.rings(Some(()));
        wait(30).await;
        assert_eq!(
            office.number("k/INBOX"),
            before + 1,
            "die neue Klingel läutet"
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
        assert_eq!(office.synced.lock().unwrap().len(), after, "beendet");
    }

    #[test]
    fn sleep_is_a_jump_of_the_wall_clock() {
        let since = Duration::from_secs(30);
        let s = Duration::from_secs;
        assert!(!sleep_jump(s(15), s(15), since));
        assert!(
            !sleep_jump(s(40), s(15), since),
            "25 s Vorsprung: kein Schlaf"
        );
        assert!(sleep_jump(s(3600), s(15), since));
        assert!(!sleep_jump(s(0), s(15), since), "Uhr zurückgestellt");
    }
}
