//! A small HTTP server on 127.0.0.1:0 that plays Anthropic or Ollama. It
//! records every request and replies with whatever the test tells it.
//! HTTP/1.1 only, one request per connection.

#![allow(dead_code)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mail_assistant::{MailContent, Message};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub target_path: String,
    /// Names in lower case.
    pub header_fields: Vec<(String, String)>,
    pub payload: String,
}

impl Request {
    pub fn header_field(&self, name: &str) -> Option<&str> {
        self.header_fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.payload).expect("body is JSON")
    }
}

pub struct Response {
    pub status: u16,
    pub header_fields: Vec<(String, String)>,
    pub payload: String,
    /// How long the fake waits before it replies.
    pub delay: Duration,
}

impl Response {
    pub fn json(status: u16, payload: Value) -> Self {
        Self {
            status,
            header_fields: Vec::new(),
            payload: payload.to_string(),
            delay: Duration::ZERO,
        }
    }

    pub fn header_field(mut self, name: &str, value: &str) -> Self {
        self.header_fields.push((name.into(), value.into()));
        self
    }

    pub fn after(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

type Behavior = dyn Fn(&Request) -> Response + Send + Sync;

pub struct Fake {
    pub address: String,
    pub requests: Arc<Mutex<Vec<Request>>>,
}

impl Fake {
    pub async fn start(behavior: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
        let address = format!("http://{}", listener.local_addr().expect("address"));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let behavior: Arc<Behavior> = Arc::new(behavior);
        let recorded = requests.clone();
        tokio::spawn(async move {
            while let Ok((mut connection, _)) = listener.accept().await {
                let recorded = recorded.clone();
                let behavior = behavior.clone();
                tokio::spawn(async move {
                    let Some(request) = read_request(&mut connection).await else {
                        return;
                    };
                    recorded.lock().unwrap().push(request.clone());
                    let reply = behavior(&request);
                    tokio::time::sleep(reply.delay).await;
                    let mut text = format!(
                        "HTTP/1.1 {} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n",
                        reply.status,
                        reply.payload.len()
                    );
                    for (name, value) in &reply.header_fields {
                        text.push_str(&format!("{name}: {value}\r\n"));
                    }
                    text.push_str("\r\n");
                    text.push_str(&reply.payload);
                    let _ = connection.write_all(text.as_bytes()).await;
                    let _ = connection.shutdown().await;
                });
            }
        });
        Self { address, requests }
    }

    pub fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    pub fn last_request(&self) -> Request {
        self.requests
            .lock()
            .unwrap()
            .last()
            .cloned()
            .expect("a request")
    }
}

async fn read_request(connection: &mut tokio::net::TcpStream) -> Option<Request> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    let end = loop {
        let bytes_read = connection.read(&mut chunk).await.ok()?;
        if bytes_read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..bytes_read]);
        if let Some(index) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break index + 4;
        }
    };
    let header_field = String::from_utf8_lossy(&buffer[..end]).to_string();
    let mut header_lines = header_field.split("\r\n");
    let mut request_line = header_lines.next()?.split(' ');
    let method = request_line.next()?.to_owned();
    let target_path = request_line.next()?.to_owned();
    let header_fields: Vec<(String, String)> = header_lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let content_length: usize = header_fields
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(0);
    let mut payload = buffer[end..].to_vec();
    while payload.len() < content_length {
        let bytes_read = connection.read(&mut chunk).await.ok()?;
        if bytes_read == 0 {
            break;
        }
        payload.extend_from_slice(&chunk[..bytes_read]);
    }
    Some(Request {
        method,
        target_path,
        header_fields,
        payload: String::from_utf8_lossy(&payload).to_string(),
    })
}

/// A made-up mail. Never a real mailbox.
pub fn test_mail(text: &str) -> MailContent {
    MailContent {
        messages: vec![Message {
            sender_name: Some("Eva Klein".into()),
            sender_address: "eva@beispiel.example".into(),
            date_ms: 1_798_207_380_000,
            subject: "Angebot Fenster".into(),
            text: text.into(),
            quoted: String::new(),
            from_me: false,
            attachments: vec!["angebot.pdf".into()],
        }],
    }
}

/// The id between the markers, read from the user message.
pub fn marker_id(user: &str) -> String {
    let begin = user.find("<<<MAIL-").expect("start marker") + "<<<MAIL-".len();
    let end = user[begin..].find(">>>").expect("end of marker") + begin;
    user[begin..end].to_owned()
}
