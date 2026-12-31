//! TEMPORARY: the connection itself, until `wabe_client::Client` gives out the
//! `features` of the hello and reads the lines of `events.subscribe` (promised
//! for Wabe 0.15.0). This file is deleted then; only `link.rs` uses it.
//!
//! Hello and errors are read more leniently than `wabe-core` does: it refuses
//! a hello with a field it does not know and an error code it does not know,
//! and a newer Wabe may well send either.

use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use wabe_core::protocol::{self, Op, Request, write_request};
use wabe_core::records::{Changes, Event, InSpace};

use crate::Capabilities;
use crate::link::{LinkError, Notice};

/// The name RustyMail gives itself in the hello.
const PROGRAM: &str = "rustymail";

/// The Wabe's hello, as far as it matters here.
#[derive(Deserialize)]
struct Hello {
    wabe: u32,
    daemon: String,
    #[serde(default)]
    features: Vec<String>,
}

pub(crate) struct Connection {
    read: BufReader<UnixStream>,
    write: UnixStream,
    next: u64,
    version: String,
    capabilities: Capabilities,
}

impl Connection {
    pub(crate) fn open(socket: &Path, time: Duration) -> Result<Self, LinkError> {
        let stream = connect_within(socket, time)?;
        stream
            .set_read_timeout(Some(time))
            .and_then(|()| stream.set_write_timeout(Some(time)))
            .map_err(LinkError::from_io)?;
        let write = stream.try_clone().map_err(LinkError::from_io)?;
        let mut link = Self {
            read: BufReader::new(stream),
            write,
            next: 1,
            version: String::new(),
            capabilities: Capabilities::default(),
        };
        let hello = json!({
            "wabe": protocol::VERSION,
            "program": PROGRAM,
            "version": env!("CARGO_PKG_VERSION"),
        });
        // A Wabe that gave up waiting says why before it closes. That line can
        // still be read after a failed write.
        let sent = link.send_line(&hello.to_string());
        let line = match (sent, link.read_line()) {
            (_, Ok(line)) => line,
            (Err(error), Err(_)) | (Ok(()), Err(error)) => return Err(error),
        };
        let answer: Value = serde_json::from_str(&line).map_err(|_| LinkError::NotUnderstood)?;
        match serde_json::from_value::<Hello>(answer.clone()) {
            Ok(hello) if hello.wabe == protocol::VERSION => {
                link.capabilities = Capabilities::from_features(&hello.features);
                link.version = hello.daemon;
                Ok(link)
            }
            Ok(_) => Err(LinkError::NotUnderstood),
            Err(_) => Err(refused_hello(&answer)),
        }
    }

    pub(crate) fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    pub(crate) fn version(&self) -> &str {
        &self.version
    }

    pub(crate) fn ask(&mut self, op: Op) -> Result<Value, LinkError> {
        let id = self.next;
        self.next += 1;
        let line = write_request(&Request { id, op }).map_err(|_| LinkError::NotUnderstood)?;
        self.send_line(&line)?;
        let line = self.read_line()?;
        let mut answer: Value =
            serde_json::from_str(&line).map_err(|_| LinkError::NotUnderstood)?;
        if let Some(error) = answer.get("error").filter(|error| !error.is_null()) {
            return Err(refusal(error));
        }
        if answer.get("id").and_then(Value::as_u64) != Some(id) {
            return Err(LinkError::NotUnderstood);
        }
        Ok(answer["ok"].take())
    }

    pub(crate) fn subscribe(mut self, space: &str) -> Result<Stream, LinkError> {
        let answer = self.ask(Op::EventsSubscribe(InSpace {
            space: space.to_owned(),
        }))?;
        let from: Changes = serde_json::from_value(answer).map_err(|_| LinkError::NotUnderstood)?;
        // Changes may be hours apart.
        self.read
            .get_ref()
            .set_read_timeout(None)
            .map_err(LinkError::from_io)?;
        Ok(Stream {
            link: self,
            seq: from.seq,
        })
    }

    fn send_line(&mut self, line: &str) -> Result<(), LinkError> {
        // In one piece, so the Wabe never sees half a line without its end.
        self.write
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| self.write.flush())
            .map_err(LinkError::from_io)
    }

    fn read_line(&mut self) -> Result<String, LinkError> {
        let mut line = Vec::new();
        loop {
            let buffer = match self.read.fill_buf() {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                read => read.map_err(LinkError::from_io)?,
            };
            if buffer.is_empty() {
                return Err(LinkError::NotAnswering);
            }
            let end = buffer.iter().position(|byte| *byte == b'\n');
            let piece = &buffer[..end.unwrap_or(buffer.len())];
            if line.len() + piece.len() > protocol::ANSWER_AT_MOST {
                return Err(LinkError::NotUnderstood);
            }
            line.extend_from_slice(piece);
            let used = piece.len() + usize::from(end.is_some());
            self.read.consume(used);
            if end.is_some() {
                return String::from_utf8(line).map_err(|_| LinkError::NotUnderstood);
            }
        }
    }
}

pub(crate) struct Stream {
    link: Connection,
    seq: u64,
}

impl Stream {
    pub(crate) fn seq(&self) -> u64 {
        self.seq
    }

    pub(crate) fn wait(&mut self) -> Result<Notice, LinkError> {
        loop {
            let line = self.link.read_line()?;
            match serde_json::from_str::<Event>(&line) {
                Ok(Event::Changed { seq, documents, .. }) => {
                    return Ok(Notice::Changed { seq, documents });
                }
                Ok(Event::Lagged) => return Ok(Notice::Lagged),
                Ok(Event::Closed) => return Ok(Notice::Closed),
                Err(_) => {
                    let known_form = serde_json::from_str::<Value>(&line)
                        .is_ok_and(|event| event.get("event").is_some_and(Value::is_string));
                    if !known_form {
                        return Err(LinkError::NotUnderstood);
                    }
                }
            }
        }
    }

    pub(crate) fn stopper(&self) -> io::Result<StreamStop> {
        self.link.write.try_clone().map(StreamStop)
    }
}

pub(crate) struct StreamStop(UnixStream);

impl StreamStop {
    pub(crate) fn stop(&self) {
        // Already closed is as good.
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

/// `connect` on a Unix socket has no time limit and hangs while the queue of
/// the other end is full. So it runs on a thread of its own; if it does not
/// come back in time, that thread ends whenever the connection does.
fn connect_within(socket: &Path, time: Duration) -> Result<UnixStream, LinkError> {
    let (done, wait) = mpsc::channel();
    let socket = socket.to_owned();
    std::thread::Builder::new()
        .name("wabe-connect".into())
        .spawn(move || {
            let _ = done.send(UnixStream::connect(socket));
        })
        .map_err(LinkError::Io)?;
    match wait.recv_timeout(time) {
        Ok(connected) => connected.map_err(LinkError::from_io),
        Err(_) => Err(LinkError::NotAnswering),
    }
}

/// An `error` object of the Wabe.
fn refusal(error: &Value) -> LinkError {
    let text = |key: &str| error.get(key).and_then(Value::as_str).unwrap_or_default();
    if text("code").is_empty() {
        return LinkError::NotUnderstood;
    }
    LinkError::Refused {
        code: text("code").to_owned(),
        message: text("message").to_owned(),
    }
}

/// A first line that is no hello. A Wabe of 0.7.4 and older answers in
/// protocol 1: `fehler`, or a hello with `dienst`. Up to 0.10 every Wabe said
/// in those words that the hello came too late (`zeit`).
fn refused_hello(answer: &Value) -> LinkError {
    if let Some(error) = answer.get("fehler") {
        return if error["code"] == "zeit" {
            LinkError::NotAnswering
        } else {
            LinkError::TooOld
        };
    }
    if answer.get("dienst").is_some() {
        return LinkError::TooOld;
    }
    match answer.get("error").map(refusal) {
        Some(LinkError::Refused { code, .. }) if code == "timeout" => LinkError::NotAnswering,
        Some(error) => error,
        None => LinkError::NotUnderstood,
    }
}
