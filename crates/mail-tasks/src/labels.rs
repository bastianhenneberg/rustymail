//! The words for what the Wabe names by a key. A key nobody knows here yet is
//! shown as it is: better a foreign word than a missing one.

use wabe_core::records::Tenths;

use crate::TaskState;

/// The keys in the order they are offered.
pub const STATUSES: [&str; 5] = ["open", "in_progress", "waiting", "done", "cancelled"];
pub const PRIORITIES: [&str; 4] = ["urgent", "high", "medium", "low"];

pub fn status(key: &str) -> &str {
    match key {
        "open" => mail_texts::task_status_open(),
        "in_progress" => mail_texts::task_status_in_progress(),
        "waiting" => mail_texts::task_status_waiting(),
        "done" => mail_texts::task_status_done(),
        "cancelled" => mail_texts::task_status_cancelled(),
        unknown => unknown,
    }
}

pub fn priority(key: &str) -> &str {
    match key {
        "urgent" => mail_texts::task_priority_urgent(),
        "high" => mail_texts::task_priority_high(),
        "medium" => mail_texts::task_priority_medium(),
        "low" => mail_texts::task_priority_low(),
        unknown => unknown,
    }
}

/// A part of the urgency.
pub fn factor(key: &str) -> &str {
    match key {
        "priority" => mail_texts::task_priority(),
        "due" => mail_texts::task_due(),
        "age" => mail_texts::task_factor_age(),
        "status" => mail_texts::task_status(),
        "next" => mail_texts::task_factor_next(),
        "blocked" => mail_texts::task_factor_blocked(),
        "blocking" => mail_texts::task_factor_blocking(),
        unknown => unknown,
    }
}

/// An urgency with its one digit, "31,4" in German and "31.4" in English.
pub fn tenths(value: Tenths) -> String {
    let point = match mail_texts::language() {
        mail_texts::Language::German => ',',
        mail_texts::Language::English => '.',
    };
    let sign = if value.0 < 0 { "-" } else { "" };
    let digits = value.0.unsigned_abs();
    format!("{sign}{}{point}{}", digits / 10, digits % 10)
}

/// The sentence for a state, on the page as well as at a row.
pub fn state(state: &TaskState) -> String {
    match state {
        TaskState::NotRunning => mail_texts::tasks_not_running().into(),
        TaskState::NotAnswering => mail_texts::tasks_not_answering().into(),
        TaskState::TooOld => mail_texts::tasks_too_old().into(),
        TaskState::NotLoggedIn => mail_texts::tasks_log_in().into(),
        TaskState::Forbidden => mail_texts::tasks_forbidden().into(),
        TaskState::ReadOnly => mail_texts::tasks_read_only().into(),
        TaskState::Damaged => mail_texts::tasks_damaged().into(),
        TaskState::Internal(reason) | TaskState::Failed(reason) if reason.is_empty() => {
            mail_texts::tasks_failed().into()
        }
        TaskState::Internal(reason) => mail_texts::tasks_wabe_error(reason),
        TaskState::Failed(reason) => mail_texts::tasks_failed_because(reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_on_offer_has_a_word_of_its_own() {
        for key in STATUSES {
            assert_ne!(status(key), key);
        }
        for key in PRIORITIES {
            assert_ne!(priority(key), key);
        }
    }

    #[test]
    fn a_key_of_a_newer_wabe_stays_readable() {
        assert_eq!(status("on_ice"), "on_ice");
        assert_eq!(priority("someday"), "someday");
        assert_eq!(factor("moon"), "moon");
    }

    #[test]
    fn an_urgency_has_one_digit_after_the_comma() {
        assert_eq!(tenths(Tenths(314)), "31,4");
        assert_eq!(tenths(Tenths(-5)), "-0,5");
        assert_eq!(tenths(Tenths(120)), "12,0");
    }
}
