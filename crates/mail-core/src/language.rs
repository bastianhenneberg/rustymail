//! The language of every text the core gives out: error sentences, folder
//! names, "(ohne Betreff)" and the like (`mail_texts`).
//!
//! The app sets it once at start and again when the system's language
//! changes, with the language its own resources chose. That way the core and
//! the app never speak differently: Android passes what `values/` or
//! `values-en/` resolved to, iOS `Bundle.main.preferredLocalizations`, the
//! desktop `Language::from_preferred` over the system's list.

pub use mail_texts::Language;

#[cfg(feature = "ffi")]
#[uniffi::remote(Enum)]
pub enum Language {
    German,
    English,
}

/// Sets the language of the core's texts. German until it is called.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn set_language(language: Language) {
    mail_texts::set_language(language);
}

/// The language set with [`set_language`].
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn language() -> Language {
    mail_texts::language()
}
