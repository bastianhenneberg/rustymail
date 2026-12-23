//! Sender verification: what a mail can prove about where it comes from.
//!
//! `trust.rs` is word for word `src/trust.rs` from nanohive-mail, state `3fee141`
//! (MIT or Apache-2.0 there, MIT here). The rule was bypassed and patched there
//! several times; a second version would drift apart. So it stays unchanged
//! here, and changes only come together with new tests.
//! `stalwart.rs` exists only here: the proof from the lines Stalwart
//! writes, for callers that name this writer explicitly. It reads the lines
//! itself and more strictly; [`Headers`] keeps both readings side by side.
//!
//! **Do not merge with `mail_core::bilderfreigabe`.** There, a mistake loads a
//! tracking pixel; here, a stranger would read along. That is why `dkim=pass`
//! is not enough here, a missing header proves nothing, and the name of the own
//! server (`receiver`) is required.

mod stalwart;
mod trust;

pub use stalwart::Writer;

/// The header of a mail. Everything from `trust.rs` applies unchanged, plus
/// [`Headers::prove_by`].
pub struct Headers {
    parsed: trust::Headers,
    /// `None` if the server's lines could not be read strictly.
    strict: Option<stalwart::Fields>,
}

impl Headers {
    pub fn of(raw: &[u8]) -> Self {
        Self {
            parsed: trust::Headers::of(raw),
            strict: stalwart::fields(raw),
        }
    }
}

impl std::ops::Deref for Headers {
    type Target = trust::Headers;

    fn deref(&self) -> &trust::Headers {
        &self.parsed
    }
}
