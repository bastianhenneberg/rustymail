//! Every text a person reads in RustyMail, in German (the default) and
//! English.
//!
//! The source is `texts/*.toml`: one entry per key, German and English side
//! by side. From it `TEXTS_WRITE=1 cargo test -p mail-texts` writes
//!
//! - one Rust function per key (`src/generated/*.rs`), e.g.
//!   [`sending_unclear`] and [`sending_unclear_in`],
//! - Android's `res/values/strings.xml` and `res/values-en/strings.xml`,
//! - the iOS String Catalog and its Swift accessors.
//!
//! Without `TEXTS_WRITE` the same test fails when a generated file no longer
//! matches the source. A key a caller uses but the source lacks is therefore a
//! build error on every platform, never a bare key on the screen.
//!
//! The language is set once, by the app, with what its own resources chose
//! ([`set_language`]); every function without `_in` follows it. Tests never
//! change it: they run in parallel threads and would disturb each other. They
//! call the `_in` variant with an explicit [`Language`].

use std::sync::atomic::{AtomicU8, Ordering};

// Written by `TEXTS_WRITE=1 cargo test -p mail-texts`; `cargo fmt` would make
// them differ from what the generator writes.
#[rustfmt::skip]
mod generated;
pub use generated::*;

/// The language of the texts. German is the default and the fallback for
/// every other language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Language {
    #[default]
    German,
    English,
}

impl Language {
    /// The two-letter code, as Android's resource folder and iOS's
    /// `.lproj` call it.
    pub fn code(self) -> &'static str {
        match self {
            Language::German => "de",
            Language::English => "en",
        }
    }

    /// The language for a list of preferred languages (BCP 47 tags such as
    /// `de-DE`, `en_US.UTF-8`, `fr-CH`), as the system names them in order:
    /// the first that is German or English wins, otherwise German.
    ///
    /// Android and iOS walk the list the same way when they pick resources,
    /// so on "French, then English" all three platforms show English.
    pub fn from_preferred<'a>(preferred: impl IntoIterator<Item = &'a str>) -> Language {
        preferred
            .into_iter()
            .find_map(Language::from_tag)
            .unwrap_or_default()
    }

    /// German or English for one tag, `None` for any other language.
    pub fn from_tag(tag: &str) -> Option<Language> {
        let primary = tag
            .split(['-', '_', '.', '@'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match primary.as_str() {
            "de" => Some(Language::German),
            "en" => Some(Language::English),
            _ => None,
        }
    }
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

/// Sets the language for every text without an explicit one. The app calls it
/// at start and whenever the system's language changes.
pub fn set_language(language: Language) {
    LANGUAGE.store(
        match language {
            Language::German => 0,
            Language::English => 1,
        },
        Ordering::Relaxed,
    );
}

/// The language set by [`set_language`]; German until then.
pub fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Language::English,
        _ => Language::German,
    }
}

#[cfg(test)]
mod tests {
    use super::Language;

    #[test]
    fn the_first_german_or_english_tag_wins() {
        assert_eq!(Language::from_preferred(["de-DE"]), Language::German);
        assert_eq!(Language::from_preferred(["en_US.UTF-8"]), Language::English);
        assert_eq!(
            Language::from_preferred(["fr-CH", "en-GB", "de-AT"]),
            Language::English
        );
        assert_eq!(
            Language::from_preferred(["fr-CH", "de-AT", "en-GB"]),
            Language::German
        );
    }

    #[test]
    fn any_other_language_is_german() {
        assert_eq!(Language::from_preferred(["fr-FR", "it"]), Language::German);
        assert_eq!(Language::from_preferred([]), Language::German);
        assert_eq!(Language::from_preferred(["C", "POSIX"]), Language::German);
    }

    #[test]
    fn a_tag_that_only_starts_like_de_is_not_german() {
        // "dev" or "enm" (Middle English) are languages of their own.
        assert_eq!(Language::from_tag("dev"), None);
        assert_eq!(Language::from_tag("enm"), None);
        assert_eq!(Language::from_tag("DE-ch"), Some(Language::German));
    }
}
