//! The way to the Wabe: the one place the rest of this crate talks through.
//!
//! The Wabe's own client (`wabe-client`) carries the lines. Here it gets the
//! name of this program, the guard for tests, and its errors become the few
//! this program tells apart.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::de::DeserializeOwned;
use wabe_client::{Client, ClientError, Events};
use wabe_core::language::Language;
use wabe_core::protocol::{ErrorCode, Op};

use crate::Capabilities;

/// The name RustyMail gives itself in the hello.
const PROGRAM: &str = "rustymail";

/// Why an answer did not come.
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    /// Nobody listens: not installed, or not started.
    #[error("the Wabe is not running")]
    NotRunning,
    /// It listens, but does not answer in time or closed the line.
    #[error("the Wabe does not answer")]
    NotAnswering,
    /// It speaks only protocol 1 (0.7.4 and older), or knows no tasks.
    #[error("the Wabe is too old")]
    TooOld,
    /// It answered with an error. `message` is its sentence, which never
    /// repeats what was sent.
    #[error("{code:?}: {message}")]
    Refused { code: ErrorCode, message: String },
    /// Nobody is logged in at the Wabe, so nobody's tasks are there.
    #[error("nobody is logged in at the Wabe")]
    NotLoggedIn,
    /// This Wabe does not know that yet; nothing was sent.
    #[error("this Wabe cannot do that yet")]
    NotSupported,
    /// What came is no answer this program understands.
    #[error("the answer of the Wabe is not understood")]
    NotUnderstood,
    /// Only in a test build, see [`guard`].
    #[error("test build: refused to connect to {0}; only sockets below the temporary directory")]
    OutsideTests(String),
    #[error(transparent)]
    Io(io::Error),
}

impl LinkError {
    /// The Wabe's code, if it was the Wabe that refused.
    pub fn code(&self) -> Option<ErrorCode> {
        match self {
            Self::Refused { code, .. } => Some(*code),
            _ => None,
        }
    }
}

impl From<ClientError> for LinkError {
    fn from(error: ClientError) -> Self {
        use io::ErrorKind::{
            BrokenPipe, ConnectionRefused, ConnectionReset, NotFound, TimedOut, UnexpectedEof,
            WouldBlock,
        };
        match error {
            ClientError::Connection(error) | ClientError::Io(error) => match error.kind() {
                NotFound | ConnectionRefused => Self::NotRunning,
                TimedOut | WouldBlock | BrokenPipe | ConnectionReset | UnexpectedEof => {
                    Self::NotAnswering
                }
                _ => Self::Io(error),
            },
            ClientError::NotAccepted(_) | ClientError::HelloTooLate => Self::NotAnswering,
            ClientError::Form | ClientError::TooLarge => Self::NotUnderstood,
            ClientError::OnlyProtocol1 => Self::TooOld,
            ClientError::Daemon(error) => Self::Refused {
                code: error.code,
                message: error.text,
            },
        }
    }
}

/// A connection that asks and gets answers.
pub struct WabeLink(Client);

impl WabeLink {
    /// Connects and says hello. `time` is the limit for each single step.
    pub fn connect(socket: &Path, time: Duration) -> Result<Self, LinkError> {
        guard(socket)?;
        // The hello names it, and the Wabe writes its sentences in it.
        wabe_core::language::set(match mail_texts::language() {
            mail_texts::Language::German => Language::German,
            mail_texts::Language::English => Language::English,
        });
        Ok(Self(Client::connect(socket, PROGRAM, time)?))
    }

    pub fn capabilities(&self) -> Capabilities {
        Capabilities::from_features(self.0.features())
    }

    /// Sends one request and reads its answer.
    pub fn ask<T: DeserializeOwned>(&mut self, op: Op) -> Result<T, LinkError> {
        let answer = self.0.ask(op)?;
        serde_json::from_value(answer).map_err(|_| LinkError::NotUnderstood)
    }

    /// Turns this connection into the stream of changes of one space. From
    /// then on it carries nothing else.
    pub fn subscribe(self, space: &str) -> Result<Events, LinkError> {
        let (_, events) = self.0.subscribe(space)?;
        Ok(events)
    }
}

/// Where the person's own Wabe listens. Only the app asks for it; everything
/// here takes the path as an argument.
pub fn own_socket() -> PathBuf {
    wabe_client::location::socket()
}

/// In a test build only sockets below the temporary directory: the socket of
/// the person's own Wabe lies in `/run/user/<uid>/wabe`, and a test that
/// reached it would write into their tasks.
pub fn guard(socket: &Path) -> Result<(), LinkError> {
    if cfg!(any(test, feature = "test-support")) && !below_temp(socket) {
        return Err(LinkError::OutsideTests(socket.display().to_string()));
    }
    Ok(())
}

/// Whether `path` lies below the temporary directory, links followed. The
/// file itself need not be there, its directory must.
pub fn below_temp(path: &Path) -> bool {
    let (Some(dir), Ok(temp)) = (path.parent(), std::env::temp_dir().canonicalize()) else {
        return false;
    };
    let real = match path.canonicalize() {
        Ok(real) => real,
        Err(_) => match dir.canonicalize() {
            Ok(dir) => dir,
            // Not there at all: judged by its name, which must not climb.
            Err(_) => {
                return path.starts_with(&temp)
                    && !path
                        .components()
                        .any(|part| part == std::path::Component::ParentDir);
            }
        },
    };
    real.starts_with(temp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeWabe;
    use serde_json::{Value, json};
    use wabe_core::records::{ListQuery, ListView};

    const TIME: Duration = Duration::from_secs(5);
    /// Long enough for a loaded machine to connect, short enough to wait for.
    const SHORT: Duration = Duration::from_millis(300);

    fn lists() -> Op {
        Op::TaskListList(ListQuery {
            space: "local".into(),
            trashed: false,
        })
    }

    #[test]
    fn the_hello_names_rustymail_and_reads_the_features() {
        let wabe = FakeWabe::start(|_| vec![]);
        let link = WabeLink::connect(wabe.socket(), TIME).unwrap();
        assert!(link.capabilities().spaces);
        let hello = &wabe.received()[0];
        assert_eq!(hello["program"], "rustymail");
        assert_eq!(hello["wabe"], 2);
        assert_eq!(hello["language"], "de");
    }

    #[test]
    fn a_wabe_of_protocol_1_is_too_old() {
        for hello in [
            r#"{"fehler":{"code":"version","text":"Protokoll 1"}}"#,
            r#"{"wabe":1,"dienst":"0.7.4","kann":[]}"#,
        ] {
            let wabe = FakeWabe::with_hello(hello, |_| vec![]);
            let error = WabeLink::connect(wabe.socket(), TIME).err();
            assert!(matches!(error, Some(LinkError::TooOld)), "{error:?}");
        }
    }

    #[test]
    fn a_hello_that_came_too_late_is_no_old_wabe() {
        for hello in [
            r#"{"fehler":{"code":"zeit","text":"…"}}"#,
            r#"{"id":0,"error":{"code":"timeout","message":"…"}}"#,
        ] {
            let wabe = FakeWabe::with_hello(hello, |_| vec![]);
            let error = WabeLink::connect(wabe.socket(), TIME).err();
            assert!(matches!(error, Some(LinkError::NotAnswering)), "{error:?}");
        }
    }

    #[test]
    fn no_socket_means_not_running() {
        let wabe = FakeWabe::start(|_| vec![]);
        let nobody = wabe.socket().with_file_name("nobody.sock");
        let error = WabeLink::connect(&nobody, TIME).err();
        assert!(matches!(error, Some(LinkError::NotRunning)), "{error:?}");
    }

    #[test]
    fn silence_and_a_closed_line_mean_not_answering() {
        let silent = FakeWabe::start(|_| vec![]);
        let mut link = WabeLink::connect(silent.socket(), SHORT).unwrap();
        let error = link.ask::<Value>(lists()).err();
        assert!(matches!(error, Some(LinkError::NotAnswering)), "{error:?}");

        let closing = FakeWabe::start(|_| vec![FakeWabe::CLOSE.into()]);
        let mut link = WabeLink::connect(closing.socket(), TIME).unwrap();
        let error = link.ask::<Value>(lists()).err();
        assert!(matches!(error, Some(LinkError::NotAnswering)), "{error:?}");
    }

    #[test]
    fn an_answer_is_read_into_the_views_of_the_wabe() {
        let wabe = FakeWabe::start(|request| {
            vec![
                json!({"id": request["id"], "ok": [{"id": "01a2bd68-ed68-75cb-8d03-f0e3e0dc1d80",
                "name": "Eingang", "sort_key": "a0", "trashed": false}]})
                .to_string(),
            ]
        });
        let mut link = WabeLink::connect(wabe.socket(), TIME).unwrap();
        let lists: Vec<ListView> = link.ask(lists()).unwrap();
        assert_eq!(lists[0].name, "Eingang");
        assert_eq!(wabe.received()[1]["op"], "task_list.list");
        assert_eq!(wabe.received()[1]["space"], "local");
    }

    #[test]
    fn the_answer_to_another_question_is_not_taken() {
        let wabe = FakeWabe::start(|_| vec![r#"{"id":99,"ok":[]}"#.into()]);
        let mut link = WabeLink::connect(wabe.socket(), TIME).unwrap();
        let error = link.ask::<Value>(lists()).err();
        assert!(matches!(error, Some(LinkError::NotUnderstood)), "{error:?}");
    }

    #[test]
    fn a_refusal_keeps_the_sentence_of_the_wabe() {
        let wabe = FakeWabe::start(|request| {
            vec![
                json!({"id": request["id"], "error": {"code": "read_only", "message": "Zu neu"}})
                    .to_string(),
            ]
        });
        let mut link = WabeLink::connect(wabe.socket(), TIME).unwrap();
        let error = link.ask::<Value>(lists()).unwrap_err();
        assert_eq!(error.code(), Some(ErrorCode::ReadOnly));
        assert_eq!(error.to_string(), "ReadOnly: Zu neu");
    }

    #[test]
    fn a_test_never_reaches_the_wabe_of_the_person() {
        let real = [
            wabe_client::location::socket(),
            "/run/user/1000/wabe/wabe.sock".into(),
            std::env::temp_dir().join("../run/user/1000/wabe/wabe.sock"),
        ];
        for socket in real {
            let error = WabeLink::connect(&socket, TIME).err();
            assert!(
                matches!(error, Some(LinkError::OutsideTests(_))),
                "{}: {error:?}",
                socket.display()
            );
        }
    }

    #[test]
    fn a_link_out_of_the_temporary_directory_is_followed_and_refused() {
        let wabe = FakeWabe::start(|_| vec![]);
        let way_out = wabe.socket().with_file_name("way-out");
        std::os::unix::fs::symlink("/usr", &way_out).unwrap();
        let error = WabeLink::connect(&way_out.join("wabe.sock"), TIME).err();
        assert!(
            matches!(error, Some(LinkError::OutsideTests(_))),
            "{error:?}"
        );
    }
}
