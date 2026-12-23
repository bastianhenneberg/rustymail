//! What a logger may let through from foreign crates.
//!
//! The crates that talk to the server record at `trace` what goes over the
//! wire — async-imap every line it sends, including LOGIN with the password
//! and AUTHENTICATE with the token. These targets get at most `debug`, no
//! matter what `RUST_LOG` says.
//!
//! Every shell uses [`log_allowed`] as a fixed filter when setting up its
//! logger: the desktop today, iOS and Android as soon as they set up a
//! logger in Rust. In addition, the feature `max_level_debug` of the crate
//! `log` strips its `trace!` at build time (see `lib.rs`); the list here
//! also covers whatever would come through `tracing`.

/// Targets (crate names as they appear in `RUST_LOG`) that may log at most
/// `debug`. `lettre` and `imap_proto` are not in the tree today (SMTP is
/// spoken by `mail_send`, imap-proto logs nothing) and are listed anyway:
/// a crate added later should not need a leak first.
pub const VERBOSE_TARGETS: &[&str] = &[
    "async_imap",
    "imap_proto",
    "mail_send",
    "lettre",
    "reqwest",
    "hyper",
    "hyper_util",
    "h2",
    "rustls",
    "tokio_rustls",
];

/// May a record from `target` at `level` go into the log? `target` is the
/// target of the record, e.g. `async_imap::imap_stream`.
pub fn log_allowed(target: &str, level: tracing::Level) -> bool {
    // In `tracing` the more verbose level is the greater one: TRACE > DEBUG.
    level <= tracing::Level::DEBUG || !verbose(target)
}

fn verbose(target: &str) -> bool {
    VERBOSE_TARGETS.iter().any(|crate_name| {
        target
            .strip_prefix(crate_name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with("::"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing::Level;

    #[test]
    fn the_login_line_from_async_imap_does_not_get_through() {
        // The target of the line that ended up in the log (bug #1840).
        assert!(!log_allowed("async_imap::imap_stream", Level::TRACE));
        assert!(!log_allowed("reqwest::connect", Level::TRACE));
        assert!(log_allowed("async_imap::imap_stream", Level::DEBUG));
        assert!(log_allowed("async_imap", Level::WARN));
    }

    #[test]
    fn own_and_similarly_named_targets_keep_all_levels() {
        assert!(log_allowed("mail_core::kern", Level::TRACE));
        assert!(log_allowed("rustymail", Level::TRACE));
        assert!(log_allowed("hyperlink", Level::TRACE));
        assert!(log_allowed("async_imapx", Level::TRACE));
    }
}
