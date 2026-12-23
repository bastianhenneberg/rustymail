//! The font for mails that name no font: the choice in the settings (#11585),
//! as in Thunderbird under "Allgemein > Schriften": a generic family (default
//! sans-serif, as in Thunderbird) and, if wanted, a specific font.
//!
//! Like the appearance, this belongs to the device and the UI, not to the
//! account and not to the core: a small file next to the database, no
//! migration. First line the family (`serifenlos`/`serif`), second the font;
//! empty means "Systemstandard".

use std::path::{Path, PathBuf};

use gpui_kit::component::IndexPath;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::SelectState;
use gpui_kit::{App, AppContext, Entity, SharedString, Window};
use mail_html::{DefaultFont, GenericFamily};

/// The first entry of the font choice: no specific font. In the app's
/// language.
pub(crate) fn system_default() -> &'static str {
    mail_texts::system_default_font()
}

/// The entry "no specific font" in either language: a choice list built
/// before the language changed still reports it under the old name.
fn is_system_default(name: &str) -> bool {
    [mail_texts::Language::German, mail_texts::Language::English]
        .into_iter()
        .any(|language| name == mail_texts::system_default_font_in(language))
}

pub(crate) type FontChoice = SelectState<SearchableVec<SharedString>>;

pub(crate) fn file(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join("mailschrift")
}

/// No file (first start) or anything unreadable means the default:
/// sans-serif and no specific font.
pub(crate) fn read_from(target: &Path) -> DefaultFont {
    let Ok(content) = std::fs::read_to_string(target) else {
        return DefaultFont::default();
    };
    let mut lines = content.lines();
    let family = match lines.next().map(str::trim) {
        Some("serif") => GenericFamily::Serif,
        _ => GenericFamily::SansSerif,
    };
    let font = lines
        .next()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    DefaultFont {
        generic_family: family,
        font,
    }
}

/// Writes through a temporary file: if writing breaks off, the old choice
/// stays instead of half a new one.
pub(crate) fn save_to(default: &DefaultFont, target: &Path) -> std::io::Result<()> {
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let family = match default.generic_family {
        GenericFamily::SansSerif => "serifenlos",
        GenericFamily::Serif => "serif",
    };
    let font = default.font.as_deref().unwrap_or_default();
    let temporary = target.with_extension("neu"); // i18n: keep — a stored name
    std::fs::write(&temporary, format!("{family}\n{font}\n"))?;
    std::fs::rename(temporary, target)
}

/// The choice of installed fonts, "Systemstandard" first, the saved font
/// selected.
pub(crate) fn selection(
    default: &DefaultFont,
    window: &mut Window,
    cx: &mut App,
) -> Entity<FontChoice> {
    let mut names: Vec<SharedString> = vec![system_default().into()];
    names.extend(
        mail_html::installed_fonts()
            .iter()
            .map(|name| SharedString::from(name.clone())),
    );
    let chosen = default
        .font
        .as_deref()
        .and_then(|name| names.iter().position(|entry| entry.as_ref() == name))
        .unwrap_or(0);
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(names),
            Some(IndexPath::default().row(chosen)),
            window,
            cx,
        )
        .searchable(true)
    })
}

/// What the choice reports, as a font: "Systemstandard" is none.
pub(crate) fn font_from_choice(value: Option<&SharedString>) -> Option<String> {
    value
        .map(SharedString::to_string)
        .filter(|name| !is_system_default(name) && !name.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_font_survives_save_and_read() {
        let folder =
            std::env::temp_dir().join(format!("rustymail-mailschrift-{}", std::process::id()));
        let target = file(folder.join("tief").to_str().unwrap());
        // First start: nothing saved, so as in Thunderbird.
        assert_eq!(read_from(&target), DefaultFont::default());
        assert_eq!(read_from(&target).generic_family, GenericFamily::SansSerif);
        for default in [
            DefaultFont {
                generic_family: GenericFamily::Serif,
                font: None,
            },
            DefaultFont {
                generic_family: GenericFamily::SansSerif,
                font: Some("Noto Sans".to_owned()),
            },
            DefaultFont::default(),
        ] {
            save_to(&default, &target).unwrap();
            assert_eq!(read_from(&target), default);
        }
        assert!(!target.with_extension("neu").exists());
        std::fs::write(&target, "lila\n").unwrap();
        assert_eq!(read_from(&target), DefaultFont::default());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn system_default_is_no_font() {
        assert_eq!(font_from_choice(None), None);
        assert_eq!(font_from_choice(Some(&system_default().into())), None);
        assert_eq!(font_from_choice(Some(&"System default".into())), None);
        assert_eq!(
            font_from_choice(Some(&"Inter".into())),
            Some("Inter".to_owned())
        );
    }
}
