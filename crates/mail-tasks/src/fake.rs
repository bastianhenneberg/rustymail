//! A stand-in for the Wabe's socket, for tests without the Wabe.
//!
//! It answers what a test tells it to. The lines come from `docs/protocol.md`
//! of the Wabe; whether the real one answers like that is shown by the tests
//! against its `TestDaemon`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;

/// The hello of 0.14.0, `docs/protocol.md`.
pub const HELLO_0_14: &str =
    r#"{"wabe":2,"daemon":"0.14.0","features":["connection","records","records_2","records_3"]}"#;

type Answers = dyn Fn(&Value) -> Vec<String> + Send + Sync;

pub struct FakeWabe {
    answers: Arc<Answers>,
    dir: PathBuf,
    socket: PathBuf,
    received: Arc<Mutex<Vec<Value>>>,
    over: Arc<AtomicBool>,
}

impl FakeWabe {
    /// Among the lines of an answer: closes the connection.
    pub const CLOSE: &'static str = "<close>";

    /// A Wabe 0.14.0. `answers` gives the lines for each request.
    pub fn start(answers: impl Fn(&Value) -> Vec<String> + Send + Sync + 'static) -> Self {
        Self::with_hello(HELLO_0_14, answers)
    }

    /// Like [`FakeWabe::start`], with another first line.
    pub fn with_hello(
        hello: &str,
        answers: impl Fn(&Value) -> Vec<String> + Send + Sync + 'static,
    ) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "fake-wabe-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("the directory of the stand-in");
        let socket = dir.join("wabe.sock");
        let listener = UnixListener::bind(&socket).expect("the socket of the stand-in");
        let received = Arc::new(Mutex::new(Vec::new()));
        let over = Arc::new(AtomicBool::new(false));
        let answers: Arc<Answers> = Arc::new(answers);
        let hello = hello.to_owned();
        let kept = Arc::clone(&answers);
        {
            let (received, over) = (Arc::clone(&received), Arc::clone(&over));
            std::thread::spawn(move || {
                for stream in listener.incoming().map_while(Result::ok) {
                    if over.load(Ordering::SeqCst) {
                        return;
                    }
                    let (hello, received) = (hello.clone(), Arc::clone(&received));
                    let answers = Arc::clone(&answers);
                    std::thread::spawn(move || serve(stream, &hello, &received, &*answers));
                }
            });
        }
        Self {
            answers: kept,
            dir,
            socket,
            received,
            over,
        }
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// What it answers to `request`, without a connection: for a stand-in that
    /// differs from another one in a single answer.
    pub fn answer(&self, request: &Value) -> Vec<String> {
        (self.answers)(request)
    }

    /// Every line that came so far, the hellos included.
    pub fn received(&self) -> Vec<Value> {
        self.received
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for FakeWabe {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        // Wakes the listener, so that it sees it is over.
        let _ = UnixStream::connect(&self.socket);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn serve(stream: UnixStream, hello: &str, received: &Mutex<Vec<Value>>, answers: &Answers) {
    let Ok(mut write) = stream.try_clone() else {
        return;
    };
    let mut greeted = false;
    for line in BufReader::new(stream).lines().map_while(Result::ok) {
        let Ok(line) = serde_json::from_str::<Value>(&line) else {
            return;
        };
        received
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(line.clone());
        let replies = if greeted {
            answers(&line)
        } else {
            greeted = true;
            vec![hello.to_owned()]
        };
        for reply in replies {
            if reply == FakeWabe::CLOSE {
                let _ = write.shutdown(std::net::Shutdown::Both);
                return;
            }
            if writeln!(write, "{reply}").is_err() {
                return;
            }
        }
    }
}
