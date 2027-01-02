//! Why there are tasks to see, or why not. The app has a sentence for each.

use wabe_core::protocol::ErrorCode;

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
    /// The Wabe answered, with an error of its own such as a full disk. Its
    /// sentence; setting the Wabe up again would not help.
    Internal(String),
    /// Anything else, in the words of the Wabe. Empty if it had none.
    Failed(String),
}

impl TaskState {
    /// Whether it says that the Wabe cannot be talked to, and so is over as
    /// soon as it answers. The others say something about what was asked.
    pub(crate) fn is_of_the_connection(&self) -> bool {
        match self {
            Self::NotRunning | Self::NotAnswering | Self::TooOld | Self::NotLoggedIn => true,
            Self::Forbidden
            | Self::ReadOnly
            | Self::Damaged
            | Self::Internal(_)
            | Self::Failed(_) => false,
        }
    }
}

impl From<&LinkError> for TaskState {
    fn from(error: &LinkError) -> Self {
        match error {
            LinkError::NotRunning => Self::NotRunning,
            LinkError::NotAnswering => Self::NotAnswering,
            LinkError::TooOld => Self::TooOld,
            LinkError::NotLoggedIn => Self::NotLoggedIn,
            LinkError::Refused { code, message } => match code {
                ErrorCode::Forbidden => Self::Forbidden,
                ErrorCode::ReadOnly => Self::ReadOnly,
                ErrorCode::Damaged => Self::Damaged,
                ErrorCode::Busy | ErrorCode::Timeout => Self::NotAnswering,
                ErrorCode::Intern => Self::Internal(message.clone()),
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

    fn refused(code: ErrorCode) -> TaskState {
        TaskState::from(&LinkError::Refused {
            code,
            message: "Satz der Wabe".into(),
        })
    }

    #[test]
    fn every_code_of_the_wabe_finds_its_state() {
        assert_eq!(refused(ErrorCode::Forbidden), TaskState::Forbidden);
        assert_eq!(refused(ErrorCode::ReadOnly), TaskState::ReadOnly);
        assert_eq!(refused(ErrorCode::Damaged), TaskState::Damaged);
        assert_eq!(
            refused(ErrorCode::Intern),
            TaskState::Internal("Satz der Wabe".into())
        );
        for code in [ErrorCode::Busy, ErrorCode::Timeout] {
            assert_eq!(refused(code), TaskState::NotAnswering, "{code:?}");
        }
    }

    #[test]
    fn an_error_of_its_own_is_said_in_the_words_of_the_wabe() {
        let sentence = crate::labels::state(&refused(ErrorCode::Intern));
        assert!(sentence.contains("Satz der Wabe"), "{sentence}");
        assert!(!sentence.contains("antwortet nicht"), "{sentence}");
    }

    #[test]
    fn any_other_code_keeps_the_sentence_of_the_wabe() {
        // `Other`: a code of a later Wabe that this one does not know.
        for code in [ErrorCode::NotFound, ErrorCode::Other] {
            assert_eq!(refused(code), TaskState::Failed("Satz der Wabe".into()));
        }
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
