//! One clipboard entry in several MIME types, offered by this app itself.
//!
//! The ways, in this order:
//!
//! 1. `ext_data_control_manager_v1`, the standard edition of data-control
//!    (sway, Hyprland, KDE in their current versions).
//! 2. `zwlr_data_control_manager_v1`, its predecessor, for older ones.
//! 3. The X11 selection `CLIPBOARD`: under X11, and under GNOME. Mutter has
//!    no data-control, but it hands what an X11 program copies on to Wayland
//!    programs, whichever window has the focus (measured with Mutter 51.2).
//!    Other Wayland compositors do that only for a focused X11 window, so
//!    without data-control only Mutter gets this way.
//!
//! Each copy has a connection and a thread of its own: GPUI's connection
//! belongs to GPUI, and the entry lives exactly as long as nobody else has
//! copied anything. Then the thread ends.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

use super::Copied;

mod wayland;
mod x11;

/// How long the UI waits for the entry to be taken. A roundtrip on the own
/// machine takes a millisecond or two.
const TIME_LIMIT: Duration = Duration::from_millis(300);

/// Every MIME type with its bytes (`Copied::offers`).
type Offers = Arc<Vec<(&'static str, Vec<u8>)>>;

/// Answers the requests of other programs until one of them copies something.
type Serve = Box<dyn FnOnce()>;

/// How the entry is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    ExtDataControl,
    WlrDataControl,
    X11,
}

/// What asking Wayland came to.
enum Wayland {
    Taken(Way, Serve),
    /// There is no Wayland here, or it is one that passes X11 copies on.
    TryX11,
    Impossible,
}

/// The formatting of the entry this app offers right now, with the number of
/// its copy: a thread that ends late must not clear its successor's.
static OWN: Mutex<Option<(u64, String)>> = Mutex::new(None);
static COPIES: AtomicU64 = AtomicU64::new(0);

pub(super) fn own_body() -> Option<String> {
    let own = OWN.lock().unwrap_or_else(PoisonError::into_inner);
    own.as_ref().map(|(_, body)| body.clone())
}

fn set_own(copy: u64, body: String) {
    let mut own = OWN.lock().unwrap_or_else(PoisonError::into_inner);
    if own.as_ref().is_none_or(|(current, _)| *current < copy) {
        *own = Some((copy, body));
    }
}

fn clear_own(copy: u64) {
    let mut own = OWN.lock().unwrap_or_else(PoisonError::into_inner);
    if own.as_ref().is_some_and(|(current, _)| *current == copy) {
        *own = None;
    }
}

/// Offers the entry. `None` if that is not possible here — then GPUI writes
/// the text.
pub(super) fn offer(copied: &Copied) -> Option<Way> {
    let copy = COPIES.fetch_add(1, Ordering::Relaxed) + 1;
    let offers: Offers = Arc::new(copied.offers());
    let body = copied.body.clone();
    let (ready, taken) = mpsc::channel();
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            let Some((way, serve)) = take(&offers) else {
                let _ = ready.send(None);
                return;
            };
            set_own(copy, body);
            let _ = ready.send(Some(way));
            serve();
            clear_own(copy);
        })
        .ok()?;
    match taken.recv_timeout(TIME_LIMIT) {
        Ok(Some(way)) => {
            tracing::debug!(?way, "copied with formatting");
            Some(way)
        }
        Ok(None) => {
            tracing::info!("no way to offer HTML here, copying only the text");
            None
        }
        // Too slow this time. GPUI writes the text; if the thread still gets
        // through, it offers the same text and the formatting.
        Err(_) => {
            tracing::debug!("the clipboard took too long, copying only the text");
            None
        }
    }
}

/// Makes the entry the clipboard's content, the first way that works.
fn take(offers: &Offers) -> Option<(Way, Serve)> {
    match wayland::take(offers) {
        Wayland::Taken(way, serve) => Some((way, serve)),
        Wayland::TryX11 => x11::take(offers).map(|serve| (Way::X11, serve)),
        Wayland::Impossible => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A thread that ends late leaves the formatting of the next copy alone.
    #[test]
    fn own_formatting_belongs_to_the_latest_copy() {
        set_own(u64::MAX - 1, "<b>eins</b>".into());
        set_own(u64::MAX, "<b>zwei</b>".into());
        clear_own(u64::MAX - 1);
        assert_eq!(own_body().as_deref(), Some("<b>zwei</b>"));
        clear_own(u64::MAX);
        assert_eq!(own_body(), None);
    }

    /// On a real desktop: the way it takes, what other programs see, and that
    /// the entry ends when another program copies. Needs `wl-clipboard`
    /// (Wayland) or `xclip` (X11). The environment names the way expected:
    ///
    /// ```sh
    /// RUSTYMAIL_CLIPBOARD_WAY=x11 cargo test -p rustymail-desktop \
    ///     offer_reaches_other_programs -- --ignored --nocapture
    /// ```
    ///
    /// Values: `ext`, `wlr`, `x11`, `none`. It overwrites the clipboard of
    /// the session it runs in.
    #[test]
    #[ignore = "needs a display of its own and overwrites its clipboard"]
    fn offer_reaches_other_programs() {
        let expected = match std::env::var("RUSTYMAIL_CLIPBOARD_WAY").as_deref() {
            Ok("ext") => Some(Way::ExtDataControl),
            Ok("wlr") => Some(Way::WlrDataControl),
            Ok("x11") => Some(Way::X11),
            Ok("none") => None,
            other => panic!("RUSTYMAIL_CLIPBOARD_WAY: {other:?}"),
        };
        let copied = Copied {
            text: "fetter Gruß".into(),
            body: "<b>fetter</b> Gruß".into(),
        };
        let way = offer(&copied);
        assert_eq!(way, expected);
        if way.is_none() {
            assert_eq!(own_body(), None);
            return;
        }
        assert_eq!(own_body().as_deref(), Some("<b>fetter</b> Gruß"));

        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        let run = |program: &str, args: &[&str]| {
            let output = std::process::Command::new(program)
                .args(args)
                .output()
                .unwrap_or_else(|error| panic!("{program}: {error}"));
            String::from_utf8(output.stdout).unwrap()
        };
        let read = |mime_type: &str| {
            if wayland {
                run("wl-paste", &["--no-newline", "--type", mime_type])
            } else {
                run("xclip", &["-o", "-selection", "clipboard", "-t", mime_type])
            }
        };
        let types = if wayland {
            run("wl-paste", &["--list-types"])
        } else {
            read("TARGETS")
        };
        println!("== types\n{types}== text/html\n{}", read("text/html"));
        for (mime_type, bytes) in copied.offers() {
            assert!(types.lines().any(|line| line == mime_type), "{mime_type}");
            assert_eq!(read(mime_type).into_bytes(), bytes, "{mime_type}");
        }

        // Another program copies: the entry is no longer ours.
        let (program, args): (_, &[&str]) = if wayland {
            ("wl-copy", &["von woanders"])
        } else {
            ("xclip", &["-selection", "clipboard", "/etc/hostname"])
        };
        // Both leave a process behind that serves; its output must not be a pipe.
        std::process::Command::new(program)
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        let start = std::time::Instant::now();
        while own_body().is_some() && start.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(own_body(), None);
    }
}
