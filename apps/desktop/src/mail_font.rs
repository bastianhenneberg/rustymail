//! Die Schrift für Mails ohne Schriftangabe — die Wahl in den Einstellungen
//! (#11585), wie in Thunderbird unter „Allgemein > Schriften“: eine Gattung
//! (Vorgabe serifenlos, wie Thunderbird), auf Wunsch eine bestimmte Schrift.
//!
//! Wie die Darstellung Sache des Geräts und der Oberfläche, nicht des Kontos
//! und nicht des Kerns: eine kleine Datei neben der Datenbank, keine
//! Wanderung. Erste Zeile die Gattung (`serifenlos`/`serif`), zweite die
//! Schrift — leer heisst „Systemstandard“.

use std::path::{Path, PathBuf};

use gpui_kit::component::IndexPath;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::SelectState;
use gpui_kit::{App, AppContext, Entity, SharedString, Window};
use mail_html::{DefaultFont, GenericFamily};

/// Der erste Eintrag der Schriftauswahl: keine bestimmte Schrift.
pub(crate) const SYSTEM_DEFAULT: &str = "Systemstandard";

pub(crate) type FontChoice = SelectState<SearchableVec<SharedString>>;

pub(crate) fn file(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join("mailschrift")
}

/// Keine Datei (erster Start) oder Unlesbares heisst: die Vorgabe,
/// serifenlos und ohne bestimmte Schrift.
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

/// Schreibt über eine Zwischendatei: Bricht das Schreiben ab, bleibt die
/// alte Wahl stehen statt einer halben.
pub(crate) fn save_to(default: &DefaultFont, target: &Path) -> std::io::Result<()> {
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let family = match default.generic_family {
        GenericFamily::SansSerif => "serifenlos",
        GenericFamily::Serif => "serif",
    };
    let font = default.font.as_deref().unwrap_or_default();
    let temporary = target.with_extension("neu");
    std::fs::write(&temporary, format!("{family}\n{font}\n"))?;
    std::fs::rename(temporary, target)
}

/// Die Auswahl der installierten Schriften, „Systemstandard“ vorn, die
/// gespeicherte Schrift gewählt.
pub(crate) fn selection(
    default: &DefaultFont,
    window: &mut Window,
    cx: &mut App,
) -> Entity<FontChoice> {
    let mut names: Vec<SharedString> = vec![SYSTEM_DEFAULT.into()];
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

/// Was die Auswahl meldet, als Schrift: „Systemstandard“ ist keine.
pub(crate) fn font_from_choice(value: Option<&SharedString>) -> Option<String> {
    value
        .map(SharedString::to_string)
        .filter(|name| name != SYSTEM_DEFAULT && !name.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_font_survives_save_and_read() {
        let folder =
            std::env::temp_dir().join(format!("rustymail-mailschrift-{}", std::process::id()));
        let target = file(folder.join("tief").to_str().unwrap());
        // Erster Start: nichts gespeichert, also wie Thunderbird.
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
        assert_eq!(font_from_choice(Some(&SYSTEM_DEFAULT.into())), None);
        assert_eq!(
            font_from_choice(Some(&"Inter".into())),
            Some("Inter".to_owned())
        );
    }
}
