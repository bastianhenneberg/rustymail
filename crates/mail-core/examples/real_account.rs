//! Measuring the core against a real account, read-only (#12010).
//!
//! Always behind `docs/measure/read_only_proxy.py`, which refuses every
//! writing request before it reaches the server; this program on its own
//! calls none either (no flags, moves, drafts, sending, push registration).
//! It contains no mail data: everything it finds goes into files below the
//! data directory the caller names, and the caller keeps them there.
//!
//! ```sh
//! real_account sync    data=DIR access=FILE protocol=jmap|imap port=P out=FILE
//! real_account watch   data=DIR access=FILE port=P log=PROXY_LOG control=DIR out=FILE
//! real_account suggest data=DIR access=FILE port=P ollama=HOST:PORT model=M n=8 reps=3 inbox=30 out=FILE
//! real_account corpus  data=DIR access=FILE port=P n=50 inbox=50 out=CORPUS
//! real_account replay  corpus=CORPUS ollama=HOST:PORT model=M reps=3 out=FILE
//! ```
//!
//! `access` has two lines, `user=` and `password=`. The password is in no
//! output.
//!
//! **suggest** asks the folder suggestion the way the app does from the
//! inbox: all folders except inbox and system folders. The core leaves the
//! folder the thread is in out of the list (`choices`); asked from there the
//! right answer could never be chosen. So the core is asked from the real
//! folder, and the Ollama forwarder in this program replaces system text
//! and schema by the ones for the full list — rebuilt with the public
//! `mail_assistant::request` and checked to be byte-identical to what the
//! core sent before the replacement. The mail text is not touched.
//!
//! **corpus** collects the same requests in a file without asking a model,
//! and who wrote what in which folder; **replay** asks them with the prompt
//! of this build, without the mail server. So one login serves any number
//! of comparisons (#12012). The corpus holds real mail: it stays where the
//! data directory is, and is deleted with it.

use std::collections::HashMap;
use std::io::Write as _;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mail_assistant::{Action, MailContent, Message, NO_FOLDER, YearArchive};
use mail_core::{
    AssistantSource, AuthMethod, ConnectionSettings, Core, CoreConfig, CoreError, Event,
    EventListener, FolderRole, Keyring, MailProtocol, NewAccount, Result, TlsMode,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Default)]
struct PocketKeyring {
    content: Mutex<HashMap<String, String>>,
}

impl Keyring for PocketKeyring {
    fn read(&self, id: String) -> Result<Option<String>> {
        Ok(self.content.lock().unwrap().get(&id).cloned())
    }
    fn write(&self, id: String, secret: String) -> Result<()> {
        self.content.lock().unwrap().insert(id, secret);
        Ok(())
    }
    fn delete(&self, id: String) -> Result<()> {
        self.content.lock().unwrap().remove(&id);
        Ok(())
    }
}

/// Counts what the core reports, per folder.
#[derive(Default)]
struct Counter {
    finished: Mutex<Vec<(String, u32, bool, f64)>>,
}

impl EventListener for Counter {
    fn on_event(&self, event: Event) {
        if let Event::SyncFinished {
            folder_id,
            new_ones,
            changed,
            ..
        } = event
        {
            self.finished
                .lock()
                .unwrap()
                .push((folder_id, new_ones, changed, now_s()));
        }
    }
}

struct Args(HashMap<String, String>);

impl Args {
    fn get(&self, key: &str) -> &str {
        self.0
            .get(key)
            .unwrap_or_else(|| panic!("missing {key}="))
            .as_str()
    }
    fn number(&self, key: &str, default: usize) -> usize {
        self.0
            .get(key)
            .map(|value| value.parse().expect(key))
            .unwrap_or(default)
    }
}

struct Out(std::fs::File);

impl Out {
    fn new(path: &str) -> Self {
        Self(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .expect("out file"),
        )
    }
    fn line(&mut self, value: Value) {
        writeln!(self.0, "{value}").expect("write out");
    }
}

fn access(path: &str) -> (String, String) {
    let text = std::fs::read_to_string(path).expect("access file");
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(&format!("{name}=")))
            .unwrap_or_else(|| panic!("access file without {name}="))
            .trim_end()
            .to_owned()
    };
    (field("user"), field("password"))
}

/// The core with its own data directory and the account in it, created on
/// the first start only.
async fn core_with_account(args: &Args, listener: Arc<Counter>) -> (Arc<Core>, String) {
    let core = Core::new(
        CoreConfig {
            data_dir: args.get("data").to_owned(),
        },
        Arc::new(PocketKeyring::default()),
        listener,
    )
    .expect("core");
    let (user, password) = access(args.get("access"));
    let port: u16 = args.get("port").parse().expect("port");
    let protocol = match args.0.get("protocol").map(String::as_str) {
        Some("imap") => MailProtocol::Imap,
        _ => MailProtocol::Jmap,
    };
    // The keyring lives in memory only: an account from an earlier start
    // would have lost its password. Each start wants a fresh directory.
    assert!(
        core.accounts().await.expect("accounts").is_empty(),
        "data directory already used: give each run its own"
    );
    let account = core
        .create_account(NewAccount {
            sender_name: None,
            label: "Messung".into(),
            address: user.clone(),
            protocol,
            connection: ConnectionSettings {
                host: "127.0.0.1".into(),
                port,
                username: user,
                tls_mode: TlsMode::Tls,
                auth_method: AuthMethod::Password,
                provider: None,
                jmap_session: (protocol == MailProtocol::Jmap)
                    .then(|| format!("http://127.0.0.1:{port}/.well-known/jmap")),
                // Never used: nothing is sent.
                smtp_host: Some("127.0.0.1".into()),
                smtp_port: Some(1),
            },
            secret: password,
        })
        .await
        .expect("account");
    (core, account)
}

fn stop_on_refused_login(error: &CoreError) {
    if matches!(error, CoreError::LoginRejected { .. }) {
        eprintln!("LOGIN REFUSED — stopping, no retry");
        std::process::exit(3);
    }
}

#[tokio::main]
async fn main() {
    mail_proto::test_net::allow_host("127.0.0.1");
    let mut raw = std::env::args().skip(1);
    let mode = raw.next().expect("mode");
    let args = Args(
        raw.filter_map(|pair| {
            pair.split_once('=')
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
        })
        .collect(),
    );
    match mode.as_str() {
        "sync" => sync(&args).await,
        "watch" => watch(&args).await,
        "suggest" => suggest(&args).await,
        "corpus" => corpus(&args).await,
        "replay" => replay(&args).await,
        other => panic!("unknown mode {other}"),
    }
}

// ---------------------------------------------------------------------------
// sync
// ---------------------------------------------------------------------------

async fn sync(args: &Args) {
    let listener = Arc::new(Counter::default());
    let (core, account) = core_with_account(args, listener.clone()).await;
    let mut out = Out::new(args.get("out"));

    let started = Instant::now();
    match core.check_connection(account.clone()).await {
        Ok(health) => out.line(json!({"step": "check", "health": format!("{health:?}"),
            "ms": started.elapsed().as_millis()})),
        Err(error) => {
            stop_on_refused_login(&error);
            panic!("check: {error}");
        }
    }

    for run in ["first", "backfill", "second"] {
        if run == "backfill" {
            if args.number("backfill", 1) == 0 {
                continue;
            }
            // Everything older, as if someone scrolled every folder to its end.
            let run_started = Instant::now();
            let folders = core.folders(account.clone()).await.expect("folders");
            let mut requests = 0;
            for folder in &folders {
                let folder_started = Instant::now();
                let mut added = 0;
                let mut rounds = 0;
                let mut error = None;
                loop {
                    rounds += 1;
                    match core.backfill_older(folder.id.clone()).await {
                        Ok(result) => {
                            added += result.new_ones;
                            if !result.more_at_server || result.new_ones == 0 || rounds >= 500 {
                                break;
                            }
                        }
                        Err(failure) => {
                            stop_on_refused_login(&failure);
                            error = Some(failure.to_string());
                            break;
                        }
                    }
                }
                requests += rounds;
                out.line(
                    json!({"step": "backfill", "folder": folder.path, "total": folder.total,
                    "added": added, "rounds": rounds, "ms": folder_started.elapsed().as_millis(),
                    "error": error}),
                );
            }
            out.line(json!({"step": "run", "run": "backfill", "rounds": requests,
                "ms": run_started.elapsed().as_millis()}));
            continue;
        }
        let run_started = Instant::now();
        let folders = match core.folders(account.clone()).await {
            Ok(folders) => folders,
            Err(error) => {
                stop_on_refused_login(&error);
                panic!("folders: {error}");
            }
        };
        let folders_ms = run_started.elapsed().as_millis();
        let mut failed = 0;
        for folder in &folders {
            let folder_started = Instant::now();
            let folder_from = now_s();
            let result = core.sync(folder.id.clone()).await;
            if let Err(error) = &result {
                stop_on_refused_login(error);
                failed += 1;
            }
            let new_ones: u32 = listener
                .finished
                .lock()
                .unwrap()
                .iter()
                .filter(|(id, _, _, at)| *id == folder.id && *at >= folder_from)
                .map(|(_, new, _, _)| new)
                .sum();
            out.line(json!({
                "step": "folder", "run": run, "folder": folder.path, "role": format!("{:?}", folder.role),
                "total": folder.total, "ms": folder_started.elapsed().as_millis(),
                "new_ones": new_ones, "ok": result.is_ok(),
                "error": result.err().map(|error| error.to_string()),
            }));
        }
        out.line(json!({"step": "run", "run": run, "folders": folders.len(),
            "folders_ms": folders_ms, "failed": failed,
            "ms": run_started.elapsed().as_millis()}));
    }

    // What the button "sync account" does, on the now known folders.
    let account_started = Instant::now();
    let result = core.sync_account(account.clone()).await;
    out.line(
        json!({"step": "run", "run": "sync_account", "ok": result.is_ok(),
        "ms": account_started.elapsed().as_millis()}),
    );

    // What is here now, per folder.
    let folders = core.folders(account.clone()).await.expect("folders");
    for folder in &folders {
        let mut local = 0usize;
        let mut cursor = None;
        loop {
            let page = core
                .threads(folder.id.clone(), cursor, 500)
                .await
                .expect("threads");
            local += page
                .rows
                .iter()
                .map(|row| row.count as usize)
                .sum::<usize>();
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        out.line(
            json!({"step": "local", "folder": folder.path, "total": folder.total,
            "local_messages": local}),
        );
    }
}

// ---------------------------------------------------------------------------
// watch
// ---------------------------------------------------------------------------

/// Lines of the proxy log from `from` on that match.
fn proxy_events(log: &str, from: f64, matches: impl Fn(&Value) -> bool) -> Vec<f64> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|event| event["t"].as_f64().is_some_and(|t| t >= from) && matches(event))
        .filter_map(|event| event["t"].as_f64())
        .collect()
}

fn now_s() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
}

fn push_opened(event: &Value) -> bool {
    event["path_kind"] == "eventsource" && event["opened"] == true
}

/// Waits until the proxy has seen a push connection open after `from`.
async fn wait_for_push(log: &str, from: f64, at_most: Duration) -> Option<f64> {
    let started = Instant::now();
    while started.elapsed() < at_most {
        if let Some(t) = proxy_events(log, from, push_opened).first() {
            return Some(t - from);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    None
}

fn touch(control: &str, name: &str) {
    std::fs::write(format!("{control}/{name}"), b"").expect("control file");
}

async fn watch(args: &Args) {
    let listener = Arc::new(Counter::default());
    let (core, account) = core_with_account(args, listener.clone()).await;
    let mut out = Out::new(args.get("out"));
    let log = args.get("log");
    let control = args.get("control");
    if let Err(error) = core.check_connection(account.clone()).await {
        stop_on_refused_login(&error);
        panic!("check: {error}");
    }
    // The inbox once, as when the window opens.
    let folders = core.folders(account.clone()).await.expect("folders");
    let inbox = folders
        .iter()
        .find(|folder| folder.role == FolderRole::Inbox)
        .expect("inbox")
        .id
        .clone();

    let from = now_s();
    let watch = core.clone().watch(account.clone()).await.expect("watch");
    watch.show_folder(Some(inbox));
    let ready = wait_for_push(log, from, Duration::from_secs(120)).await;
    out.line(json!({"step": "push_ready", "s": ready}));

    // 1. The connection drops: every open connection closed by the proxy.
    for attempt in 0..3 {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let from = now_s();
        touch(control, "cut");
        let back = wait_for_push(log, from, Duration::from_secs(400)).await;
        out.line(json!({"step": "cut", "attempt": attempt, "s": back}));
    }

    // 2. A connection hangs: cut, and new ones get no answer for 20 s.
    //    Then the network is back. Without a nudge, and with one.
    for nudge in [false, true] {
        tokio::time::sleep(Duration::from_secs(5)).await;
        touch(control, "hang");
        touch(control, "cut");
        tokio::time::sleep(Duration::from_secs(20)).await;
        std::fs::remove_file(format!("{control}/hang")).expect("hang off");
        let from = now_s();
        if nudge {
            watch.nudge();
        }
        let back = wait_for_push(log, from, Duration::from_secs(400)).await;
        out.line(json!({"step": "hang", "nudge": nudge, "s": back}));
    }

    // 3. Mail that arrives on its own while listening (nothing is filed by
    //    this program): from the server's push to the synced list.
    let from = now_s();
    let quiet = Duration::from_secs(args.number("listen_s", 600) as u64);
    tokio::time::sleep(quiet).await;
    let arrivals: Vec<f64> = listener
        .finished
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, new, _, at)| *new > 0 && *at >= from)
        .map(|(_, _, _, at)| *at)
        .collect();
    let chunks = proxy_events(log, from, |event| {
        event["path_kind"] == "eventsource" && event["chunk"].is_number()
    });
    let delays: Vec<f64> = arrivals
        .iter()
        .filter_map(|at| {
            // The log is in time order: the latest push before the sync.
            chunks
                .iter()
                .rev()
                .find(|chunk| *chunk <= at)
                .map(|chunk| at - chunk)
        })
        .collect();
    out.line(json!({"step": "listened", "s": quiet.as_secs(),
        "syncs_with_new": arrivals.len(), "push_to_list_s": delays}));
    watch.stop();
}

// ---------------------------------------------------------------------------
// suggest
// ---------------------------------------------------------------------------

/// What the forwarder does with the next request.
#[derive(Default)]
struct Forwarder {
    /// The full list, as the core sends it for a thread in the inbox.
    full: Option<Vec<String>>,
    /// What came back for the last request.
    last: Option<Answer>,
    /// Answer "none fits" without asking a model, and keep the request.
    capture: bool,
    captured: Option<Value>,
}

#[derive(Debug, Clone)]
struct Answer {
    /// The folder missing from the core's list: where the thread really is.
    truth: Option<String>,
    rebuilt_identical: bool,
    rewritten: bool,
    content: Option<String>,
    ms: u128,
}

fn dummy_mail() -> MailContent {
    MailContent {
        messages: vec![Message {
            sender_name: None,
            sender_address: "a@example.com".into(),
            date_ms: 0,
            subject: "x".into(),
            text: "x".into(),
            quoted: String::new(),
            from_me: false,
            attachments: Vec::new(),
        }],
    }
}

/// The list in the schema of a folder request, without "none fits".
fn schema_list(format: &Value) -> Option<Vec<String>> {
    Some(
        format["properties"]["ordner"]["enum"]
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .filter(|name| *name != NO_FOLDER)
            .map(str::to_owned)
            .collect(),
    )
}

/// The marker id of a request: 32 hex digits in the user message.
fn marker_id(user: &str) -> Option<String> {
    let start = user.find("<<<MAIL-")? + "<<<MAIL-".len();
    let id = user.get(start..start + 32)?;
    id.chars()
        .all(|c| c.is_ascii_hexdigit())
        .then(|| id.to_owned())
}

/// Rewrites one request body. Returns the body to send and what is known.
fn rewrite(body: &[u8], forwarder: &mut Forwarder) -> (Vec<u8>, Answer) {
    let mut answer = Answer {
        truth: None,
        rebuilt_identical: false,
        rewritten: false,
        content: None,
        ms: 0,
    };
    let Ok(mut payload) = serde_json::from_slice::<Value>(body) else {
        return (body.to_vec(), answer);
    };
    let system = payload["messages"][0]["content"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let user = payload["messages"][1]["content"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let (Some(list), Some(id)) = (schema_list(&payload["format"]), marker_id(&user)) else {
        return (body.to_vec(), answer);
    };
    let rebuild = |names: &[String]| {
        mail_assistant::request(
            &Action::Folder {
                archive: None,
                folder: names.to_vec(),
            },
            &dummy_mail(),
            &id,
        )
        .expect("request")
    };
    // The core's own request must come out of the public builder exactly.
    let own = rebuild(&list);
    answer.rebuilt_identical = own.system == system && own.schema == payload["format"];
    let full = forwarder.full.get_or_insert_with(|| list.clone()).clone();
    let missing: Vec<&String> = full.iter().filter(|name| !list.contains(name)).collect();
    if missing.len() == 1 && full.len() == list.len() + 1 && answer.rebuilt_identical {
        answer.truth = Some(missing[0].clone());
        let replacement = rebuild(&full);
        payload["messages"][0]["content"] = json!(replacement.system);
        payload["format"] = replacement.schema;
        answer.rewritten = true;
    }
    (payload.to_string().into_bytes(), answer)
}

async fn read_request(stream: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let mut data = Vec::new();
    let mut buffer = [0u8; 65536];
    let header_end = loop {
        let read = stream.read(&mut buffer).await.ok()?;
        if read == 0 {
            return None;
        }
        data.extend_from_slice(&buffer[..read]);
        if let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
    };
    let head = String::from_utf8_lossy(&data[..header_end]).into_owned();
    let length: usize = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().ok())?
        })
        .unwrap_or(0);
    while data.len() < header_end + length {
        let read = stream.read(&mut buffer).await.ok()?;
        if read == 0 {
            return None;
        }
        data.extend_from_slice(&buffer[..read]);
    }
    let request_line = head.lines().next().unwrap_or_default().to_owned();
    Some((request_line, data[header_end..header_end + length].to_vec()))
}

/// Body of a response read to the end, chunked or not.
fn response_body(raw: &[u8]) -> (String, Vec<u8>) {
    let Some(end) = raw.windows(4).position(|window| window == b"\r\n\r\n") else {
        return (String::new(), Vec::new());
    };
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut body = raw[end + 4..].to_vec();
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        let mut decoded = Vec::new();
        let mut rest = &body[..];
        while let Some(line_end) = rest.windows(2).position(|window| window == b"\r\n") {
            let size = usize::from_str_radix(
                String::from_utf8_lossy(&rest[..line_end])
                    .split(';')
                    .next()
                    .unwrap_or("0")
                    .trim(),
                16,
            )
            .unwrap_or(0);
            if size == 0 {
                break;
            }
            let start = line_end + 2;
            decoded.extend_from_slice(&rest[start..start + size]);
            rest = &rest[start + size + 2..];
        }
        body = decoded;
    }
    let status = head.lines().next().unwrap_or_default().to_owned();
    (status, body)
}

async fn forward(
    mut client: TcpStream,
    upstream: String,
    forwarder: Arc<Mutex<Forwarder>>,
) -> Option<()> {
    let (request_line, body) = read_request(&mut client).await?;
    let path = request_line.split(' ').nth(1).unwrap_or("/").to_owned();
    let verb = request_line.split(' ').next().unwrap_or("GET").to_owned();
    let (body, mut answer) = if path == "/api/chat" {
        rewrite(&body, &mut forwarder.lock().unwrap())
    } else {
        (
            body,
            Answer {
                truth: None,
                rebuilt_identical: false,
                rewritten: false,
                content: None,
                ms: 0,
            },
        )
    };
    let capture = path == "/api/chat" && forwarder.lock().unwrap().capture;
    if capture {
        let content = json!({"art": "", "kategorie": "Anderes", "ordner": NO_FOLDER}).to_string();
        let response = json!({"message": {"role": "assistant", "content": content},
            "done": true, "done_reason": "stop"})
        .to_string();
        {
            let mut forwarder = forwarder.lock().unwrap();
            forwarder.captured = serde_json::from_slice(&body).ok();
            forwarder.last = Some(answer);
        }
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
            response.len()
        );
        client.write_all(reply.as_bytes()).await.ok()?;
        return client.shutdown().await.ok();
    }
    let started = Instant::now();
    let mut server = TcpStream::connect(&upstream).await.ok()?;
    let head = format!(
        "{verb} {path} HTTP/1.1\r\nHost: {upstream}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    server.write_all(head.as_bytes()).await.ok()?;
    server.write_all(&body).await.ok()?;
    let mut raw = Vec::new();
    server.read_to_end(&mut raw).await.ok()?;
    answer.ms = started.elapsed().as_millis();
    let (status, response) = response_body(&raw);
    if path == "/api/chat" {
        answer.content = serde_json::from_slice::<Value>(&response)
            .ok()
            .and_then(|value| value["message"]["content"].as_str().map(str::to_owned));
        forwarder.lock().unwrap().last = Some(answer);
    }
    let status_code = status.split(' ').nth(1).unwrap_or("502");
    let reply = format!(
        "HTTP/1.1 {status_code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        response.len()
    );
    client.write_all(reply.as_bytes()).await.ok()?;
    client.write_all(&response).await.ok()?;
    client.shutdown().await.ok()
}

async fn start_forwarder(upstream: String) -> (u16, Arc<Mutex<Forwarder>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let forwarder = Arc::new(Mutex::new(Forwarder::default()));
    let shared = forwarder.clone();
    tokio::spawn(async move {
        loop {
            let Ok((client, _)) = listener.accept().await else {
                continue;
            };
            tokio::spawn(forward(client, upstream.clone(), shared.clone()));
        }
    });
    (port, forwarder)
}

/// The final folder as the core decides it, with the full list.
fn decided(
    full: &[String],
    date_ms: i64,
    content: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    let kind = serde_json::from_str::<Value>(content.trim())
        .ok()
        .and_then(|value| value["kategorie"].as_str().map(str::to_owned));
    let raw_folder = serde_json::from_str::<Value>(content.trim())
        .ok()
        .and_then(|value| value["ordner"].as_str().map(str::to_owned));
    let action = Action::Folder {
        archive: YearArchive::find(&archives(full), full, mail_assistant::utc_year(date_ms)),
        folder: full.to_vec(),
    };
    match mail_assistant::validate(&action, content) {
        Ok(suggestion) => (suggestion.folder, kind, raw_folder),
        Err(error) => (Some(format!("<unusable: {error}>")), kind, raw_folder),
    }
}

/// Which folders the core takes for an archive: rebuilt from the names, it
/// asks for the role as well. Without years in it an archive does not count.
fn archives(full: &[String]) -> Vec<String> {
    full.iter()
        .filter(|name| {
            let info = mail_proto::Folder {
                path: (*name).clone(),
                name: name.rsplit(" / ").next().unwrap_or(name).to_owned(),
                delimiter: '/',
                parent: None,
                total: 0,
                unread: 0,
                role: None,
                uidvalidity: None,
                highestmodseq: None,
            };
            mail_proto::role::folder_with_role(&[info], "archive").is_some()
        })
        .cloned()
        .collect()
}

async fn suggest(args: &Args) {
    let listener = Arc::new(Counter::default());
    let (core, account) = core_with_account(args, listener).await;
    let mut out = Out::new(args.get("out"));
    let (port, forwarder) = start_forwarder(args.get("ollama").to_owned()).await;
    core.assistant_configure(AssistantSource::Ollama {
        address: format!("http://127.0.0.1:{port}"),
        model: args.get("model").to_owned(),
    })
    .expect("assistant");
    core.assistant_grant_consent(account.clone(), true)
        .expect("consent");

    let n = args.number("n", 8) as u32;
    let reps = args.number("reps", 3);
    let inbox_count = args.number("inbox", 30) as u32;

    let folders = match core.folders(account.clone()).await {
        Ok(folders) => folders,
        Err(error) => {
            stop_on_refused_login(&error);
            panic!("folders: {error}");
        }
    };
    let inbox = folders
        .iter()
        .find(|folder| folder.role == FolderRole::Inbox)
        .expect("inbox")
        .clone();

    let ask = async |folder_id: &str, thread_id: &str| {
        forwarder.lock().unwrap().last = None;
        let started = Instant::now();
        let result = core
            .assistant_suggest_folder(folder_id.to_owned(), thread_id.to_owned())
            .await;
        let answer = forwarder.lock().unwrap().last.clone();
        (result, answer, started.elapsed().as_millis())
    };

    // The inbox first: it gives the full list, and the check that the
    // rebuilt request is the core's own.
    if let Err(error) = core.sync(inbox.id.clone()).await {
        stop_on_refused_login(&error);
        panic!("inbox: {error}");
    }
    let page = core
        .threads(inbox.id.clone(), None, inbox_count)
        .await
        .expect("inbox threads");
    for (index, row) in page.rows.iter().enumerate() {
        let (result, answer, ms) = ask(&inbox.id, &row.thread_id).await;
        let full = forwarder.lock().unwrap().full.clone().unwrap_or_default();
        let (folder, kind, _) = answer
            .as_ref()
            .and_then(|answer| answer.content.as_deref())
            .map(|content| decided(&full, row.last_message_at, content))
            .unwrap_or((None, None, None));
        out.line(json!({
            "step": "inbox", "index": index, "ms": ms,
            "core": match &result { Ok(Some(s)) => json!(s.name), Ok(None) => json!(null), Err(e) => json!(format!("<error: {e}>")) },
            "replayed": folder, "kind": kind,
            "rebuilt_identical": answer.as_ref().map(|a| a.rebuilt_identical),
            "rewritten": answer.as_ref().map(|a| a.rewritten),
            "model_ms": answer.as_ref().map(|a| a.ms),
        }));
    }
    let full = forwarder.lock().unwrap().full.clone().unwrap_or_default();
    out.line(json!({"step": "full_list", "count": full.len(), "names": full}));

    for folder in &folders {
        if matches!(
            folder.role,
            FolderRole::Inbox
                | FolderRole::Sent
                | FolderRole::Drafts
                | FolderRole::Trash
                | FolderRole::Spam
                | FolderRole::Snoozed
        ) {
            continue;
        }
        // Each run has its own fresh directory: read the folder first.
        if let Err(error) = core.sync(folder.id.clone()).await {
            stop_on_refused_login(&error);
        }
        let page = core
            .threads(folder.id.clone(), None, n)
            .await
            .expect("threads");
        for (index, row) in page.rows.iter().enumerate() {
            for rep in 0..reps {
                let (result, answer, ms) = ask(&folder.id, &row.thread_id).await;
                let Some(answer) = answer else {
                    out.line(
                        json!({"step": "folder", "folder": folder.path, "index": index, "rep": rep,
                        "no_request": true,
                        "core": result.err().map(|e| e.to_string())}),
                    );
                    break;
                };
                if !answer.rewritten {
                    // Not in the list even for the inbox: nothing to compare.
                    out.line(
                        json!({"step": "folder", "folder": folder.path, "index": index,
                        "not_choosable": true, "rebuilt_identical": answer.rebuilt_identical}),
                    );
                    break;
                }
                let (decision, kind, raw_folder) = answer
                    .content
                    .as_deref()
                    .map(|content| decided(&full, row.last_message_at, content))
                    .unwrap_or((None, None, None));
                out.line(json!({
                    "step": "folder", "folder": folder.path, "truth": answer.truth,
                    "index": index, "rep": rep, "ms": ms, "model_ms": answer.ms,
                    "decided": decision, "raw_folder": raw_folder, "kind": kind,
                    "hit": decision.as_deref() == answer.truth.as_deref(),
                    "rebuilt_identical": answer.rebuilt_identical,
                }));
            }
        }
    }
}

/// Whether mail in this folder was put there by a person, as far as the
/// role tells.
fn filed_by_hand(role: &FolderRole) -> bool {
    matches!(role, FolderRole::Archive | FolderRole::Other)
}

async fn corpus(args: &Args) {
    let (core, account) = core_with_account(args, Arc::new(Counter::default())).await;
    let mut out = Out::new(args.get("out"));
    let (port, forwarder) = start_forwarder(String::new()).await;
    forwarder.lock().unwrap().capture = true;
    core.assistant_configure(AssistantSource::Ollama {
        address: format!("http://127.0.0.1:{port}"),
        model: "none".into(),
    })
    .expect("assistant");
    core.assistant_grant_consent(account.clone(), true)
        .expect("consent");
    let folders = match core.folders(account.clone()).await {
        Ok(folders) => folders,
        Err(error) => {
            stop_on_refused_login(&error);
            panic!("folders: {error}");
        }
    };
    let inbox = folders
        .iter()
        .find(|folder| folder.role == FolderRole::Inbox)
        .expect("inbox");
    // The inbox first: it gives the full list.
    let order =
        std::iter::once(inbox).chain(folders.iter().filter(|folder| filed_by_hand(&folder.role)));
    for folder in order {
        if let Err(error) = core.sync(folder.id.clone()).await {
            stop_on_refused_login(&error);
            panic!("sync: {error}");
        }
        let from_inbox = folder.id == inbox.id;
        let n = args.number(if from_inbox { "inbox" } else { "n" }, 50);
        let page = core
            .threads(folder.id.clone(), None, 200)
            .await
            .expect("threads");
        for (index, row) in page.rows.iter().enumerate() {
            {
                let mut forwarder = forwarder.lock().unwrap();
                forwarder.last = None;
                forwarder.captured = None;
            }
            let mut error = None;
            if index < n {
                error = core
                    .assistant_suggest_folder(folder.id.clone(), row.thread_id.clone())
                    .await
                    .err()
                    .map(|error| error.to_string());
            }
            let messages = core
                .thread(folder.id.clone(), row.thread_id.clone())
                .await
                .expect("thread");
            let (answer, payload, full) = {
                let forwarder = forwarder.lock().unwrap();
                (
                    forwarder.last.clone(),
                    forwarder.captured.clone(),
                    forwarder.full.clone(),
                )
            };
            out.line(json!({
                "folder": folder.path, "inbox": from_inbox, "index": index, "full": full,
                "truth": answer.as_ref().and_then(|answer| answer.truth.clone()),
                "identical": answer.as_ref().map(|answer| answer.rebuilt_identical),
                "payload": payload, "error": error,
                "messages": messages.iter().map(|message| json!({
                    "from": message.from.address, "from_me": message.from_me,
                    "sent_at": message.sent_at, "subject": message.subject,
                })).collect::<Vec<_>>(),
            }));
        }
    }
}

/// Asks every request of a corpus with system text and schema of this build.
async fn replay(args: &Args) {
    let address = args.get("ollama");
    let client = TcpClient(address.to_owned());
    let mut out = Out::new(args.get("out"));
    let text = std::fs::read_to_string(args.get("corpus")).expect("corpus");
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).expect("line");
        let mut payload = case["payload"].clone();
        let (Some(user), Some(full)) = (
            payload["messages"][1]["content"].as_str(),
            schema_list(&payload["format"]),
        ) else {
            continue;
        };
        let id = marker_id(user).expect("marker");
        let request = mail_assistant::request(
            &Action::Folder {
                archive: None,
                folder: full.clone(),
            },
            &dummy_mail(),
            &id,
        )
        .expect("request");
        payload["messages"][0]["content"] = json!(request.system);
        payload["format"] = request.schema;
        payload["model"] = json!(args.get("model"));
        let date_ms = case["messages"]
            .as_array()
            .and_then(|messages| messages.last()?["sent_at"].as_i64())
            .unwrap_or_default();
        for rep in 0..args.number("reps", 3) {
            let content = client.chat(&payload).await.unwrap_or_default();
            let (decided, kind, raw_folder) = decided(&full, date_ms, &content);
            out.line(json!({
                "inbox": case["inbox"], "truth": case["truth"], "index": case["index"],
                "rep": rep, "decided": decided, "raw_folder": raw_folder, "kind": kind,
                "content": content,
            }));
        }
    }
}

struct TcpClient(String);

impl TcpClient {
    /// The text of one answer of Ollama's `/api/chat`.
    async fn chat(&self, payload: &Value) -> Option<String> {
        let body = payload.to_string();
        let mut server = TcpStream::connect(&self.0).await.ok()?;
        let head = format!(
            "POST /api/chat HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.0,
            body.len()
        );
        server.write_all(head.as_bytes()).await.ok()?;
        server.write_all(body.as_bytes()).await.ok()?;
        let mut raw = Vec::new();
        server.read_to_end(&mut raw).await.ok()?;
        let (_, response) = response_body(&raw);
        serde_json::from_slice::<Value>(&response).ok()?["message"]["content"]
            .as_str()
            .map(str::to_owned)
    }
}
