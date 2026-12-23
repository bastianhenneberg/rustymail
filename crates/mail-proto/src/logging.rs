//! Was ein Logger von fremden Kisten durchlassen darf.
//!
//! Die Kisten, die mit dem Server sprechen, schreiben auf `trace` mit, was
//! über die Leitung geht — async-imap jede gesendete Zeile, auch LOGIN mit dem
//! Passwort und AUTHENTICATE mit dem Token. Diese Ziele bekommen höchstens
//! `debug`, gleich was `RUST_LOG` sagt.
//!
//! Jede Hülle nimmt [`protokoll_erlaubt`] beim Einrichten ihres Loggers als
//! festen Filter: der Desktop heute, iOS und Android, sobald sie einen Logger
//! in Rust einrichten. Zusätzlich nimmt das Merkmal `max_level_debug` der
//! Kiste `log` deren `trace!` schon beim Bauen heraus (siehe `lib.rs`); die
//! Liste hier deckt auch, was über `tracing` käme.

/// Ziele (Kistennamen, wie sie in `RUST_LOG` stehen), die höchstens `debug`
/// melden dürfen. `lettre` und `imap_proto` sind heute nicht im Baum (SMTP
/// spricht `mail_send`, imap-proto schreibt nichts) und stehen trotzdem da:
/// Eine Kiste, die später dazukommt, soll nicht erst ein Leck brauchen.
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

/// Darf eine Meldung von `ziel` auf `stufe` ins Protokoll? `ziel` ist das
/// Ziel der Meldung, z. B. `async_imap::imap_stream`.
pub fn log_allowed(target: &str, level: tracing::Level) -> bool {
    // Bei `tracing` ist die gesprächigere Stufe die grössere: TRACE > DEBUG.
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
        // Das Ziel der Zeile, die im Log stand (Bug #1840).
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
