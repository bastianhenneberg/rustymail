//! System notification for new mail.
//!
//! The core says WHAT is new (`Event::NewMail`, only truly new, unread mail
//! in the inbox). This module decides WHETHER and HOW it is announced: only
//! when the window is not in front and only when it is switched on in the
//! settings.
//!
//! **One batch, one notification.** New mail waits briefly ([`COLLECT`]):
//! whatever arrives in that time (the server often reports three mails as
//! three syncs within one second) becomes "3 neue Nachrichten". Whatever
//! comes later gets its own notification. REPLACING a notification would go
//! through its id (`SystemNotification::tag`), but GPUI's Linux
//! implementation does not do that (no `replaces_id`, `dismiss` is empty):
//! cumulative notifications would pile up there as "1", "2", "3 neue
//! Nachrichten".
//!
//! Shown through GPUI (`App::show_system_notification`): on Linux the
//! freedesktop notifications over D-Bus (notify-rust, which GPUI brings
//! itself), on macOS and Windows GPUI's own implementation. Only Linux is
//! tested.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mail_core::NewMessage;

/// How many messages a combined notification names one by one.
const MAX_NAMED: usize = 3;

/// How long new mail collects before it is announced.
pub(crate) const COLLECT: Duration = Duration::from_millis(1500);

/// How many shown notifications the app remembers for the click. Older ones
/// open nothing when clicked; the notification service has usually cleared
/// them away long ago.
const REMEMBERED_MAX: usize = 50;

/// What a shown notification opens when clicked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Notified {
    pub(crate) account_id: String,
    pub(crate) folder_id: String,
    pub(crate) messages: Vec<NewMessage>,
}

/// Waiting and shown notifications.
#[derive(Default)]
pub(crate) struct MailNotifications {
    waiting: Vec<Notified>,
    notified: VecDeque<(String, Notified)>,
    index: u64,
}

impl MailNotifications {
    /// Schedules new mail. `true` if nothing was waiting before; then someone
    /// has to set the timer.
    pub(crate) fn schedule(
        &mut self,
        account_id: String,
        folder_id: String,
        messages: Vec<NewMessage>,
    ) -> bool {
        let first = self.waiting.is_empty();
        match self
            .waiting
            .iter_mut()
            .find(|wait| wait.account_id == account_id && wait.folder_id == folder_id)
        {
            Some(wait) => wait.messages.extend(messages),
            None => self.waiting.push(Notified {
                account_id,
                folder_id,
                messages,
            }),
        }
        first
    }

    /// The window came to the front, or notifications are off: whatever is
    /// waiting is done with.
    pub(crate) fn discard(&mut self) {
        self.waiting.clear();
    }

    /// The timer has run out: one notification per account, with its id.
    pub(crate) fn due(&mut self) -> Vec<(String, Notified)> {
        let due: Vec<(String, Notified)> = std::mem::take(&mut self.waiting)
            .into_iter()
            .filter(|notified| !notified.messages.is_empty())
            .map(|notified| {
                self.index += 1;
                (format!("neue-post/{}", self.index), notified)
            })
            .collect();
        self.notified.extend(due.iter().cloned());
        while self.notified.len() > REMEMBERED_MAX {
            self.notified.pop_front();
        }
        due
    }

    /// What the clicked notification opens, once.
    pub(crate) fn clicked(&mut self, id: &str) -> Option<Notified> {
        let position = self
            .notified
            .iter()
            .position(|(remembered, _)| remembered == id)?;
        self.notified.remove(position).map(|(_, notified)| notified)
    }
}

/// The choice in the settings. Like the appearance, it belongs to the device,
/// not the account: one word in a file next to the database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Notifications {
    pub(crate) on: bool,
}

impl Default for Notifications {
    /// Default: on. Whoever has a mail program open wants to know when mail
    /// arrives.
    fn default() -> Self {
        Self { on: true }
    }
}

impl Notifications {
    pub(crate) fn file(data_dir: &str) -> PathBuf {
        Path::new(data_dir).join("benachrichtigungen")
    }

    /// No file, or something unknown in it: on.
    pub(crate) fn read_from(target: &Path) -> Self {
        let on = std::fs::read_to_string(target)
            .map(|content| content.trim() != "aus") // i18n: keep — a stored name
            .unwrap_or(true);
        Self { on }
    }

    /// Through a temporary file, like the appearance.
    pub(crate) fn save_to(self, target: &Path) -> std::io::Result<()> {
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temporary = target.with_extension("neu"); // i18n: keep — a stored name
        std::fs::write(&temporary, if self.on { "an\n" } else { "aus\n" })?; // i18n: keep — a stored name
        std::fs::rename(temporary, target)
    }
}

/// Heading and text. One message: sender and subject. Several:
/// "3 neue Nachrichten" and the first ones by name. `account` only if there
/// is more than one account; otherwise it is redundant.
pub(crate) fn notice(account: Option<&str>, new_items: &[NewMessage]) -> (String, String) {
    let subject = |new: &NewMessage| {
        if new.subject.trim().is_empty() {
            mail_texts::no_subject_notification().to_owned()
        } else {
            new.subject.clone()
        }
    };
    let (mut heading, text) = match new_items {
        [one] => (one.from.clone(), subject(one)),
        _ => {
            let mut lines: Vec<String> = new_items
                .iter()
                .take(MAX_NAMED)
                .map(|new| format!("{}: {}", new.from, subject(new)))
                .collect();
            if new_items.len() > MAX_NAMED {
                lines.push(mail_texts::and_more((new_items.len() - MAX_NAMED) as u64));
            }
            (
                mail_texts::new_messages_count(new_items.len() as u64),
                lines.join("\n"),
            )
        }
    };
    if let Some(account) = account {
        heading = format!("{heading} · {account}");
    }
    (heading, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(from: &str, subject: &str) -> NewMessage {
        NewMessage {
            local_id: format!("k1/INBOX/{subject}"),
            thread_id: subject.into(),
            from: from.into(),
            subject: subject.into(),
            sent_at: 0,
        }
    }

    #[test]
    fn a_message_shows_sender_and_subject() {
        assert_eq!(
            notice(None, &[new("kunde@beispiel.example", "Angebot")]),
            ("kunde@beispiel.example".to_owned(), "Angebot".to_owned())
        );
        assert_eq!(
            notice(None, &[new("a@b.example", "  ")]).1,
            "(kein Betreff)"
        );
    }

    #[test]
    fn several_are_counted_and_the_first_named() {
        let new_items: Vec<_> = (1..=5)
            .map(|n| new("a@b.example", &format!("B{n}")))
            .collect();
        let (heading, text) = notice(Some("Arbeit"), &new_items);
        assert_eq!(heading, "5 neue Nachrichten · Arbeit");
        assert_eq!(
            text,
            "a@b.example: B1\na@b.example: B2\na@b.example: B3\n… und 2 weitere"
        );
    }

    #[test]
    fn a_batch_becomes_one_notification_per_account() {
        let mut notices = MailNotifications::default();
        assert!(notices.schedule("k1".into(), "k1/INBOX".into(), vec![new("a", "A")]));
        assert!(!notices.schedule("k1".into(), "k1/INBOX".into(), vec![new("b", "B")]));
        assert!(!notices.schedule("k2".into(), "k2/INBOX".into(), vec![new("c", "C")]));

        let due = notices.due();
        let count: Vec<(&str, usize)> = due
            .iter()
            .map(|(_, notified)| (notified.account_id.as_str(), notified.messages.len()))
            .collect();
        assert_eq!(count, [("k1", 2), ("k2", 1)]);
        assert_ne!(due[0].0, due[1].0, "each notification has its own id");
        assert!(notices.due().is_empty(), "nothing waits afterwards");

        // The next batch sets the timer again.
        assert!(notices.schedule("k1".into(), "k1/INBOX".into(), vec![new("d", "D")]));
    }

    #[test]
    fn a_click_finds_its_notification_once() {
        let mut notices = MailNotifications::default();
        notices.schedule("k1".into(), "k1/INBOX".into(), vec![new("a", "A")]);
        let (id, notified) = notices.due().remove(0);
        assert_eq!(notices.clicked(&id), Some(notified));
        assert_eq!(notices.clicked(&id), None);
        assert_eq!(notices.clicked("fremd"), None);
    }

    #[test]
    fn discarded_reports_nothing() {
        let mut notices = MailNotifications::default();
        notices.schedule("k1".into(), "k1/INBOX".into(), vec![new("a", "A")]);
        notices.discard();
        assert!(notices.due().is_empty());
    }

    #[test]
    fn the_switch_defaults_on_and_remembers_off() {
        let folder = std::env::temp_dir().join(format!(
            "rustymail-benachrichtigungen-{}",
            std::process::id()
        ));
        let file = Notifications::file(&folder.join("tief").to_string_lossy());
        assert!(Notifications::read_from(&file).on, "without a file: on");
        Notifications { on: false }.save_to(&file).expect("save");
        assert!(!Notifications::read_from(&file).on);
        Notifications { on: true }.save_to(&file).expect("save");
        assert!(Notifications::read_from(&file).on);
        assert!(!file.with_extension("neu").exists());
        std::fs::remove_dir_all(&folder).expect("clean up");
    }
}
