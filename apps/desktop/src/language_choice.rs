//! Which language the app speaks: the system's, or one chosen in
//! Settings → Appearance (#11774). Stored in the file `language` in the data
//! directory as `auto`, `de` or `en`.

use std::path::{Path, PathBuf};

use mail_texts::Language;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LanguageChoice {
    /// The system's list of preferred languages decides.
    Auto,
    German,
    English,
}

/// What applies while the file is missing: German, decided on 23.12.2026.
/// "Automatisch (System)" is a choice in the settings, not the default —
/// desktops with `LANG=en_US` still speak German until someone picks it.
pub(crate) const DEFAULT: LanguageChoice = LanguageChoice::German;

impl LanguageChoice {
    /// The choices in the settings. The languages are named in their own
    /// language, so that one finds one's own in a foreign one.
    pub(crate) fn all() -> [(LanguageChoice, &'static str); 3] {
        [
            (LanguageChoice::Auto, mail_texts::language_automatic()),
            (LanguageChoice::German, "Deutsch"), // i18n: keep — named in its own language
            (LanguageChoice::English, "English"), // i18n: keep — named in its own language
        ]
    }

    fn word(self) -> &'static str {
        match self {
            LanguageChoice::Auto => "auto",
            LanguageChoice::German => "de",
            LanguageChoice::English => "en",
        }
    }

    /// Anything unknown or broken is the default: a file edited by hand
    /// should not stop the app.
    fn from_word(word: &str) -> Self {
        match word.trim() {
            "auto" => LanguageChoice::Auto,
            "de" => LanguageChoice::German,
            "en" => LanguageChoice::English,
            _ => DEFAULT,
        }
    }

    pub(crate) fn file(data_dir: &str) -> PathBuf {
        Path::new(data_dir).join("language")
    }

    pub(crate) fn read_from(target: &Path) -> Self {
        std::fs::read_to_string(target)
            .map(|content| Self::from_word(&content))
            .unwrap_or(DEFAULT)
    }

    /// Through a temporary file, like the other settings: if writing breaks
    /// off, the old choice stays.
    pub(crate) fn save_to(self, target: &Path) -> std::io::Result<()> {
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temporary = target.with_extension("new");
        std::fs::write(&temporary, format!("{}\n", self.word()))?;
        std::fs::rename(temporary, target)
    }

    /// The language this choice means, given the system's list.
    pub(crate) fn resolve<'a>(self, preferred: impl IntoIterator<Item = &'a str>) -> Language {
        match self {
            LanguageChoice::Auto => Language::from_preferred(preferred),
            LanguageChoice::German => Language::German,
            LanguageChoice::English => Language::English,
        }
    }

    /// Sets the language of the app, the core and the ready-made components
    /// (`component_texts.rs`) for this choice.
    pub(crate) fn apply(self) {
        let preferred: Vec<String> = sys_locale::get_locales().collect();
        let language = self.resolve(preferred.iter().map(String::as_str));
        mail_core::set_language(language);
        gpui_kit::component::set_locale(language.code());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_survives_save_and_read_and_a_missing_file_is_the_default() {
        let folder =
            std::env::temp_dir().join(format!("rustymail-language-{}", std::process::id()));
        let file = LanguageChoice::file(folder.to_str().unwrap());
        assert_eq!(LanguageChoice::read_from(&file), DEFAULT);
        // Without a file the app speaks German, even on an English system.
        assert_eq!(
            LanguageChoice::read_from(&file).resolve(["en-US"]),
            Language::German
        );
        for (choice, _) in LanguageChoice::all() {
            choice.save_to(&file).unwrap();
            assert_eq!(LanguageChoice::read_from(&file), choice);
        }
        std::fs::write(&file, "kaputt").unwrap();
        assert_eq!(LanguageChoice::read_from(&file), DEFAULT);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_fixed_choice_overrides_the_system_and_auto_follows_it() {
        let english_system = ["en-US", "de-DE"];
        assert_eq!(
            LanguageChoice::German.resolve(english_system),
            Language::German
        );
        assert_eq!(
            LanguageChoice::Auto.resolve(english_system),
            Language::English
        );
        assert_eq!(
            LanguageChoice::English.resolve(["de-DE"]),
            Language::English
        );
        assert_eq!(LanguageChoice::Auto.resolve(["fr-FR"]), Language::German);
    }
}
