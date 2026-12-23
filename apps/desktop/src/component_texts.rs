//! The texts gpui-component writes itself, in the app's language (#11825):
//! the context menu of a field, the placeholders of lists, dialogs, the
//! calendar.
//!
//! The crate translates through rust-i18n and has no German. Since 4.2
//! rust-i18n takes translations for a foreign crate from the app ("Extend a
//! crate's translations" in its README); they come before the crate's own.
//! Ours are in `mail-texts` like every other text. The language follows
//! [`crate::language_choice::LanguageChoice::apply`].

use std::borrow::Cow;
use std::sync::Once;

use gpui_kit::component as gpui_component;
use mail_texts::Language;
use rust_i18n::Backend;

/// What rust-i18n puts before every key of the extended crate.
const NAMESPACE: &str = "gpui_component";

struct ComponentTexts;

/// Hands the texts to gpui-component. Before the first window; calling it
/// again does nothing (rust-i18n would panic).
pub(crate) fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| gpui_component::_rust_i18n_extend(&ComponentTexts, NAMESPACE));
}

/// The text for a key of gpui-component, `None` for components the app does
/// not use (`NOT_USED` in the tests).
fn text(key: &str) -> Option<fn(Language) -> &'static str> {
    Some(match key {
        "Input.Decrement" => mail_texts::field_decrement_in,
        "Input.Increment" => mail_texts::field_increment_in,
        "Input.Replace" => mail_texts::field_replace_in,
        "Input.Replace All" => mail_texts::field_replace_all_in,
        "Input.Clear" => mail_texts::field_clear_in,
        "Input.Cut" => mail_texts::field_cut_in,
        "Input.Copy" => mail_texts::copy_in,
        "Input.Paste" => mail_texts::field_paste_in,
        "Input.Select All" => mail_texts::field_select_all_in,
        "Input.No Guesses Found" => mail_texts::field_no_guesses_in,
        "Input.Learn Spelling" => mail_texts::field_learn_spelling_in,
        "Input.Go to Definition" => mail_texts::field_go_to_definition_in,
        "Input.Show Code Actions" => mail_texts::field_show_code_actions_in,
        "Input.Show Password" => mail_texts::field_show_password_in,
        "Input.Hide Password" => mail_texts::field_hide_password_in,
        "Select.placeholder" => mail_texts::select_placeholder_in,
        "ComboBox.placeholder" => mail_texts::select_placeholder_in,
        "ComboBox.search_placeholder" => mail_texts::list_search_placeholder_in,
        "ComboBox.empty" => mail_texts::list_empty_in,
        "List.search_placeholder" => mail_texts::list_search_placeholder_in,
        "Dialog.ok" => mail_texts::dialog_ok_in,
        "Dialog.cancel" => mail_texts::cancel_in,
        "DatePicker.placeholder" => mail_texts::date_placeholder_in,
        "DatePicker.time" => mail_texts::date_time_in,
        "Calendar.week.0" => mail_texts::weekday_short_0_in,
        "Calendar.week.1" => mail_texts::weekday_short_1_in,
        "Calendar.week.2" => mail_texts::weekday_short_2_in,
        "Calendar.week.3" => mail_texts::weekday_short_3_in,
        "Calendar.week.4" => mail_texts::weekday_short_4_in,
        "Calendar.week.5" => mail_texts::weekday_short_5_in,
        "Calendar.week.6" => mail_texts::weekday_short_6_in,
        "Calendar.month.January" => mail_texts::month_january_in,
        "Calendar.month.February" => mail_texts::month_february_in,
        "Calendar.month.March" => mail_texts::month_march_in,
        "Calendar.month.April" => mail_texts::month_april_in,
        "Calendar.month.May" => mail_texts::month_may_in,
        "Calendar.month.June" => mail_texts::month_june_in,
        "Calendar.month.July" => mail_texts::month_july_in,
        "Calendar.month.August" => mail_texts::month_august_in,
        "Calendar.month.September" => mail_texts::month_september_in,
        "Calendar.month.October" => mail_texts::month_october_in,
        "Calendar.month.November" => mail_texts::month_november_in,
        "Calendar.month.December" => mail_texts::month_december_in,
        _ => return None,
    })
}

impl Backend for ComponentTexts {
    fn available_locales(&self) -> Vec<Cow<'_, str>> {
        [Language::German, Language::English]
            .map(|language| language.code().into())
            .into()
    }

    fn translate(&self, locale: &str, key: &str) -> Option<Cow<'_, str>> {
        let language = Language::from_tag(locale)?;
        let key = key.strip_prefix(NAMESPACE)?.strip_prefix('.')?;
        text(key).map(|text| text(language).into())
    }

    /// Nobody asks for whole lists; single keys go through `translate`.
    fn messages_for_locale(&self, _: &str) -> Option<Vec<(Cow<'_, str>, Cow<'_, str>)>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Groups of components the app does not show. Whoever starts using one
    /// takes it out here; the test below then names the missing texts.
    const NOT_USED: [&str; 13] = [
        "Attachment",
        "Carousel",
        "Chart",
        "ColorPicker",
        "Command",
        "Diff",
        "Dock",
        "DropdownButton",
        "Pagination",
        "Questionnaire",
        "Settings",
        "Speech",
        "Table",
    ];

    /// As the components ask for it.
    fn shown(locale: &str, key: &str) -> String {
        install();
        gpui_component::_rust_i18n_translate(locale, key).into_owned()
    }

    #[test]
    fn the_context_menu_of_a_field_speaks_both_languages() {
        let menu = ["Input.Cut", "Input.Copy", "Input.Paste", "Input.Select All"];
        assert_eq!(
            menu.map(|key| shown("de", key)),
            ["Ausschneiden", "Kopieren", "Einfügen", "Alles auswählen"]
        );
        assert_eq!(
            menu.map(|key| shown("en", key)),
            ["Cut", "Copy", "Paste", "Select all"]
        );
    }

    /// Asked of the crate itself, so that an update of gpui-kit with new
    /// texts turns this red instead of showing English.
    #[test]
    fn every_text_of_the_components_in_use_is_translated() {
        let own = gpui_component::_rust_i18n_backend()
            .messages_for_locale("en")
            .expect("gpui-component has English texts");
        assert!(own.len() > 100, "only {} texts read", own.len());
        let missing: Vec<&str> = own
            .iter()
            .map(|(key, _)| key.as_ref())
            .filter(|key| !NOT_USED.contains(&key.split('.').next().unwrap_or_default()))
            .filter(|key| text(key).is_none())
            .collect();
        assert!(missing.is_empty(), "no German for {missing:?}");
    }

    #[test]
    fn what_we_do_not_translate_stays_as_the_crate_has_it() {
        assert_eq!(shown("de", "Dock.Close"), "Close");
    }
}
