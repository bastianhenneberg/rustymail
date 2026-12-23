//! Ein nachgeahmter Anmeldedienst und ein Tresor für die OAuth-Tests.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mail_core::{Core, CoreConfig, Event, EventListener, Keyring, Provider, Result};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Default)]
pub struct PocketKeyring(pub Mutex<HashMap<String, String>>);

impl PocketKeyring {
    pub fn content(&self) -> Vec<String> {
        self.0.lock().expect("Tresor").values().cloned().collect()
    }
}

impl Keyring for PocketKeyring {
    fn read(&self, id: String) -> Result<Option<String>> {
        Ok(self.0.lock().expect("Tresor").get(&id).cloned())
    }
    fn write(&self, id: String, secret: String) -> Result<()> {
        self.0.lock().expect("Tresor").insert(id, secret);
        Ok(())
    }
    fn delete(&self, id: String) -> Result<()> {
        self.0.lock().expect("Tresor").remove(&id);
        Ok(())
    }
}

#[derive(Default)]
pub struct Recorder(pub Mutex<Vec<Event>>);

impl EventListener for Recorder {
    fn on_event(&self, event: Event) {
        self.0.lock().expect("Merker").push(event);
    }
}

pub type Form = HashMap<String, String>;
type Rule = dyn Fn(&Form) -> (u16, Value) + Send + Sync;

/// Ein Token-Endpunkt auf dem eigenen Rechner.
pub struct LoginService {
    pub address: String,
    pub requests: Arc<Mutex<Vec<Form>>>,
    rule: Arc<Mutex<Box<Rule>>>,
}

impl LoginService {
    pub async fn new(rule: impl Fn(&Form) -> (u16, Value) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("Port");
        let address = format!("http://{}/token", listener.local_addr().expect("Adresse"));
        let requests: Arc<Mutex<Vec<Form>>> = Arc::default();
        let rule: Arc<Mutex<Box<Rule>>> = Arc::new(Mutex::new(Box::new(rule)));
        let (save, reply) = (requests.clone(), rule.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut raw = Vec::new();
                let mut buffer = [0u8; 4096];
                let body = loop {
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    raw.extend_from_slice(&buffer[..read]);
                    let text = String::from_utf8_lossy(&raw).into_owned();
                    if let Some((header, body)) = text.split_once("\r\n\r\n") {
                        let length = header
                            .lines()
                            .find_map(|row| {
                                row.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|number| number.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break body.to_owned();
                        }
                    }
                    if read == 0 {
                        break String::new();
                    }
                };
                let form = form(&body);
                save.lock().expect("Anfragen").push(form.clone());
                let (status, json) = reply.lock().expect("Regel")(&form);
                let json = json.to_string();
                let _ = stream
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} x\r\ncontent-type: application/json\r\n\
                             content-length: {}\r\nconnection: close\r\n\r\n{json}",
                            json.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        Self {
            address,
            requests,
            rule,
        }
    }

    pub fn change(&self, rule: impl Fn(&Form) -> (u16, Value) + Send + Sync + 'static) {
        *self.rule.lock().expect("Regel") = Box::new(rule);
    }

    pub fn count(&self, grant_type: &str) -> usize {
        self.requests
            .lock()
            .expect("Anfragen")
            .iter()
            .filter(|form| form["grant_type"] == grant_type)
            .count()
    }
}

/// `a=b&c=d` samt Prozent-Kodierung lesen.
pub fn form(text: &str) -> Form {
    let decode = |text: &str| {
        let bytes = text.as_bytes();
        let mut done = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'+' => done.push(b' '),
                b'%' => {
                    done.push(u8::from_str_radix(&text[i + 1..i + 3], 16).expect("Hex"));
                    i += 2;
                }
                byte => done.push(byte),
            }
            i += 1;
        }
        String::from_utf8(done).expect("UTF-8")
    };
    text.split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| (decode(name), decode(value)))
        .collect()
}

/// Base64url ohne Auffüllung — für das `id_token`.
fn base64url(bytes: &[u8]) -> String {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut text = String::new();
    for block in bytes.chunks(3) {
        let number = block.iter().enumerate().fold(0u32, |number, (i, byte)| {
            number | u32::from(*byte) << (16 - 8 * i)
        });
        for i in 0..=block.len() {
            text.push(CHARS[(number >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    text
}

pub fn id_token(address: &str) -> String {
    let details = json!({"aud": "test-kennung", "email": address}).to_string();
    format!("e30.{}.x", base64url(details.as_bytes()))
}

/// Eine vollständige Antwort auf den Code-Tausch.
pub fn exchange(address: &str, access: &str, refresh: &str, valid_for: u64) -> (u16, Value) {
    (
        200,
        json!({
            "access_token": access, "refresh_token": refresh, "expires_in": valid_for,
            "scope": "openid https://mail.google.com/", "id_token": id_token(address),
        }),
    )
}

pub struct Setup {
    pub core: Arc<Core>,
    pub keyring: Arc<PocketKeyring>,
    pub recorder: Arc<Recorder>,
    pub service: LoginService,
    pub dir: tempfile::TempDir,
}

/// Ein Kern, bei dem „Google" der nachgeahmte Dienst ist und das Postfach
/// auf `imap`/`smtp` auf diesem Rechner liegt.
pub async fn setup(service: LoginService, username: Option<&str>, imap: u16, smtp: u16) -> Setup {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let keyring = Arc::new(PocketKeyring::default());
    let recorder = Arc::new(Recorder::default());
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        keyring.clone(),
        recorder.clone(),
    )
    .expect("Kern");
    core.replace_provider(Provider::Google, |profile| {
        profile.oauth.id = "test-kennung".into();
        profile.oauth.secret = Some("test-geheimnis".into());
        profile.oauth.token_endpoint = service.address.clone();
        profile.imap = ("localhost".into(), imap);
        profile.smtp = ("localhost".into(), smtp);
        profile.username = username.map(str::to_owned);
    })
    .expect("Ersatz");
    Setup {
        core,
        keyring,
        recorder,
        service,
        dir,
    }
}

impl Setup {
    /// Anfang, Browser und Ende in einem. Der „Browser" stimmt sofort zu.
    pub async fn log_in(&self, account_id: Option<String>) -> Result<mail_core::LoginResult> {
        let start = self
            .core
            .begin_login(
                Provider::Google,
                Provider::Google.redirect(4711),
                account_id,
            )
            .await?;
        self.core
            .finish_login(format!(
                "http://127.0.0.1:4711/?state={}&code=4%2Fcode",
                start.id
            ))
            .await
    }
}

/// Leitet durch und zählt, was der Server schickt.
pub async fn counting_stream(target: u16) -> (u16, Arc<AtomicU64>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("binden");
    let here = listener.local_addr().expect("Adresse").port();
    let counter = Arc::new(AtomicU64::new(0));
    let sum = counter.clone();
    tokio::spawn(async move {
        while let Ok((customer, _)) = listener.accept().await {
            let server = TcpStream::connect(("127.0.0.1", target))
                .await
                .expect("Ziel");
            let (mut from_client, mut to_client) = customer.into_split();
            let (mut from_server, mut to_server) = server.into_split();
            tokio::spawn(async move { tokio::io::copy(&mut from_client, &mut to_server).await });
            let sum = sum.clone();
            tokio::spawn(async move {
                let mut buffer = vec![0; 64 * 1024];
                while let Ok(n @ 1..) = from_server.read(&mut buffer).await {
                    sum.fetch_add(n as u64, Ordering::Relaxed);
                    if to_client.write_all(&buffer[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (here, counter)
}

pub async fn measure(what: &str, bytes: &AtomicU64, work: impl Future<Output = ()>) {
    let before = bytes.load(Ordering::Relaxed);
    let start = Instant::now();
    work.await;
    println!(
        "{what}: {:.0} ms, {:.1} KB",
        start.elapsed().as_secs_f64() * 1e3,
        (bytes.load(Ordering::Relaxed) - before) as f64 / 1024.0
    );
}
