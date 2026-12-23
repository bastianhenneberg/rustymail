//! Systembenachrichtigung bei neuer Post.
//!
//! Der Kern sagt, WAS neu ist (`Ereignis::NeuePost`, nur wirklich neue,
//! ungelesene Post im Eingang). Hier steht, OB und WIE es sich meldet: nur
//! wenn das Fenster nicht vorn ist und nur wenn es in den Einstellungen an
//! ist.
//!
//! **Ein Schub, eine Meldung.** Neue Post wartet kurz ([`COLLECT`]): Was in
//! der Zeit ankommt — der Server meldet drei Mails oft als drei Abgleiche
//! binnen einer Sekunde —, wird zu „3 neue Nachrichten“. Was später kommt,
//! bekommt eine eigene Meldung. Eine Meldung zu ERSETZEN ginge über die
//! Kennung (`SystemNotification::tag`), aber GPUIs Linux-Umsetzung tut das
//! nicht (kein `replaces_id`, `dismiss` ist leer): Kumulierte Meldungen
//! stapelten sich dort als „1“, „2“, „3 neue Nachrichten“.
//!
//! Gezeigt wird über GPUI (`App::show_system_notification`): unter Linux
//! die freedesktop-Benachrichtigungen über D-Bus (notify-rust, das GPUI
//! selbst mitbringt), unter macOS und Windows GPUIs eigene Umsetzung. Geprüft
//! ist nur Linux.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mail_core::NewMessage;

/// Wie viele Nachrichten eine Sammelmeldung einzeln nennt.
const MAX_NAMED: usize = 3;

/// So lange sammelt sich neue Post, bevor sie sich meldet.
pub(crate) const COLLECT: Duration = Duration::from_millis(1500);

/// So viele gezeigte Meldungen merkt sich die App für den Klick. Ältere
/// öffnen beim Klick nichts mehr — der Benachrichtigungsdienst hat sie
/// meist längst weggeräumt.
const REMEMBERED_MAX: usize = 50;

/// Was eine gezeigte Meldung beim Klick öffnet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Notified {
    pub(crate) account_id: String,
    pub(crate) folder_id: String,
    pub(crate) messages: Vec<NewMessage>,
}

/// Wartende und gezeigte Meldungen.
#[derive(Default)]
pub(crate) struct MailNotifications {
    waiting: Vec<Notified>,
    notified: VecDeque<(String, Notified)>,
    index: u64,
}

impl MailNotifications {
    /// Merkt neue Post vor. `true`, wenn vorher nichts wartete — dann muss
    /// jemand die Uhr stellen.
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

    /// Das Fenster kam nach vorn, oder es ist aus: Was wartet, hat sich
    /// erledigt.
    pub(crate) fn discard(&mut self) {
        self.waiting.clear();
    }

    /// Die Uhr ist abgelaufen: je Konto eine Meldung, mit ihrer Kennung.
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

    /// Was die angeklickte Meldung öffnet — einmal.
    pub(crate) fn clicked(&mut self, id: &str) -> Option<Notified> {
        let position = self
            .notified
            .iter()
            .position(|(remembered, _)| remembered == id)?;
        self.notified.remove(position).map(|(_, notified)| notified)
    }
}

/// Die Wahl in den Einstellungen. Wie die Darstellung Sache des Geräts,
/// nicht des Kontos: ein Wort in einer Datei neben der Datenbank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Notifications {
    pub(crate) on: bool,
}

impl Default for Notifications {
    /// Vorgabe: an. Wer ein Mailprogramm offen hat, will wissen, wenn Post
    /// kommt.
    fn default() -> Self {
        Self { on: true }
    }
}

impl Notifications {
    pub(crate) fn file(data_dir: &str) -> PathBuf {
        Path::new(data_dir).join("benachrichtigungen")
    }

    /// Keine Datei, oder etwas Unbekanntes darin: an.
    pub(crate) fn read_from(target: &Path) -> Self {
        let on = std::fs::read_to_string(target)
            .map(|content| content.trim() != "aus")
            .unwrap_or(true);
        Self { on }
    }

    /// Über eine Zwischendatei, wie die Darstellung.
    pub(crate) fn save_to(self, target: &Path) -> std::io::Result<()> {
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temporary = target.with_extension("neu");
        std::fs::write(&temporary, if self.on { "an\n" } else { "aus\n" })?;
        std::fs::rename(temporary, target)
    }
}

/// Überschrift und Text. Eine Nachricht: Absender und Betreff. Mehrere:
/// „3 neue Nachrichten“ und die ersten einzeln. `account` nur, wenn es mehr
/// als ein Konto gibt — sonst ist es überflüssig.
pub(crate) fn notice(account: Option<&str>, new_items: &[NewMessage]) -> (String, String) {
    let subject = |new: &NewMessage| {
        if new.subject.trim().is_empty() {
            "(kein Betreff)".to_owned()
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
                lines.push(format!("… und {} weitere", new_items.len() - MAX_NAMED));
            }
            (
                format!("{} neue Nachrichten", new_items.len()),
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
            notice(None, &[new("kunde@beispiel.de", "Angebot")]),
            ("kunde@beispiel.de".to_owned(), "Angebot".to_owned())
        );
        assert_eq!(notice(None, &[new("a@b.de", "  ")]).1, "(kein Betreff)");
    }

    #[test]
    fn several_are_counted_and_the_first_named() {
        let new_items: Vec<_> = (1..=5).map(|n| new("a@b.de", &format!("B{n}"))).collect();
        let (heading, text) = notice(Some("Arbeit"), &new_items);
        assert_eq!(heading, "5 neue Nachrichten · Arbeit");
        assert_eq!(text, "a@b.de: B1\na@b.de: B2\na@b.de: B3\n… und 2 weitere");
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
        assert_ne!(due[0].0, due[1].0, "jede Meldung ihre Kennung");
        assert!(notices.due().is_empty(), "danach wartet nichts mehr");

        // Der nächste Schub stellt die Uhr wieder.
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
        assert!(Notifications::read_from(&file).on, "ohne Datei: an");
        Notifications { on: false }
            .save_to(&file)
            .expect("speichern");
        assert!(!Notifications::read_from(&file).on);
        Notifications { on: true }
            .save_to(&file)
            .expect("speichern");
        assert!(Notifications::read_from(&file).on);
        assert!(!file.with_extension("neu").exists());
        std::fs::remove_dir_all(&folder).expect("aufräumen");
    }
}
