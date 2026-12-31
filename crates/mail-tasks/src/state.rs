//! Why there are tasks to see, or why not. The app has a sentence for each.

use crate::link::LinkError;

/// Where the tasks stand as a whole. The mail works in every one of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskState {
    /// Nobody listens: the Wabe is not installed or not started. Which of the
    /// two, only the app can tell.
    NotRunning,
    NotAnswering,
    /// This Wabe knows no tasks yet.
    TooOld,
    NotLoggedIn,
    /// RustyMail was started by an agent, and agents may not read here.
    Forbidden,
    /// A newer Wabe wrote the file: to be seen, not changed.
    ReadOnly,
    Damaged,
    /// Anything else, in the words of the Wabe. Empty if it had none.
    Failed(String),
}

impl From<&LinkError> for TaskState {
    fn from(error: &LinkError) -> Self {
        match error {
            LinkError::NotRunning => Self::NotRunning,
            LinkError::NotAnswering => Self::NotAnswering,
            LinkError::TooOld => Self::TooOld,
            LinkError::NotLoggedIn => Self::NotLoggedIn,
            LinkError::Refused { code, message } => match code.as_str() {
                "forbidden" => Self::Forbidden,
                "read_only" => Self::ReadOnly,
                "damaged" => Self::Damaged,
                "busy" | "timeout" | "internal" => Self::NotAnswering,
                _ => Self::Failed(message.clone()),
            },
            LinkError::NotSupported
            | LinkError::NotUnderstood
            | LinkError::OutsideTests(_)
            | LinkError::Io(_) => Self::Failed(String::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(code: &str) -> TaskState {
        TaskState::from(&LinkError::Refused {
            code: code.into(),
            message: "Satz der Wabe".into(),
        })
    }

    #[test]
    fn every_code_of_the_wabe_finds_its_state() {
        assert_eq!(refused("forbidden"), TaskState::Forbidden);
        assert_eq!(refused("read_only"), TaskState::ReadOnly);
        assert_eq!(refused("damaged"), TaskState::Damaged);
        for code in ["busy", "timeout", "internal"] {
            assert_eq!(refused(code), TaskState::NotAnswering, "{code}");
        }
    }

    #[test]
    fn an_unknown_code_keeps_the_sentence_of_the_wabe() {
        assert_eq!(
            refused("on_holiday"),
            TaskState::Failed("Satz der Wabe".into())
        );
    }

    #[test]
    fn a_missing_wabe_is_told_from_a_silent_one() {
        assert_eq!(
            TaskState::from(&LinkError::NotRunning),
            TaskState::NotRunning
        );
        assert_eq!(
            TaskState::from(&LinkError::NotAnswering),
            TaskState::NotAnswering
        );
        assert_eq!(TaskState::from(&LinkError::TooOld), TaskState::TooOld);
    }
}
