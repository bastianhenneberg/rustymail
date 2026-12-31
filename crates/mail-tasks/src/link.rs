//! The way to the Wabe: the one place the rest of this crate talks through.
//!
//! [`WabeLink`], [`EventStream`] and [`LinkError`] are all of it. What carries
//! the lines stands behind them in `interim.rs`, and only until the Wabe's own
//! client can do both things needed here (`features` and the lines of
//! `events.subscribe`, promised for 0.15.0). Then `interim.rs` goes, and
//! nothing outside this file changes.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::de::DeserializeOwned;
use wabe_core::protocol::Op;

use crate::Capabilities;
use crate::interim;

/// Why an answer did not come.
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    /// Nobody listens: not installed, or not started.
    #[error("the Wabe is not running")]
    NotRunning,
    /// It listens, but does not answer in time or closed the line.
    #[error("the Wabe does not answer")]
    NotAnswering,
    /// It speaks only protocol 1 (0.7.4 and older).
    #[error("the Wabe is too old")]
    TooOld,
    /// It answered with an error. `code` is the Wabe's word for it, `message`
    /// its sentence, which never repeats what was sent.
    #[error("{code}: {message}")]
    Refused { code: String, message: String },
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
    pub(crate) fn from_io(error: io::Error) -> Self {
        use io::ErrorKind::{
            BrokenPipe, ConnectionRefused, ConnectionReset, NotFound, TimedOut, UnexpectedEof,
            WouldBlock,
        };
        match error.kind() {
            NotFound | ConnectionRefused => Self::NotRunning,
            TimedOut | WouldBlock | BrokenPipe | ConnectionReset | UnexpectedEof => {
                Self::NotAnswering
            }
            _ => Self::Io(error),
        }
    }

    /// The Wabe's code, if it was the Wabe that refused.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Refused { code, .. } => Some(code),
            _ => None,
        }
    }
}

/// A connection that asks and gets answers.
pub struct WabeLink(interim::Connection);

impl WabeLink {
    /// Connects and says hello. `time` is the limit for each single step.
    pub fn connect(socket: &Path, time: Duration) -> Result<Self, LinkError> {
        guard(socket)?;
        interim::Connection::open(socket, time).map(Self)
    }

    pub fn capabilities(&self) -> Capabilities {
        self.0.capabilities()
    }

    /// The version the Wabe names, for the log. What it can do is said by
    /// [`WabeLink::capabilities`].
    pub fn version(&self) -> &str {
        self.0.version()
    }

    /// Sends one request and reads its answer.
    pub fn ask<T: DeserializeOwned>(&mut self, op: Op) -> Result<T, LinkError> {
        let answer = self.0.ask(op)?;
        serde_json::from_value(answer).map_err(|_| LinkError::NotUnderstood)
    }

    /// Turns this connection into the stream of changes of one space. From
    /// then on it carries nothing else.
    pub fn subscribe(self, space: &str) -> Result<EventStream, LinkError> {
        self.0.subscribe(space).map(EventStream)
    }
}

/// What a stream says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// These documents changed; `seq` is the count after it.
    Changed { seq: u64, documents: Vec<String> },
    /// This program was too slow and missed some. The stream is over: read
    /// everything again, then subscribe again.
    Lagged,
    /// Someone else logged in, nobody is, or the rights of agents changed. The
    /// stream is over: subscribe again.
    Closed,
}

/// The changes of one space, one after the other.
pub struct EventStream(interim::Stream);

impl EventStream {
    /// The count of changes when the stream began.
    pub fn seq(&self) -> u64 {
        self.0.seq()
    }

    /// Waits for the next notice. An event of a kind this program does not
    /// know is passed over.
    pub fn wait(&mut self) -> Result<Notice, LinkError> {
        self.0.wait()
    }

    /// A handle that ends [`EventStream::wait`] from another thread.
    pub fn stopper(&self) -> io::Result<Stopper> {
        self.0.stopper().map(Stopper)
    }
}

/// Ends the stream it came from.
pub struct Stopper(interim::StreamStop);

impl Stopper {
    pub fn stop(&self) {
        self.0.stop();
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
    use wabe_core::protocol::Empty;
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
        assert_eq!(link.version(), "0.14.0");
        assert!(link.capabilities().details);
        let hello = &wabe.received()[0];
        assert_eq!(hello["program"], "rustymail");
        assert_eq!(hello["wabe"], 2);
    }

    #[test]
    fn a_hello_with_a_new_field_is_still_a_hello() {
        let wabe = FakeWabe::with_hello(
            r#"{"wabe":2,"daemon":"9.0.0","features":["records"],"mood":"good"}"#,
            |_| vec![],
        );
        let link = WabeLink::connect(wabe.socket(), TIME).unwrap();
        assert!(link.capabilities().tasks);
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
    fn an_error_code_nobody_knows_yet_keeps_its_word() {
        let wabe = FakeWabe::start(|request| {
            vec![
                json!({"id": request["id"], "error": {"code": "on_holiday", "message": "Später"}})
                    .to_string(),
            ]
        });
        let mut link = WabeLink::connect(wabe.socket(), TIME).unwrap();
        let error = link.ask::<Value>(Op::LoginState(Empty {})).unwrap_err();
        assert_eq!(error.code(), Some("on_holiday"));
        assert_eq!(error.to_string(), "on_holiday: Später");
    }

    #[test]
    fn the_answer_to_another_question_is_not_taken() {
        let wabe = FakeWabe::start(|_| vec![r#"{"id":99,"ok":[]}"#.into()]);
        let mut link = WabeLink::connect(wabe.socket(), TIME).unwrap();
        let error = link.ask::<Value>(lists()).err();
        assert!(matches!(error, Some(LinkError::NotUnderstood)), "{error:?}");
    }

    // The lines are those of docs/protocol.md 0.14.0, "Following changes".
    #[test]
    fn a_stream_tells_changes_and_passes_over_what_it_does_not_know() {
        let wabe = FakeWabe::start(|request| {
            vec![
                json!({"id": request["id"], "ok": {"seq": 19, "documents": [], "gap": false}})
                    .to_string(),
                r#"{"event":"records.sang","space":"local"}"#.into(),
                r#"{"event":"records.changed","space":"local","seq":20,"documents":["01a2bd69-0f3c-7a51-b1a6-5d0c2e4f8a90"]}"#.into(),
                r#"{"event":"records.lagged"}"#.into(),
                r#"{"event":"records.closed"}"#.into(),
                FakeWabe::CLOSE.into(),
            ]
        });
        let link = WabeLink::connect(wabe.socket(), TIME).unwrap();
        let mut stream = link.subscribe("local").unwrap();
        assert_eq!(stream.seq(), 19);
        assert_eq!(
            stream.wait().unwrap(),
            Notice::Changed {
                seq: 20,
                documents: vec!["01a2bd69-0f3c-7a51-b1a6-5d0c2e4f8a90".into()]
            }
        );
        assert_eq!(stream.wait().unwrap(), Notice::Lagged);
        assert_eq!(stream.wait().unwrap(), Notice::Closed);
        assert!(matches!(stream.wait(), Err(LinkError::NotAnswering)));
    }

    #[test]
    fn a_stopper_ends_a_waiting_stream() {
        let wabe = FakeWabe::start(|request| {
            vec![
                json!({"id": request["id"], "ok": {"seq": 0, "documents": [], "gap": false}})
                    .to_string(),
            ]
        });
        let link = WabeLink::connect(wabe.socket(), TIME).unwrap();
        let mut stream = link.subscribe("local").unwrap();
        let stopper = stream.stopper().unwrap();
        let waiting = std::thread::spawn(move || stream.wait().is_err());
        stopper.stop();
        assert!(waiting.join().unwrap());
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
