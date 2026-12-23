//! The callback from the browser (RFC 8252 §7.3): a listener on the device
//! itself that accepts exactly one response.
//!
//! **The same for all three shells.** Desktop, Android and iOS send the
//! provider to `http://localhost:<port>` (Microsoft) or
//! `http://127.0.0.1:<port>` (Google) — that way ONE registration is enough
//! for both, and with Microsoft nobody has to enter a redirect for every
//! platform. A custom address scheme for the phones would not work with
//! Google anyway any more: Google has switched it off for Android clients.
//!
//! The difference lies only in the response to the browser. The desktop
//! shows a page "Zurück zu RustyMail". On the phone the listener redirects
//! to an address of the app (`back`): that brings it to the front or ends
//! the `ASWebAuthenticationSession`. This address contains nothing of the
//! login — at that point the listener already has the code, and a foreign
//! app with the same scheme would get nothing.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener as StdListener};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::error::{CoreError, Result};
use crate::login::BrowserLogin;
use crate::registration::{LOGIN_TIMEOUT, Provider};

/// How long a connection may stay silent. Browsers like to open one in
/// reserve over which nothing ever comes.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(10);

/// The listener does not read longer requests. A code including `state` is
/// at most a few kilobytes.
const MAX_REQUEST: usize = 32 * 1024;

/// How often a lost listener is bound again before the wait gives up.
/// iOS may collect the sockets of an app resting in the background; when
/// it comes back, it listens again on the SAME port — the redirect at the
/// provider carries it.
const MAX_REBINDS: u32 = 30;

/// The head of the page, in the app's language (`lang`).
fn page_header() -> String {
    format!(
        "<!doctype html><html lang=\"{}\"><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width\">\
         <title>RustyMail</title><style>body{{font:16px system-ui,sans-serif;display:grid;\
         place-content:center;min-height:90vh;text-align:center;color-scheme:light dark}}</style>",
        mail_texts::language().code()
    )
}

/// The listener for one login.
#[derive(Debug)]
#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct LoopbackListener {
    listener: Mutex<Listener>,
    port: u16,
    /// Where the browser is redirected after the callback; `None` shows the
    /// page instead.
    back: Option<String>,
    cancellation: watch::Sender<bool>,
}

#[derive(Debug)]
struct Listener {
    v4: StdListener,
    /// Browsers often resolve `localhost` (Microsoft) to `::1` first. Missing
    /// when the device has no IPv6 — then there is nothing to hear there either.
    v6: Option<StdListener>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl LoopbackListener {
    /// Listens on a free port, reachable only from the device itself.
    ///
    /// `back`: the address of the app the browser should go on to afterwards
    /// (phone). Without it, the browser gets a page asking to go back to the
    /// app (desktop).
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn open(back: Option<String>) -> Result<Arc<Self>> {
        let no_port = |error: std::io::Error| CoreError::InvalidInput {
            reason: mail_texts::login_no_free_port(error),
        };
        let mut attempts = 0;
        let (listener, port) = loop {
            let v4 = StdListener::bind((Ipv4Addr::LOCALHOST, 0))
                .and_then(non_blocking)
                .map_err(no_port)?;
            let port = v4.local_addr().map_err(no_port)?.port();
            match bind_v6(port) {
                Ok(v6) => break (Listener { v4, v6 }, port),
                // On the other side the port belongs to someone else. Leaving
                // the code to them would be wrong — so a new port.
                Err(error) if attempts < 20 => {
                    tracing::debug!(%error, port, "::1 in use — new port");
                    attempts += 1;
                }
                Err(error) => return Err(no_port(error)),
            }
        };
        Ok(Arc::new(Self {
            listener: Mutex::new(listener),
            port,
            back,
            cancellation: watch::channel(false).0,
        }))
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The redirect that `Core::begin_login` needs for `provider`.
    pub fn redirect(&self, provider: Provider) -> String {
        provider.redirect(self.port)
    }

    /// Waits for the callback for `login` and returns its address — for
    /// `Core::finish_login`. Everything else, a wrong `state`, a request for
    /// an icon, gets a rejection, and the wait goes on.
    ///
    /// Ends after a quarter of an hour (that is how long the login is valid
    /// in the core, too) or with `cancel` as `CoreError::InvalidInput`.
    pub async fn wait(&self, login: BrowserLogin) -> Result<String> {
        let mut cancellation = self.cancellation.subscribe();
        let cancelled = async move {
            // The sender lives as long as `self`; an error would mean there is
            // nobody left who could cancel.
            let _ = cancellation.wait_for(|granted| *granted).await;
        };
        tokio::select! {
            result = tokio::time::timeout(LOGIN_TIMEOUT, self.listen(login)) => {
                result.unwrap_or_else(|_| Err(CoreError::Unreachable {
                    reason: mail_texts::login_no_answer().into(),
                }))
            }
            () = cancelled => Err(CoreError::InvalidInput {
                reason: mail_texts::login_cancelled().into(),
            }),
        }
    }

    /// Ends a running `wait` (and every later one).
    pub fn cancel(&self) {
        self.cancellation.send_replace(true);
    }
}

impl LoopbackListener {
    async fn listen(&self, login: BrowserLogin) -> Result<String> {
        let login = Arc::new(login);
        let (done, mut callback) = tokio::sync::mpsc::channel(1);
        let mut rebound = 0;
        loop {
            let (v4, v6) = self.tokio_listener()?;
            let error = loop {
                let (stream, _) = tokio::select! {
                    address = callback.recv() => {
                        // The sender lives in this function, `None` cannot happen.
                        if let Some(address) = address {
                            return Ok(address);
                        }
                        continue;
                    }
                    connection = v4.accept() => match connection {
                        Ok(connection) => connection,
                        Err(error) => break error,
                    },
                    connection = async {
                        match &v6 {
                            Some(v6) => v6.accept().await,
                            None => std::future::pending().await,
                        }
                    } => match connection {
                        Ok(connection) => connection,
                        Err(error) => break error,
                    },
                };
                let (done, login) = (done.clone(), login.clone());
                let (port, back) = (self.port, self.back.clone());
                tokio::spawn(async move {
                    let served = tokio::time::timeout(
                        CONNECTION_TIMEOUT,
                        serve(stream, port, &login, back.as_deref()),
                    )
                    .await;
                    if let Ok(Some(address)) = served {
                        let _ = done.send(address).await;
                    }
                });
            };
            rebound += 1;
            if rebound > MAX_REBINDS {
                return Err(CoreError::Unreachable {
                    reason: mail_texts::login_return_unheard(error),
                });
            }
            tracing::warn!(%error, port = self.port, "listener lost — rebinding");
            tokio::time::sleep(Duration::from_millis(500)).await;
            if let Err(error) = self.rebind() {
                tracing::warn!(%error, port = self.port, "rebinding failed");
            }
        }
    }

    /// The listeners for tokio. Copies of the sockets: a second `wait` and
    /// a `rebind` still need the originals.
    fn tokio_listener(&self) -> Result<(TcpListener, Option<TcpListener>)> {
        let listener = self.listener.lock().map_err(|_| CoreError::Store {
            reason: mail_texts::reason_lock_poisoned_return().into(),
        })?;
        let convert = |std: &StdListener| -> std::io::Result<TcpListener> {
            TcpListener::from_std(std.try_clone()?)
        };
        let not_listening = |error: std::io::Error| CoreError::Unreachable {
            reason: mail_texts::login_return_unheard(error),
        };
        let v4 = convert(&listener.v4).map_err(not_listening)?;
        let v6 = match &listener.v6 {
            Some(v6) => Some(convert(v6).map_err(not_listening)?),
            None => None,
        };
        Ok((v4, v6))
    }

    /// Binds both listeners again on the same port.
    fn rebind(&self) -> std::io::Result<()> {
        let v4 = non_blocking(StdListener::bind((Ipv4Addr::LOCALHOST, self.port))?)?;
        let v6 = bind_v6(self.port)?;
        if let Ok(mut listener) = self.listener.lock() {
            *listener = Listener { v4, v6 };
        }
        Ok(())
    }
}

fn non_blocking(listener: StdListener) -> std::io::Result<StdListener> {
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// `::1` on `port`. Without IPv6 on the device `Ok(None)`; in use is an
/// error.
fn bind_v6(port: u16) -> std::io::Result<Option<StdListener>> {
    match StdListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port))) {
        Ok(v6) => Ok(Some(non_blocking(v6)?)),
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => Err(error),
        Err(error) => {
            tracing::debug!(%error, "no IPv6 — the listener listens only on 127.0.0.1");
            Ok(None)
        }
    }
}

/// Reads a request and answers it. The address is returned only AFTER the
/// response, so that the browser still gets its page.
async fn serve(
    mut stream: TcpStream,
    port: u16,
    login: &BrowserLogin,
    back: Option<&str>,
) -> Option<String> {
    let mut request = Vec::new();
    let mut buffer = [0u8; 4096];
    while !request.windows(4).any(|piece| piece == b"\r\n\r\n") {
        let read = stream.read(&mut buffer).await.ok()?;
        if read == 0 || request.len() > MAX_REQUEST {
            return None;
        }
        request.extend_from_slice(&buffer[..read]);
    }
    let text = String::from_utf8_lossy(&request);
    let address = text
        .strip_prefix("GET /")
        .and_then(|rest| rest.split(' ').next())
        .map(|path| format!("http://127.0.0.1:{port}/{path}"))
        .filter(|address| login.is_meant(address));

    let (status, next, page) = match (&address, back) {
        (None, _) => ("404 Not Found", String::new(), String::new()),
        (Some(_), None) => (
            "200 OK",
            String::new(),
            format!(
                "{}<h1>{}</h1><p>{}</p>",
                page_header(),
                html_escape(mail_texts::login_page_back()),
                html_escape(mail_texts::login_page_continue())
            ),
        ),
        (Some(_), Some(back)) => {
            let target = html_escape(back);
            (
                "302 Found",
                format!("location: {}\r\n", back.replace(['\r', '\n'], "")),
                format!(
                    "{}<h1>{}</h1><p><a href=\"{target}\">{}</a></p>",
                    page_header(),
                    html_escape(mail_texts::login_page_signed_in()),
                    html_escape(mail_texts::login_page_back())
                ),
            )
        }
    };
    let response = format!(
        "HTTP/1.1 {status}\r\n{next}content-type: text/html; charset=utf-8\r\n\
         content-length: {}\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\n\
         connection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
    address
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login() -> BrowserLogin {
        BrowserLogin {
            address: String::new(),
            id: "richtig".into(),
        }
    }

    async fn call(target: (std::net::IpAddr, u16), path: &str) -> String {
        let mut stream = TcpStream::connect(target).await.expect("connection");
        stream
            .write_all(format!("GET {path} HTTP/1.1\r\nhost: x\r\n\r\n").as_bytes())
            .await
            .expect("request");
        let mut response = String::new();
        stream
            .read_to_string(&mut response)
            .await
            .expect("response");
        response
    }

    fn target(loopback: &LoopbackListener) -> (std::net::IpAddr, u16) {
        (Ipv4Addr::LOCALHOST.into(), loopback.port())
    }

    #[tokio::test]
    async fn takes_the_callback_and_rejects_a_wrong_state() {
        let loopback = LoopbackListener::open(None).expect("loopback listener");
        let target = target(&loopback);
        let wait = tokio::spawn({
            let loopback = loopback.clone();
            async move { loopback.wait(login()).await }
        });

        // A connection in reserve over which nothing ever comes.
        let _silent = TcpStream::connect(target).await.expect("connection");
        assert!(
            call(target, "/favicon.ico")
                .await
                .starts_with("HTTP/1.1 404")
        );
        assert!(
            call(target, "/?code=fremd&state=falsch")
                .await
                .starts_with("HTTP/1.1 404")
        );
        assert!(!wait.is_finished(), "a wrong state ends nothing");

        let response = call(target, "/?code=c&state=richtig").await;
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(response.contains("Zurück zu RustyMail"));
        assert!(!response.contains("location:"), "{response}");
        let address = wait.await.expect("task").expect("callback");
        assert!(address.ends_with("/?code=c&state=richtig"), "{address}");
    }

    #[tokio::test]
    async fn localhost_may_also_be_ipv6() {
        let loopback = LoopbackListener::open(None).expect("loopback listener");
        if loopback.listener.lock().expect("lock").v6.is_none() {
            eprintln!("kein IPv6 auf diesem Rechner — nichts zu prüfen");
            return;
        }
        let target = (Ipv6Addr::LOCALHOST.into(), loopback.port());
        let wait = tokio::spawn({
            let loopback = loopback.clone();
            async move { loopback.wait(login()).await }
        });
        let response = call(target, "/?error=access_denied&state=richtig").await;
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(wait.await.expect("task").is_ok());
    }

    #[tokio::test]
    async fn on_mobile_it_returns_to_the_app_without_the_code() {
        let loopback = LoopbackListener::open(Some("de.rustymail.app://anmeldung".into()))
            .expect("loopback listener");
        let target = target(&loopback);
        let wait = tokio::spawn({
            let loopback = loopback.clone();
            async move { loopback.wait(login()).await }
        });

        // Whoever only knocks is not sent into the app.
        let foreign = call(target, "/?code=x&state=falsch").await;
        assert!(!foreign.contains("location:"), "{foreign}");

        let response = call(target, "/?code=geheim&state=richtig").await;
        assert!(response.starts_with("HTTP/1.1 302"), "{response}");
        assert!(
            response.contains("location: de.rustymail.app://anmeldung\r\n"),
            "{response}"
        );
        // In case the browser does not redirect: a link to tap.
        assert!(response.contains("href=\"de.rustymail.app://anmeldung\""));
        assert!(
            !response.contains("geheim"),
            "the code stays with the listener"
        );
        let address = wait.await.expect("task").expect("callback");
        assert!(address.contains("code=geheim"), "{address}");
    }

    #[tokio::test]
    async fn the_redirect_carries_the_listener_port() {
        let loopback = LoopbackListener::open(None).expect("loopback listener");
        let port = loopback.port();
        assert_eq!(
            loopback.redirect(Provider::Microsoft),
            format!("http://localhost:{port}")
        );
        assert_eq!(
            loopback.redirect(Provider::Google),
            format!("http://127.0.0.1:{port}")
        );
    }

    #[tokio::test]
    async fn cancel_ends_the_wait() {
        let loopback = LoopbackListener::open(None).expect("loopback listener");
        let wait = tokio::spawn({
            let loopback = loopback.clone();
            async move { loopback.wait(login()).await }
        });
        tokio::task::yield_now().await;
        loopback.cancel();
        let error = tokio::time::timeout(Duration::from_secs(5), wait)
            .await
            .expect("ends")
            .expect("task")
            .expect_err("cancelled");
        assert!(matches!(error, CoreError::InvalidInput { .. }), "{error:?}");
        // A later wait ends immediately, too.
        assert!(loopback.wait(login()).await.is_err());
    }

    #[tokio::test]
    async fn a_lost_listener_comes_back_on_the_same_port() {
        let loopback = LoopbackListener::open(None).expect("loopback listener");
        let port = loopback.port();
        // As iOS may do with a resting app: the sockets gone.
        {
            let mut listener = loopback.listener.lock().expect("lock");
            let fallback = StdListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("replacement");
            drop(std::mem::replace(&mut listener.v4, fallback));
            listener.v6 = None;
        }
        loopback.rebind().expect("rebound");
        assert_eq!(loopback.port(), port);
        let wait = tokio::spawn({
            let loopback = loopback.clone();
            async move { loopback.wait(login()).await }
        });
        let response = call(target(&loopback), "/?code=c&state=richtig").await;
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(wait.await.expect("task").is_ok());
    }
}
