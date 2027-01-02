// Generated from crates/mail-texts/texts/*.toml by `TEXTS_WRITE=1 cargo test -p mail-texts`. Do not edit.
// Source: texts/shared.toml

use crate::Language;

/// Konto
pub fn account() -> &'static str {
    account_in(crate::language())
}

/// [`account`] in a given language.
pub fn account_in(language: Language) -> &'static str {
    match language {
        Language::German => "Konto",
        Language::English => "Account",
    }
}

/// Konten
pub fn accounts() -> &'static str {
    accounts_in(crate::language())
}

/// [`accounts`] in a given language.
pub fn accounts_in(language: Language) -> &'static str {
    match language {
        Language::German => "Konten",
        Language::English => "Accounts",
    }
}

/// Die Konten sind wieder ausgeschaltet; schalte sie unten neu ein.
pub fn accounts_switched_off_again() -> &'static str {
    accounts_switched_off_again_in(crate::language())
}

/// [`accounts_switched_off_again`] in a given language.
pub fn accounts_switched_off_again_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Konten sind wieder ausgeschaltet; schalte sie unten neu ein.",
        Language::English => "The accounts are switched off again; switch them on below.",
    }
}

/// Konto hinzufügen
pub fn add_account() -> &'static str {
    add_account_in(crate::language())
}

/// [`add_account`] in a given language.
pub fn add_account_in(language: Language) -> &'static str {
    match language {
        Language::German => "Konto hinzufügen",
        Language::English => "Add account",
    }
}

/// Adresse
pub fn address() -> &'static str {
    address_in(crate::language())
}

/// [`address`] in a given language.
pub fn address_in(language: Language) -> &'static str {
    match language {
        Language::German => "Adresse",
        Language::English => "Address",
    }
}

/// Zentriert
pub fn align_center() -> &'static str {
    align_center_in(crate::language())
}

/// [`align_center`] in a given language.
pub fn align_center_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zentriert",
        Language::English => "Centered",
    }
}

/// Immer von {sender} laden
pub fn always_load_from(sender: impl std::fmt::Display) -> String {
    always_load_from_in(crate::language(), sender)
}

/// [`always_load_from`] in a given language.
pub fn always_load_from_in(language: Language, sender: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Immer von {sender} laden", sender = sender),
        Language::English => format!("Always load from {sender}", sender = sender),
    }
}

/// … und {count} weitere / … und {count} weitere
pub fn and_more(count: u64) -> String {
    and_more_in(crate::language(), count)
}

/// [`and_more`] in a given language.
pub fn and_more_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("… und {count} weitere", count = count),
        (Language::German, false) => format!("… und {count} weitere", count = count),
        (Language::English, true) => format!("… and {count} more", count = count),
        (Language::English, false) => format!("… and {count} more", count = count),
    }
}

/// Beantwortet
///
/// The arrow in a row of the list: the last message from somebody else already has a reply. Tooltip, or what the screen reader says.
pub fn answered() -> &'static str {
    answered_in(crate::language())
}

/// [`answered`] in a given language.
pub fn answered_in(language: Language) -> &'static str {
    match language {
        Language::German => "Beantwortet",
        Language::English => "Replied",
    }
}

/// API-Schlüssel
pub fn api_key() -> &'static str {
    api_key_in(crate::language())
}

/// [`api_key`] in a given language.
pub fn api_key_in(language: Language) -> &'static str {
    match language {
        Language::German => "API-Schlüssel",
        Language::English => "API key",
    }
}

/// API-Schlüssel entfernt.
pub fn api_key_removed() -> &'static str {
    api_key_removed_in(crate::language())
}

/// [`api_key_removed`] in a given language.
pub fn api_key_removed_in(language: Language) -> &'static str {
    match language {
        Language::German => "API-Schlüssel entfernt.",
        Language::English => "API key removed.",
    }
}

/// API-Schlüssel gespeichert.
pub fn api_key_saved() -> &'static str {
    api_key_saved_in(crate::language())
}

/// [`api_key_saved`] in a given language.
pub fn api_key_saved_in(language: Language) -> &'static str {
    match language {
        Language::German => "API-Schlüssel gespeichert.",
        Language::English => "API key saved.",
    }
}

/// Darstellung
pub fn appearance() -> &'static str {
    appearance_in(crate::language())
}

/// [`appearance`] in a given language.
pub fn appearance_in(language: Language) -> &'static str {
    match language {
        Language::German => "Darstellung",
        Language::English => "Appearance",
    }
}

/// Dunkel
pub fn appearance_dark() -> &'static str {
    appearance_dark_in(crate::language())
}

/// [`appearance_dark`] in a given language.
pub fn appearance_dark_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dunkel",
        Language::English => "Dark",
    }
}

/// Hell
pub fn appearance_light() -> &'static str {
    appearance_light_in(crate::language())
}

/// [`appearance_light`] in a given language.
pub fn appearance_light_in(language: Language) -> &'static str {
    match language {
        Language::German => "Hell",
        Language::English => "Light",
    }
}

/// Wie das System
pub fn appearance_system() -> &'static str {
    appearance_system_in(crate::language())
}

/// [`appearance_system`] in a given language.
pub fn appearance_system_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wie das System",
        Language::English => "Like the system",
    }
}

/// Übernehmen
pub fn apply() -> &'static str {
    apply_in(crate::language())
}

/// [`apply`] in a given language.
pub fn apply_in(language: Language) -> &'static str {
    match language {
        Language::German => "Übernehmen",
        Language::English => "Apply",
    }
}

/// Diese Absender erfahren, wann du ihre Mails öffnest.
pub fn approved_senders_learn() -> &'static str {
    approved_senders_learn_in(crate::language())
}

/// [`approved_senders_learn`] in a given language.
pub fn approved_senders_learn_in(language: Language) -> &'static str {
    match language {
        Language::German => "Diese Absender erfahren, wann du ihre Mails öffnest.",
        Language::English => "These senders learn when you open their mails.",
    }
}

/// Archivieren
pub fn archive() -> &'static str {
    archive_in(crate::language())
}

/// [`archive`] in a given language.
pub fn archive_in(language: Language) -> &'static str {
    match language {
        Language::German => "Archivieren",
        Language::English => "Archive",
    }
}

/// Bereich
///
/// What an account is for: private or business. A label in front of the choice.
pub fn area() -> &'static str {
    area_in(crate::language())
}

/// [`area`] in a given language.
pub fn area_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bereich",
        Language::English => "Area",
    }
}

/// Alle
///
/// The first of three buttons: All, Private, Business. They choose whose accounts are shown.
pub fn area_all() -> &'static str {
    area_all_in(crate::language())
}

/// [`area_all`] in a given language.
pub fn area_all_in(language: Language) -> &'static str {
    match language {
        Language::German => "Alle",
        Language::English => "All",
    }
}

/// Geschäftlich
pub fn area_business() -> &'static str {
    area_business_in(crate::language())
}

/// [`area_business`] in a given language.
pub fn area_business_in(language: Language) -> &'static str {
    match language {
        Language::German => "Geschäftlich",
        Language::English => "Business",
    }
}

/// Wofür du dieses Konto benutzt. An den Mails ändert das nichts.
pub fn area_explained() -> &'static str {
    area_explained_in(crate::language())
}

/// [`area_explained`] in a given language.
pub fn area_explained_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wofür du dieses Konto benutzt. An den Mails ändert das nichts.",
        Language::English => "What you use this account for. It changes nothing about the mails.",
    }
}

/// Privat
pub fn area_private() -> &'static str {
    area_private_in(crate::language())
}

/// [`area_private`] in a given language.
pub fn area_private_in(language: Language) -> &'static str {
    match language {
        Language::German => "Privat",
        Language::English => "Private",
    }
}

/// Assistent
pub fn assistant() -> &'static str {
    assistant_in(crate::language())
}

/// [`assistant`] in a given language.
pub fn assistant_in(language: Language) -> &'static str {
    match language {
        Language::German => "Assistent",
        Language::English => "Assistant",
    }
}

/// Für welche Konten der Assistent arbeiten darf. Er liest ein Gespräch nur, wenn du „Zusammenfassen“, „Antwort vorschlagen“, „Ordner vorschlagen“ oder bei einem Antwortvorschlag „Ändern“ drückst, und deinen eigenen Entwurfstext nur bei „Rechtschreibung“ und „Umformulieren“.
pub fn assistant_accounts_hint() -> &'static str {
    assistant_accounts_hint_in(crate::language())
}

/// [`assistant_accounts_hint`] in a given language.
pub fn assistant_accounts_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Für welche Konten der Assistent arbeiten darf. Er liest ein Gespräch nur, wenn du „Zusammenfassen“, „Antwort vorschlagen“, „Ordner vorschlagen“ oder bei einem Antwortvorschlag „Ändern“ drückst, und deinen eigenen Entwurfstext nur bei „Rechtschreibung“ und „Umformulieren“.",
        Language::English => "Which accounts the assistant may work for. It reads a conversation only when you press “Summarize”, “Suggest reply”, “Suggest folder” or, on a suggested reply, “Revise”, and your own draft text only with “Proofread” and “Rephrase”.",
    }
}

/// Der Assistent ist aus.
pub fn assistant_is_off() -> &'static str {
    assistant_is_off_in(crate::language())
}

/// [`assistant_is_off`] in a given language.
pub fn assistant_is_off_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Assistent ist aus.",
        Language::English => "The assistant is off.",
    }
}

/// Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt.
pub fn assistant_not_enabled_nothing_sent() -> &'static str {
    assistant_not_enabled_nothing_sent_in(crate::language())
}

/// [`assistant_not_enabled_nothing_sent`] in a given language.
pub fn assistant_not_enabled_nothing_sent_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt.",
        Language::English => "The assistant is not switched on for this account. Nothing was sent.",
    }
}

/// Fasst Gespräche zusammen, schlägt Antworten und Ordner vor, prüft die Rechtschreibung und formuliert um. Alles nur auf Knopfdruck. Gilt für dieses Gerät; welche Konten er lesen darf, steht unten.
pub fn assistant_page_hint() -> &'static str {
    assistant_page_hint_in(crate::language())
}

/// [`assistant_page_hint`] in a given language.
pub fn assistant_page_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Fasst Gespräche zusammen, schlägt Antworten und Ordner vor, prüft die Rechtschreibung und formuliert um. Alles nur auf Knopfdruck. Gilt für dieses Gerät; welche Konten er lesen darf, steht unten.",
        Language::English => "Summarizes conversations, suggests replies and folders, proofreads and rephrases. All only at the press of a button. Applies to this device; which accounts it may read is below.",
    }
}

/// An Anthropic (USA) geht nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.
pub fn assistant_target_anthropic() -> &'static str {
    assistant_target_anthropic_in(crate::language())
}

/// [`assistant_target_anthropic`] in a given language.
pub fn assistant_target_anthropic_in(language: Language) -> &'static str {
    match language {
        Language::German => "An Anthropic (USA) geht nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.",
        Language::English => "Anthropic (USA) receives only what you have processed at the press of a button: the conversation when summarizing, suggesting a reply and suggesting a folder, along with the names of your folders when suggesting a folder, and along with the previous suggestion and your instructions when changing a suggested reply, your own draft text when proofreading and rephrasing.",
    }
}

/// An das Ollama unter {address} geht nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.
pub fn assistant_target_ollama_remote(address: impl std::fmt::Display) -> String {
    assistant_target_ollama_remote_in(crate::language(), address)
}

/// [`assistant_target_ollama_remote`] in a given language.
pub fn assistant_target_ollama_remote_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("An das Ollama unter {address} geht nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.", address = address),
        Language::English => format!("The Ollama at {address} receives only what you have processed at the press of a button: the conversation when summarizing, suggesting a reply and suggesting a folder, along with the names of your folders when suggesting a folder, and along with the previous suggestion and your instructions when changing a suggested reply, your own draft text when proofreading and rephrasing.", address = address),
    }
}

/// Anhängen
pub fn attach() -> &'static str {
    attach_in(crate::language())
}

/// [`attach`] in a given language.
pub fn attach_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anhängen",
        Language::English => "Attach",
    }
}

/// Anhang
pub fn attachment() -> &'static str {
    attachment_in(crate::language())
}

/// [`attachment`] in a given language.
pub fn attachment_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anhang",
        Language::English => "Attachment",
    }
}

/// Zitat
pub fn block_quote() -> &'static str {
    block_quote_in(crate::language())
}

/// [`block_quote`] in a given language.
pub fn block_quote_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zitat",
        Language::English => "Quote",
    }
}

/// Aufzählung
pub fn bulleted_list() -> &'static str {
    bulleted_list_in(crate::language())
}

/// [`bulleted_list`] in a given language.
pub fn bulleted_list_in(language: Language) -> &'static str {
    match language {
        Language::German => "Aufzählung",
        Language::English => "Bulleted list",
    }
}

/// Abbrechen
pub fn cancel() -> &'static str {
    cancel_in(crate::language())
}

/// [`cancel`] in a given language.
pub fn cancel_in(language: Language) -> &'static str {
    match language {
        Language::German => "Abbrechen",
        Language::English => "Cancel",
    }
}

/// Ändern
pub fn change() -> &'static str {
    change_in(crate::language())
}

/// [`change`] in a given language.
pub fn change_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ändern",
        Language::English => "Change",
    }
}

/// Verbindung prüfen
pub fn check_connection() -> &'static str {
    check_connection_in(crate::language())
}

/// [`check_connection`] in a given language.
pub fn check_connection_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verbindung prüfen",
        Language::English => "Check connection",
    }
}

/// Claude (API-Schlüssel)
pub fn claude_api_key() -> &'static str {
    claude_api_key_in(crate::language())
}

/// [`claude_api_key`] in a given language.
pub fn claude_api_key_in(language: Language) -> &'static str {
    match language {
        Language::German => "Claude (API-Schlüssel)",
        Language::English => "Claude (API key)",
    }
}

/// Für Claude ist noch kein API-Schlüssel hinterlegt.
pub fn claude_no_api_key() -> &'static str {
    claude_no_api_key_in(crate::language())
}

/// [`claude_no_api_key`] in a given language.
pub fn claude_no_api_key_in(language: Language) -> &'static str {
    match language {
        Language::German => "Für Claude ist noch kein API-Schlüssel hinterlegt.",
        Language::English => "No API key is stored for Claude yet.",
    }
}

/// Formatierung entfernen
pub fn clear_formatting() -> &'static str {
    clear_formatting_in(crate::language())
}

/// [`clear_formatting`] in a given language.
pub fn clear_formatting_in(language: Language) -> &'static str {
    match language {
        Language::German => "Formatierung entfernen",
        Language::English => "Clear formatting",
    }
}

/// Schließen
pub fn close() -> &'static str {
    close_in(crate::language())
}

/// [`close`] in a given language.
pub fn close_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schließen",
        Language::English => "Close",
    }
}

/// Zuklappen
pub fn collapse() -> &'static str {
    collapse_in(crate::language())
}

/// [`collapse`] in a given language.
pub fn collapse_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zuklappen",
        Language::English => "Collapse",
    }
}

/// Schwarz
pub fn color_black() -> &'static str {
    color_black_in(crate::language())
}

/// [`color_black`] in a given language.
pub fn color_black_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schwarz",
        Language::English => "Black",
    }
}

/// Blau
pub fn color_blue() -> &'static str {
    color_blue_in(crate::language())
}

/// [`color_blue`] in a given language.
pub fn color_blue_in(language: Language) -> &'static str {
    match language {
        Language::German => "Blau",
        Language::English => "Blue",
    }
}

/// Braun
pub fn color_brown() -> &'static str {
    color_brown_in(crate::language())
}

/// [`color_brown`] in a given language.
pub fn color_brown_in(language: Language) -> &'static str {
    match language {
        Language::German => "Braun",
        Language::English => "Brown",
    }
}

/// Grün
pub fn color_green() -> &'static str {
    color_green_in(crate::language())
}

/// [`color_green`] in a given language.
pub fn color_green_in(language: Language) -> &'static str {
    match language {
        Language::German => "Grün",
        Language::English => "Green",
    }
}

/// Grau
pub fn color_grey() -> &'static str {
    color_grey_in(crate::language())
}

/// [`color_grey`] in a given language.
pub fn color_grey_in(language: Language) -> &'static str {
    match language {
        Language::German => "Grau",
        Language::English => "Grey",
    }
}

/// Orange
pub fn color_orange() -> &'static str {
    color_orange_in(crate::language())
}

/// [`color_orange`] in a given language.
pub fn color_orange_in(language: Language) -> &'static str {
    match language {
        Language::German => "Orange",
        Language::English => "Orange",
    }
}

/// Lila
pub fn color_purple() -> &'static str {
    color_purple_in(crate::language())
}

/// [`color_purple`] in a given language.
pub fn color_purple_in(language: Language) -> &'static str {
    match language {
        Language::German => "Lila",
        Language::English => "Purple",
    }
}

/// Rot
pub fn color_red() -> &'static str {
    color_red_in(crate::language())
}

/// [`color_red`] in a given language.
pub fn color_red_in(language: Language) -> &'static str {
    match language {
        Language::German => "Rot",
        Language::English => "Red",
    }
}

/// Farbschema
pub fn color_scheme() -> &'static str {
    color_scheme_in(crate::language())
}

/// [`color_scheme`] in a given language.
pub fn color_scheme_in(language: Language) -> &'static str {
    match language {
        Language::German => "Farbschema",
        Language::English => "Colour scheme",
    }
}

/// Bienenstock
pub fn color_scheme_beehive() -> &'static str {
    color_scheme_beehive_in(crate::language())
}

/// [`color_scheme_beehive`] in a given language.
pub fn color_scheme_beehive_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bienenstock",
        Language::English => "Beehive",
    }
}

/// Standard
pub fn color_scheme_standard() -> &'static str {
    color_scheme_standard_in(crate::language())
}

/// [`color_scheme_standard`] in a given language.
pub fn color_scheme_standard_in(language: Language) -> &'static str {
    match language {
        Language::German => "Standard",
        Language::English => "Standard",
    }
}

/// Konto anlegen
pub fn create_account() -> &'static str {
    create_account_in(crate::language())
}

/// [`create_account`] in a given language.
pub fn create_account_in(language: Language) -> &'static str {
    match language {
        Language::German => "Konto anlegen",
        Language::English => "Create account",
    }
}

/// Löschen
pub fn delete() -> &'static str {
    delete_in(crate::language())
}

/// [`delete`] in a given language.
pub fn delete_in(language: Language) -> &'static str {
    match language {
        Language::German => "Löschen",
        Language::English => "Delete",
    }
}

/// Endgültig löschen
pub fn delete_permanently() -> &'static str {
    delete_permanently_in(crate::language())
}

/// [`delete_permanently`] in a given language.
pub fn delete_permanently_in(language: Language) -> &'static str {
    match language {
        Language::German => "Endgültig löschen",
        Language::English => "Delete permanently",
    }
}

/// Verwerfen
pub fn discard() -> &'static str {
    discard_in(crate::language())
}

/// [`discard`] in a given language.
pub fn discard_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verwerfen",
        Language::English => "Discard",
    }
}

/// Papierkorb leeren
pub fn empty_trash() -> &'static str {
    empty_trash_in(crate::language())
}

/// [`empty_trash`] in a given language.
pub fn empty_trash_in(language: Language) -> &'static str {
    match language {
        Language::German => "Papierkorb leeren",
        Language::English => "Empty trash",
    }
}

/// 1 Mail endgültig löschen? / {count} Mails endgültig löschen?
pub fn empty_trash_question(count: u64) -> String {
    empty_trash_question_in(crate::language(), count)
}

/// [`empty_trash_question`] in a given language.
pub fn empty_trash_question_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => "1 Mail endgültig löschen?".to_owned(),
        (Language::German, false) => format!("{count} Mails endgültig löschen?", count = count),
        (Language::English, true) => "Delete 1 email permanently?".to_owned(),
        (Language::English, false) => format!("Delete {count} emails permanently?", count = count),
    }
}

/// Das lässt sich nicht rückgängig machen.
pub fn empty_trash_warning() -> &'static str {
    empty_trash_warning_in(crate::language())
}

/// [`empty_trash_warning`] in a given language.
pub fn empty_trash_warning_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das lässt sich nicht rückgängig machen.",
        Language::English => "This cannot be undone.",
    }
}

/// Aufklappen
pub fn expand() -> &'static str {
    expand_in(crate::language())
}

/// [`expand`] in a given language.
pub fn expand_in(language: Language) -> &'static str {
    match language {
        Language::German => "Aufklappen",
        Language::English => "Expand",
    }
}

/// Modelle abrufen
pub fn fetch_models() -> &'static str {
    fetch_models_in(crate::language())
}

/// [`fetch_models`] in a given language.
pub fn fetch_models_in(language: Language) -> &'static str {
    match language {
        Language::German => "Modelle abrufen",
        Language::English => "Fetch models",
    }
}

/// Ältere vom Server holen
pub fn fetch_older() -> &'static str {
    fetch_older_in(crate::language())
}

/// [`fetch_older`] in a given language.
pub fn fetch_older_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ältere vom Server holen",
        Language::English => "Fetch older from the server",
    }
}

/// Ältere Mails werden geholt …
pub fn fetching_older() -> &'static str {
    fetching_older_in(crate::language())
}

/// [`fetching_older`] in a given language.
pub fn fetching_older_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ältere Mails werden geholt …",
        Language::English => "Fetching older mails …",
    }
}

/// Alle
pub fn filter_all() -> &'static str {
    filter_all_in(crate::language())
}

/// [`filter_all`] in a given language.
pub fn filter_all_in(language: Language) -> &'static str {
    match language {
        Language::German => "Alle",
        Language::English => "All",
    }
}

/// Markiert
pub fn filter_flagged() -> &'static str {
    filter_flagged_in(crate::language())
}

/// [`filter_flagged`] in a given language.
pub fn filter_flagged_in(language: Language) -> &'static str {
    match language {
        Language::German => "Markiert",
        Language::English => "Flagged",
    }
}

/// Ungelesen
pub fn filter_unread() -> &'static str {
    filter_unread_in(crate::language())
}

/// [`filter_unread`] in a given language.
pub fn filter_unread_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ungelesen",
        Language::English => "Unread",
    }
}

/// Mit Anhang
pub fn filter_with_attachment() -> &'static str {
    filter_with_attachment_in(crate::language())
}

/// [`filter_with_attachment`] in a given language.
pub fn filter_with_attachment_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mit Anhang",
        Language::English => "With attachment",
    }
}

/// Markieren
pub fn flag() -> &'static str {
    flag_in(crate::language())
}

/// [`flag`] in a given language.
pub fn flag_in(language: Language) -> &'static str {
    match language {
        Language::German => "Markieren",
        Language::English => "Flag",
    }
}

/// Ordnervorschlag
pub fn folder_suggestion() -> &'static str {
    folder_suggestion_in(crate::language())
}

/// [`folder_suggestion`] in a given language.
pub fn folder_suggestion_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ordnervorschlag",
        Language::English => "Folder suggestion",
    }
}

/// Serifenlos
pub fn font_sans() -> &'static str {
    font_sans_in(crate::language())
}

/// [`font_sans`] in a given language.
pub fn font_sans_in(language: Language) -> &'static str {
    match language {
        Language::German => "Serifenlos",
        Language::English => "Sans-serif",
    }
}

/// Mit Serifen
pub fn font_serif() -> &'static str {
    font_serif_in(crate::language())
}

/// [`font_serif`] in a given language.
pub fn font_serif_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mit Serifen",
        Language::English => "Serif",
    }
}

/// Schriftgröße
pub fn font_size() -> &'static str {
    font_size_in(crate::language())
}

/// [`font_size`] in a given language.
pub fn font_size_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schriftgröße",
        Language::English => "Font size",
    }
}

/// Formatiert
pub fn formatted() -> &'static str {
    formatted_in(crate::language())
}

/// [`formatted`] in a given language.
pub fn formatted_in(language: Language) -> &'static str {
    match language {
        Language::German => "Formatiert",
        Language::English => "Formatted",
    }
}

/// An {count} Stelle geht Formatierung verloren. / An {count} Stellen geht Formatierung verloren.
pub fn formatting_lost(count: u64) -> String {
    formatting_lost_in(crate::language(), count)
}

/// [`formatting_lost`] in a given language.
pub fn formatting_lost_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("An {count} Stelle geht Formatierung verloren.", count = count),
        (Language::German, false) => format!("An {count} Stellen geht Formatierung verloren.", count = count),
        (Language::English, true) => format!("Formatting is lost in {count} place.", count = count),
        (Language::English, false) => format!("Formatting is lost in {count} places.", count = count),
    }
}

/// Weiterleiten
pub fn forward() -> &'static str {
    forward_in(crate::language())
}

/// [`forward`] in a given language.
pub fn forward_in(language: Language) -> &'static str {
    match language {
        Language::German => "Weiterleiten",
        Language::English => "Forward",
    }
}

/// Kopie: {cc}
pub fn forward_cc(cc: impl std::fmt::Display) -> String {
    forward_cc_in(crate::language(), cc)
}

/// [`forward_cc`] in a given language.
pub fn forward_cc_in(language: Language, cc: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Kopie: {cc}", cc = cc),
        Language::English => format!("Cc: {cc}", cc = cc),
    }
}

/// Datum: {date}
pub fn forward_date(date: impl std::fmt::Display) -> String {
    forward_date_in(crate::language(), date)
}

/// [`forward_date`] in a given language.
pub fn forward_date_in(language: Language, date: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Datum: {date}", date = date),
        Language::English => format!("Date: {date}", date = date),
    }
}

/// Von: {from}
pub fn forward_from(from: impl std::fmt::Display) -> String {
    forward_from_in(crate::language(), from)
}

/// [`forward_from`] in a given language.
pub fn forward_from_in(language: Language, from: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Von: {from}", from = from),
        Language::English => format!("From: {from}", from = from),
    }
}

/// ---------- Weitergeleitete Nachricht ----------
///
/// The core recognises both languages (signature placement), so the English text must stay as it is once released.
pub fn forward_header() -> &'static str {
    forward_header_in(crate::language())
}

/// [`forward_header`] in a given language.
pub fn forward_header_in(language: Language) -> &'static str {
    match language {
        Language::German => "---------- Weitergeleitete Nachricht ----------",
        Language::English => "---------- Forwarded message ----------",
    }
}

/// Betreff: {subject}
pub fn forward_subject(subject: impl std::fmt::Display) -> String {
    forward_subject_in(crate::language(), subject)
}

/// [`forward_subject`] in a given language.
pub fn forward_subject_in(language: Language, subject: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Betreff: {subject}", subject = subject),
        Language::English => format!("Subject: {subject}", subject = subject),
    }
}

/// An: {to}
pub fn forward_to(to: impl std::fmt::Display) -> String {
    forward_to_in(crate::language(), to)
}

/// [`forward_to`] in a given language.
pub fn forward_to_in(language: Language, to: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("An: {to}", to = to),
        Language::English => format!("To: {to}", to = to),
    }
}

/// {count} Lücke ausfüllen: {gaps} / {count} Lücken ausfüllen: {gaps}
pub fn gaps_to_fill(count: u64, gaps: impl std::fmt::Display) -> String {
    gaps_to_fill_in(crate::language(), count, gaps)
}

/// [`gaps_to_fill`] in a given language.
pub fn gaps_to_fill_in(language: Language, count: u64, gaps: impl std::fmt::Display) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("{count} Lücke ausfüllen: {gaps}", count = count, gaps = gaps),
        (Language::German, false) => format!("{count} Lücken ausfüllen: {gaps}", count = count, gaps = gaps),
        (Language::English, true) => format!("{count} gap to fill in: {gaps}", count = count, gaps = gaps),
        (Language::English, false) => format!("{count} gaps to fill in: {gaps}", count = count, gaps = gaps),
    }
}

/// Überschrift 1
pub fn heading_1() -> &'static str {
    heading_1_in(crate::language())
}

/// [`heading_1`] in a given language.
pub fn heading_1_in(language: Language) -> &'static str {
    match language {
        Language::German => "Überschrift 1",
        Language::English => "Heading 1",
    }
}

/// Überschrift 2
pub fn heading_2() -> &'static str {
    heading_2_in(crate::language())
}

/// [`heading_2`] in a given language.
pub fn heading_2_in(language: Language) -> &'static str {
    match language {
        Language::German => "Überschrift 2",
        Language::English => "Heading 2",
    }
}

/// Überschrift 3
pub fn heading_3() -> &'static str {
    heading_3_in(crate::language())
}

/// [`heading_3`] in a given language.
pub fn heading_3_in(language: Language) -> &'static str {
    match language {
        Language::German => "Überschrift 3",
        Language::English => "Heading 3",
    }
}

/// Verlauf ausblenden
pub fn hide_history() -> &'static str {
    hide_history_in(crate::language())
}

/// [`hide_history`] in a given language.
pub fn hide_history_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verlauf ausblenden",
        Language::English => "Hide history",
    }
}

/// Verlauf eingeblendet
pub fn history_shown() -> &'static str {
    history_shown_in(crate::language())
}

/// [`history_shown`] in a given language.
pub fn history_shown_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verlauf eingeblendet",
        Language::English => "History shown",
    }
}

/// Bilder gesperrt: Sie verraten dem Absender, wann du liest.
pub fn images_blocked() -> &'static str {
    images_blocked_in(crate::language())
}

/// [`images_blocked`] in a given language.
pub fn images_blocked_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bilder gesperrt: Sie verraten dem Absender, wann du liest.",
        Language::English => "Images blocked: they tell the sender when you read.",
    }
}

/// Bilder gesperrt
pub fn images_blocked_short() -> &'static str {
    images_blocked_short_in(crate::language())
}

/// [`images_blocked_short`] in a given language.
pub fn images_blocked_short_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bilder gesperrt",
        Language::English => "Images blocked",
    }
}

/// Bilder von {sender} laden automatisch.
pub fn images_load_automatically_from(sender: impl std::fmt::Display) -> String {
    images_load_automatically_from_in(crate::language(), sender)
}

/// [`images_load_automatically_from`] in a given language.
pub fn images_load_automatically_from_in(language: Language, sender: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Bilder von {sender} laden automatisch.", sender = sender),
        Language::English => format!("Images from {sender} load automatically.", sender = sender),
    }
}

/// auf {name}
pub fn in_reply_to(name: impl std::fmt::Display) -> String {
    in_reply_to_in(crate::language(), name)
}

/// [`in_reply_to`] in a given language.
pub fn in_reply_to_in(language: Language, name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("auf {name}", name = name),
        Language::English => format!("to {name}", name = name),
    }
}

/// auf deine Nachricht
///
/// Under a message that answers one further up: “in reply to your message”.
pub fn in_reply_to_you() -> &'static str {
    in_reply_to_you_in(crate::language())
}

/// [`in_reply_to_you`] in a given language.
pub fn in_reply_to_you_in(language: Language) -> &'static str {
    match language {
        Language::German => "auf deine Nachricht",
        Language::English => "to your message",
    }
}

/// HTML einfügen …
pub fn insert_html_ellipsis() -> &'static str {
    insert_html_ellipsis_in(crate::language())
}

/// [`insert_html_ellipsis`] in a given language.
pub fn insert_html_ellipsis_in(language: Language) -> &'static str {
    match language {
        Language::German => "HTML einfügen …",
        Language::English => "Insert HTML …",
    }
}

/// https://… oder name@…
pub fn link_hint() -> &'static str {
    link_hint_in(crate::language())
}

/// [`link_hint`] in a given language.
pub fn link_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "https://… oder name@…",
        Language::English => "https://… or name@…",
    }
}

/// Aus Datei laden …
pub fn load_from_file() -> &'static str {
    load_from_file_in(crate::language())
}

/// [`load_from_file`] in a given language.
pub fn load_from_file_in(language: Language) -> &'static str {
    match language {
        Language::German => "Aus Datei laden …",
        Language::English => "Load from file …",
    }
}

/// Bilder laden
pub fn load_images() -> &'static str {
    load_images_in(crate::language())
}

/// [`load_images`] in a given language.
pub fn load_images_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bilder laden",
        Language::English => "Load images",
    }
}

/// Bilder automatisch laden
pub fn load_images_automatically() -> &'static str {
    load_images_automatically_in(crate::language())
}

/// [`load_images_automatically`] in a given language.
pub fn load_images_automatically_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bilder automatisch laden",
        Language::English => "Load images automatically",
    }
}

/// Anmeldung
pub fn login() -> &'static str {
    login_in(crate::language())
}

/// [`login`] in a given language.
pub fn login_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anmeldung",
        Language::English => "Login",
    }
}

/// Schrift in Mails
pub fn mail_font() -> &'static str {
    mail_font_in(crate::language())
}

/// [`mail_font`] in a given language.
pub fn mail_font_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schrift in Mails",
        Language::English => "Font in mails",
    }
}

/// Für Mails, die keine Schrift nennen. Thunderbird zeigt sie serifenlos.
pub fn mail_font_hint() -> &'static str {
    mail_font_hint_in(crate::language())
}

/// [`mail_font_hint`] in a given language.
pub fn mail_font_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Für Mails, die keine Schrift nennen. Thunderbird zeigt sie serifenlos.",
        Language::English => "For mails that name no font. Thunderbird shows them sans-serif.",
    }
}

/// Als gelesen markieren
pub fn mark_read() -> &'static str {
    mark_read_in(crate::language())
}

/// [`mark_read`] in a given language.
pub fn mark_read_in(language: Language) -> &'static str {
    match language {
        Language::German => "Als gelesen markieren",
        Language::English => "Mark as read",
    }
}

/// Als ungelesen markieren
pub fn mark_unread() -> &'static str {
    mark_unread_in(crate::language())
}

/// [`mark_unread`] in a given language.
pub fn mark_unread_in(language: Language) -> &'static str {
    match language {
        Language::German => "Als ungelesen markieren",
        Language::English => "Mark as unread",
    }
}

/// Nachricht
pub fn message() -> &'static str {
    message_in(crate::language())
}

/// [`message`] in a given language.
pub fn message_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nachricht",
        Language::English => "Message",
    }
}

/// Die Nachricht ist leer.
pub fn message_empty() -> &'static str {
    message_empty_in(crate::language())
}

/// [`message_empty`] in a given language.
pub fn message_empty_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Nachricht ist leer.",
        Language::English => "The message is empty.",
    }
}

/// Modell
pub fn model() -> &'static str {
    model_in(crate::language())
}

/// [`model`] in a given language.
pub fn model_in(language: Language) -> &'static str {
    match language {
        Language::German => "Modell",
        Language::English => "Model",
    }
}

/// Verschieben nach
pub fn move_to() -> &'static str {
    move_to_in(crate::language())
}

/// [`move_to`] in a given language.
pub fn move_to_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verschieben nach",
        Language::English => "Move to",
    }
}

/// Verschieben nach {name}
///
/// Button. {name} is the folder's whole path, e.g. Kunden / Müller.
pub fn move_to_folder_named(name: impl std::fmt::Display) -> String {
    move_to_folder_named_in(crate::language(), name)
}

/// [`move_to_folder_named`] in a given language.
pub fn move_to_folder_named_in(language: Language, name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Verschieben nach {name}", name = name),
        Language::English => format!("Move to {name}", name = name),
    }
}

/// Ohne Passwort geht es nicht.
pub fn needs_password() -> &'static str {
    needs_password_in(crate::language())
}

/// [`needs_password`] in a given language.
pub fn needs_password_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ohne Passwort geht es nicht.",
        Language::English => "A password is required.",
    }
}

/// Ohne Server geht es nicht.
pub fn needs_server() -> &'static str {
    needs_server_in(crate::language())
}

/// [`needs_server`] in a given language.
pub fn needs_server_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ohne Server geht es nicht.",
        Language::English => "A server is required.",
    }
}

/// Neuer API-Schlüssel
pub fn new_api_key() -> &'static str {
    new_api_key_in(crate::language())
}

/// [`new_api_key`] in a given language.
pub fn new_api_key_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neuer API-Schlüssel",
        Language::English => "New API key",
    }
}

/// Neue Post
pub fn new_mail() -> &'static str {
    new_mail_in(crate::language())
}

/// [`new_mail`] in a given language.
pub fn new_mail_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neue Post",
        Language::English => "New mail",
    }
}

/// {count} neue Nachricht / {count} neue Nachrichten
///
/// Heading of a notification for several new mails; never shown for one.
pub fn new_messages_count(count: u64) -> String {
    new_messages_count_in(crate::language(), count)
}

/// [`new_messages_count`] in a given language.
pub fn new_messages_count_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("{count} neue Nachricht", count = count),
        (Language::German, false) => format!("{count} neue Nachrichten", count = count),
        (Language::English, true) => format!("{count} new message", count = count),
        (Language::English, false) => format!("{count} new messages", count = count),
    }
}

/// Nächste Woche
pub fn next_week() -> &'static str {
    next_week_in(crate::language())
}

/// [`next_week`] in a given language.
pub fn next_week_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nächste Woche",
        Language::English => "Next week",
    }
}

/// Kein Konto in diesem Bereich.
pub fn no_account_in_area() -> &'static str {
    no_account_in_area_in(crate::language())
}

/// [`no_account_in_area`] in a given language.
pub fn no_account_in_area_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kein Konto in diesem Bereich.",
        Language::English => "No account in this area.",
    }
}

/// Noch kein Konto eingerichtet.
pub fn no_account_yet() -> &'static str {
    no_account_yet_in(crate::language())
}

/// [`no_account_yet`] in a given language.
pub fn no_account_yet_in(language: Language) -> &'static str {
    match language {
        Language::German => "Noch kein Konto eingerichtet.",
        Language::English => "No account set up yet.",
    }
}

/// Ohne Farbe
pub fn no_color() -> &'static str {
    no_color_in(crate::language())
}

/// [`no_color`] in a given language.
pub fn no_color_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ohne Farbe",
        Language::English => "No colour",
    }
}

/// Kein passender Ordner
pub fn no_fitting_folder() -> &'static str {
    no_fitting_folder_in(crate::language())
}

/// [`no_fitting_folder`] in a given language.
pub fn no_fitting_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kein passender Ordner",
        Language::English => "No fitting folder",
    }
}

/// Keine Nachrichten in diesem Ordner.
pub fn no_messages_in_folder() -> &'static str {
    no_messages_in_folder_in(crate::language())
}

/// [`no_messages_in_folder`] in a given language.
pub fn no_messages_in_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine Nachrichten in diesem Ordner.",
        Language::English => "No messages in this folder.",
    }
}

/// Keine Fehler gefunden.
pub fn no_mistakes_found() -> &'static str {
    no_mistakes_found_in(crate::language())
}

/// [`no_mistakes_found`] in a given language.
pub fn no_mistakes_found_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine Fehler gefunden.",
        Language::English => "No mistakes found.",
    }
}

/// Keine älteren Mails in diesem Ordner.
pub fn no_older_mails() -> &'static str {
    no_older_mails_in(crate::language())
}

/// [`no_older_mails`] in a given language.
pub fn no_older_mails_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine älteren Mails in diesem Ordner.",
        Language::English => "No older mails in this folder.",
    }
}

/// Es gibt noch keinen eigenen Text.
pub fn no_own_text_yet() -> &'static str {
    no_own_text_yet_in(crate::language())
}

/// [`no_own_text_yet`] in a given language.
pub fn no_own_text_yet_in(language: Language) -> &'static str {
    match language {
        Language::German => "Es gibt noch keinen eigenen Text.",
        Language::English => "There is no text of your own yet.",
    }
}

/// (kein Betreff)
pub fn no_subject_notification() -> &'static str {
    no_subject_notification_in(crate::language())
}

/// [`no_subject_notification`] in a given language.
pub fn no_subject_notification_in(language: Language) -> &'static str {
    match language {
        Language::German => "(kein Betreff)",
        Language::English => "(no subject)",
    }
}

/// Nicht geholt: {reason}
pub fn not_fetched(reason: impl std::fmt::Display) -> String {
    not_fetched_in(crate::language(), reason)
}

/// [`not_fetched`] in a given language.
pub fn not_fetched_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Nicht geholt: {reason}", reason = reason),
        Language::English => format!("Not fetched: {reason}", reason = reason),
    }
}

/// Der Text ist gleich geblieben.
pub fn nothing_rephrased() -> &'static str {
    nothing_rephrased_in(crate::language())
}

/// [`nothing_rephrased`] in a given language.
pub fn nothing_rephrased_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Text ist gleich geblieben.",
        Language::English => "The text stayed the same.",
    }
}

/// Benachrichtigungen
pub fn notifications() -> &'static str {
    notifications_in(crate::language())
}

/// [`notifications`] in a given language.
pub fn notifications_in(language: Language) -> &'static str {
    match language {
        Language::German => "Benachrichtigungen",
        Language::English => "Notifications",
    }
}

/// Nummerierte Liste
pub fn numbered_list() -> &'static str {
    numbered_list_in(crate::language())
}

/// [`numbered_list`] in a given language.
pub fn numbered_list_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nummerierte Liste",
        Language::English => "Numbered list",
    }
}

/// Aus
pub fn off() -> &'static str {
    off_in(crate::language())
}

/// [`off`] in a given language.
pub fn off_in(language: Language) -> &'static str {
    match language {
        Language::German => "Aus",
        Language::English => "Off",
    }
}

/// {count} ältere Nachricht / {count} ältere Nachrichten
///
/// The apps showed only the plural form; the singular is new.
pub fn older_messages(count: u64) -> String {
    older_messages_in(crate::language(), count)
}

/// [`older_messages`] in a given language.
pub fn older_messages_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("{count} ältere Nachricht", count = count),
        (Language::German, false) => format!("{count} ältere Nachrichten", count = count),
        (Language::English, true) => format!("{count} older message", count = count),
        (Language::English, false) => format!("{count} older messages", count = count),
    }
}

/// Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das kann eine Weile dauern.
///
/// Second sentence after suggesting_reply, proofreading and rephrasing.
pub fn ollama_may_load_model() -> &'static str {
    ollama_may_load_model_in(crate::language())
}

/// [`ollama_may_load_model`] in a given language.
pub fn ollama_may_load_model_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das kann eine Weile dauern.",
        Language::English => "If the model is not loaded yet, Ollama loads it first; that can take a while.",
    }
}

/// Nur Mails auf diesem Gerät.
pub fn only_mails_on_device() -> &'static str {
    only_mails_on_device_in(crate::language())
}

/// [`only_mails_on_device`] in a given language.
pub fn only_mails_on_device_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nur Mails auf diesem Gerät.",
        Language::English => "Only mails on this device.",
    }
}

/// Öffnen
pub fn open() -> &'static str {
    open_in(crate::language())
}

/// [`open`] in a given language.
pub fn open_in(language: Language) -> &'static str {
    match language {
        Language::German => "Öffnen",
        Language::English => "Open",
    }
}

/// Im Browser öffnen
pub fn open_in_browser() -> &'static str {
    open_in_browser_in(crate::language())
}

/// [`open_in_browser`] in a given language.
pub fn open_in_browser_in(language: Language) -> &'static str {
    match language {
        Language::German => "Im Browser öffnen",
        Language::English => "Open in browser",
    }
}

/// Verweis öffnen?
pub fn open_link_question() -> &'static str {
    open_link_question_in(crate::language())
}

/// [`open_link_question`] in a given language.
pub fn open_link_question_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verweis öffnen?",
        Language::English => "Open link?",
    }
}

/// von Claude
pub fn origin_claude() -> &'static str {
    origin_claude_in(crate::language())
}

/// [`origin_claude`] in a given language.
pub fn origin_claude_in(language: Language) -> &'static str {
    match language {
        Language::German => "von Claude",
        Language::English => "by Claude",
    }
}

/// von Claude (Abo)
pub fn origin_claude_subscription() -> &'static str {
    origin_claude_subscription_in(crate::language())
}

/// [`origin_claude_subscription`] in a given language.
pub fn origin_claude_subscription_in(language: Language) -> &'static str {
    match language {
        Language::German => "von Claude (Abo)",
        Language::English => "by Claude (subscription)",
    }
}

/// von Ollama {model}
pub fn origin_ollama(model: impl std::fmt::Display) -> String {
    origin_ollama_in(crate::language(), model)
}

/// [`origin_ollama`] in a given language.
pub fn origin_ollama_in(language: Language, model: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("von Ollama {model}", model = model),
        Language::English => format!("by Ollama {model}", model = model),
    }
}

/// Originalansicht
pub fn original_view() -> &'static str {
    original_view_in(crate::language())
}

/// [`original_view`] in a given language.
pub fn original_view_in(language: Language) -> &'static str {
    match language {
        Language::German => "Originalansicht",
        Language::English => "Original view",
    }
}

/// Postausgang (SMTP)
pub fn outgoing_smtp() -> &'static str {
    outgoing_smtp_in(crate::language())
}

/// [`outgoing_smtp`] in a given language.
pub fn outgoing_smtp_in(language: Language) -> &'static str {
    match language {
        Language::German => "Postausgang (SMTP)",
        Language::English => "Outgoing (SMTP)",
    }
}

/// Der Text ist zu lang für den Assistenten (Zeichen: {chars}, höchstens {limit}).
pub fn own_text_too_long(chars: u64, limit: u64) -> String {
    own_text_too_long_in(crate::language(), chars, limit)
}

/// [`own_text_too_long`] in a given language.
pub fn own_text_too_long_in(language: Language, chars: u64, limit: u64) -> String {
    match language {
        Language::German => format!("Der Text ist zu lang für den Assistenten (Zeichen: {chars}, höchstens {limit}).", chars = chars, limit = limit),
        Language::English => format!("The text is too long for the assistant (characters: {chars}, at most {limit}).", chars = chars, limit = limit),
    }
}

/// Passwort
pub fn password() -> &'static str {
    password_in(crate::language())
}

/// [`password`] in a given language.
pub fn password_in(language: Language) -> &'static str {
    match language {
        Language::German => "Passwort",
        Language::English => "Password",
    }
}

/// Datum wählen…
pub fn pick_date() -> &'static str {
    pick_date_in(crate::language())
}

/// [`pick_date`] in a given language.
pub fn pick_date_in(language: Language) -> &'static str {
    match language {
        Language::German => "Datum wählen…",
        Language::English => "Pick a date…",
    }
}

/// Erst eine Quelle wählen.
pub fn pick_source_first() -> &'static str {
    pick_source_first_in(crate::language())
}

/// [`pick_source_first`] in a given language.
pub fn pick_source_first_in(language: Language) -> &'static str {
    match language {
        Language::German => "Erst eine Quelle wählen.",
        Language::English => "Pick a source first.",
    }
}

/// Nur Text
pub fn plain_text() -> &'static str {
    plain_text_in(crate::language())
}

/// [`plain_text`] in a given language.
pub fn plain_text_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nur Text",
        Language::English => "Plain text",
    }
}

/// Schlichte Ansicht
pub fn plain_view() -> &'static str {
    plain_view_in(crate::language())
}

/// [`plain_view`] in a given language.
pub fn plain_view_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schlichte Ansicht",
        Language::English => "Plain view",
    }
}

/// Rechtschreibung
///
/// Button in the compose window.
pub fn proofread() -> &'static str {
    proofread_in(crate::language())
}

/// [`proofread`] in a given language.
pub fn proofread_in(language: Language) -> &'static str {
    match language {
        Language::German => "Rechtschreibung",
        Language::English => "Proofread",
    }
}

/// {who} prüft die Rechtschreibung …
///
/// {who} as in summarizing.
pub fn proofreading(who: impl std::fmt::Display) -> String {
    proofreading_in(crate::language(), who)
}

/// [`proofreading`] in a given language.
pub fn proofreading_in(language: Language, who: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{who} prüft die Rechtschreibung …", who = who),
        Language::English => format!("{who} is proofreading …", who = who),
    }
}

/// Protokoll
pub fn protocol() -> &'static str {
    protocol_in(crate::language())
}

/// [`protocol`] in a given language.
pub fn protocol_in(language: Language) -> &'static str {
    match language {
        Language::German => "Protokoll",
        Language::English => "Protocol",
    }
}

/// Am {date} schrieb {sender}:
///
/// Above the quote of a reply; goes into the mail, in the app's language. The core recognises the line by its trailing colon.
pub fn quote_attribution(date: impl std::fmt::Display, sender: impl std::fmt::Display) -> String {
    quote_attribution_in(crate::language(), date, sender)
}

/// [`quote_attribution`] in a given language.
pub fn quote_attribution_in(language: Language, date: impl std::fmt::Display, sender: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Am {date} schrieb {sender}:", date = date, sender = sender),
        Language::English => format!("On {date}, {sender} wrote:", date = date, sender = sender),
    }
}

/// Lesen
pub fn reading() -> &'static str {
    reading_in(crate::language())
}

/// [`reading`] in a given language.
pub fn reading_in(language: Language) -> &'static str {
    match language {
        Language::German => "Lesen",
        Language::English => "Reading",
    }
}

/// Entfernen
pub fn remove() -> &'static str {
    remove_in(crate::language())
}

/// [`remove`] in a given language.
pub fn remove_in(language: Language) -> &'static str {
    match language {
        Language::German => "Entfernen",
        Language::English => "Remove",
    }
}

/// Konto entfernen
pub fn remove_account() -> &'static str {
    remove_account_in(crate::language())
}

/// [`remove_account`] in a given language.
pub fn remove_account_in(language: Language) -> &'static str {
    match language {
        Language::German => "Konto entfernen",
        Language::English => "Remove account",
    }
}

/// Umformulieren
///
/// Button in the compose window.
pub fn rephrase() -> &'static str {
    rephrase_in(crate::language())
}

/// [`rephrase`] in a given language.
pub fn rephrase_in(language: Language) -> &'static str {
    match language {
        Language::German => "Umformulieren",
        Language::English => "Rephrase",
    }
}

/// Umformulieren:
///
/// Before the five directions.
pub fn rephrase_how() -> &'static str {
    rephrase_how_in(crate::language())
}

/// [`rephrase_how`] in a given language.
pub fn rephrase_how_in(language: Language) -> &'static str {
    match language {
        Language::German => "Umformulieren:",
        Language::English => "Rephrase:",
    }
}

/// {who} formuliert um …
///
/// {who} as in summarizing.
pub fn rephrasing(who: impl std::fmt::Display) -> String {
    rephrasing_in(crate::language(), who)
}

/// [`rephrasing`] in a given language.
pub fn rephrasing_in(language: Language, who: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{who} formuliert um …", who = who),
        Language::English => format!("{who} is rephrasing …", who = who),
    }
}

/// Antworten
pub fn reply() -> &'static str {
    reply_in(crate::language())
}

/// [`reply`] in a given language.
pub fn reply_in(language: Language) -> &'static str {
    match language {
        Language::German => "Antworten",
        Language::English => "Reply",
    }
}

/// Allen antworten
pub fn reply_all() -> &'static str {
    reply_all_in(crate::language())
}

/// [`reply_all`] in a given language.
pub fn reply_all_in(language: Language) -> &'static str {
    match language {
        Language::German => "Allen antworten",
        Language::English => "Reply all",
    }
}

/// Antwortvorschlag
pub fn reply_suggestion() -> &'static str {
    reply_suggestion_in(crate::language())
}

/// [`reply_suggestion`] in a given language.
pub fn reply_suggestion_in(language: Language) -> &'static str {
    match language {
        Language::German => "Antwortvorschlag",
        Language::English => "Reply suggestion",
    }
}

/// Der Vorschlag liegt bereit. Er wird ein Entwurf; gesendet wird erst, wenn du auf „Senden“ drückst.
pub fn reply_suggestion_ready() -> &'static str {
    reply_suggestion_ready_in(crate::language())
}

/// [`reply_suggestion_ready`] in a given language.
pub fn reply_suggestion_ready_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Vorschlag liegt bereit. Er wird ein Entwurf; gesendet wird erst, wenn du auf „Senden“ drückst.",
        Language::English => "The suggestion is ready. It becomes a draft; it is sent only when you press “Send”.",
    }
}

/// Erneut versuchen
pub fn retry() -> &'static str {
    retry_in(crate::language())
}

/// [`retry`] in a given language.
pub fn retry_in(language: Language) -> &'static str {
    match language {
        Language::German => "Erneut versuchen",
        Language::English => "Try again",
    }
}

/// Ändern
pub fn revise_reply() -> &'static str {
    revise_reply_in(crate::language())
}

/// [`revise_reply`] in a given language.
pub fn revise_reply_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ändern",
        Language::English => "Revise",
    }
}

/// Was soll anders sein? Zum Beispiel: fünf Termine vorschlagen
pub fn revise_reply_placeholder() -> &'static str {
    revise_reply_placeholder_in(crate::language())
}

/// [`revise_reply_placeholder`] in a given language.
pub fn revise_reply_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Was soll anders sein? Zum Beispiel: fünf Termine vorschlagen",
        Language::English => "What should be different? For example: suggest five dates",
    }
}

/// Gespräch, Entwurf und Anweisungen sind zusammen zu lang für den Assistenten (Zeichen: {chars}, höchstens {limit}). Fass dich kürzer oder lass die Antwort neu vorschlagen.
pub fn revise_too_long(chars: u64, limit: u64) -> String {
    revise_too_long_in(crate::language(), chars, limit)
}

/// [`revise_too_long`] in a given language.
pub fn revise_too_long_in(language: Language, chars: u64, limit: u64) -> String {
    match language {
        Language::German => format!("Gespräch, Entwurf und Anweisungen sind zusammen zu lang für den Assistenten (Zeichen: {chars}, höchstens {limit}). Fass dich kürzer oder lass die Antwort neu vorschlagen.", chars = chars, limit = limit),
        Language::English => format!("Conversation, draft and instructions together are too long for the assistant (characters: {chars}, at most {limit}). Be briefer or have the reply suggested anew.", chars = chars, limit = limit),
    }
}

/// Eingearbeitet: {instructions}
///
/// Under the suggestion: the instructions of this round, separated by a dot.
pub fn revised_by(instructions: impl std::fmt::Display) -> String {
    revised_by_in(crate::language(), instructions)
}

/// [`revised_by`] in a given language.
pub fn revised_by_in(language: Language, instructions: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Eingearbeitet: {instructions}", instructions = instructions),
        Language::English => format!("Worked in: {instructions}", instructions = instructions),
    }
}

/// {who} überarbeitet den Vorschlag …
///
/// {who} as in summarizing.
pub fn revising_reply(who: impl std::fmt::Display) -> String {
    revising_reply_in(crate::language(), who)
}

/// [`revising_reply`] in a given language.
pub fn revising_reply_in(language: Language, who: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{who} überarbeitet den Vorschlag …", who = who),
        Language::English => format!("{who} is revising the suggestion …", who = who),
    }
}

/// Speichern
pub fn save() -> &'static str {
    save_in(crate::language())
}

/// [`save`] in a given language.
pub fn save_in(language: Language) -> &'static str {
    match language {
        Language::German => "Speichern",
        Language::English => "Save",
    }
}

/// Gespeichert
pub fn saved() -> &'static str {
    saved_in(crate::language())
}

/// [`saved`] in a given language.
pub fn saved_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gespeichert",
        Language::English => "Saved",
    }
}

/// Gespeichert. {sentence}
pub fn saved_sentence(sentence: impl std::fmt::Display) -> String {
    saved_sentence_in(crate::language(), sentence)
}

/// [`saved_sentence`] in a given language.
pub fn saved_sentence_in(language: Language, sentence: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Gespeichert. {sentence}", sentence = sentence),
        Language::English => format!("Saved. {sentence}", sentence = sentence),
    }
}

/// Suche
pub fn search() -> &'static str {
    search_in(crate::language())
}

/// [`search`] in a given language.
pub fn search_in(language: Language) -> &'static str {
    match language {
        Language::German => "Suche",
        Language::English => "Search",
    }
}

/// Auch auf dem Server suchen
pub fn search_on_server() -> &'static str {
    search_on_server_in(crate::language())
}

/// [`search_on_server`] in a given language.
pub fn search_on_server_in(language: Language) -> &'static str {
    match language {
        Language::German => "Auch auf dem Server suchen",
        Language::English => "Also search on the server",
    }
}

/// Auch auf dem Server gesucht.
pub fn searched_on_server() -> &'static str {
    searched_on_server_in(crate::language())
}

/// [`searched_on_server`] in a given language.
pub fn searched_on_server_in(language: Language) -> &'static str {
    match language {
        Language::German => "Auch auf dem Server gesucht.",
        Language::English => "Also searched on the server.",
    }
}

/// Suche auf dem Server …
pub fn searching_on_server() -> &'static str {
    searching_on_server_in(crate::language())
}

/// [`searching_on_server`] in a given language.
pub fn searching_on_server_in(language: Language) -> &'static str {
    match language {
        Language::German => "Suche auf dem Server …",
        Language::English => "Searching on the server …",
    }
}

/// {count} ausgewählt / {count} ausgewählt
pub fn selected_count(count: u64) -> String {
    selected_count_in(crate::language(), count)
}

/// [`selected_count`] in a given language.
pub fn selected_count_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("{count} ausgewählt", count = count),
        (Language::German, false) => format!("{count} ausgewählt", count = count),
        (Language::English, true) => format!("{count} selected", count = count),
        (Language::English, false) => format!("{count} selected", count = count),
    }
}

/// Markiert ist nur Zitat oder Signatur. Der Assistent ändert nur deinen eigenen Text.
pub fn selection_not_own_text() -> &'static str {
    selection_not_own_text_in(crate::language())
}

/// [`selection_not_own_text`] in a given language.
pub fn selection_not_own_text_in(language: Language) -> &'static str {
    match language {
        Language::German => "Markiert ist nur Zitat oder Signatur. Der Assistent ändert nur deinen eigenen Text.",
        Language::English => "Only quote or signature is selected. The assistant changes only your own text.",
    }
}

/// Senden
pub fn send() -> &'static str {
    send_in(crate::language())
}

/// [`send`] in a given language.
pub fn send_in(language: Language) -> &'static str {
    match language {
        Language::German => "Senden",
        Language::English => "Send",
    }
}

/// Trotzdem senden
pub fn send_anyway() -> &'static str {
    send_anyway_in(crate::language())
}

/// [`send_anyway`] in a given language.
pub fn send_anyway_in(language: Language) -> &'static str {
    match language {
        Language::German => "Trotzdem senden",
        Language::English => "Send anyway",
    }
}

/// Absender nicht bestätigt
pub fn sender_not_verified_short() -> &'static str {
    sender_not_verified_short_in(crate::language())
}

/// [`sender_not_verified_short`] in a given language.
pub fn sender_not_verified_short_in(language: Language) -> &'static str {
    match language {
        Language::German => "Absender nicht bestätigt",
        Language::English => "Sender not verified",
    }
}

/// Gesendet.
pub fn sent_done() -> &'static str {
    sent_done_in(crate::language())
}

/// [`sent_done`] in a given language.
pub fn sent_done_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gesendet.",
        Language::English => "Sent.",
    }
}

/// Einstellungen
pub fn settings() -> &'static str {
    settings_in(crate::language())
}

/// [`settings`] in a given language.
pub fn settings_in(language: Language) -> &'static str {
    match language {
        Language::German => "Einstellungen",
        Language::English => "Settings",
    }
}

/// Einstellungen → Assistent
pub fn settings_assistant() -> &'static str {
    settings_assistant_in(crate::language())
}

/// [`settings_assistant`] in a given language.
pub fn settings_assistant_in(language: Language) -> &'static str {
    match language {
        Language::German => "Einstellungen → Assistent",
        Language::English => "Settings → Assistant",
    }
}

/// Signatur kürzen
pub fn shorten_signature() -> &'static str {
    shorten_signature_in(crate::language())
}

/// [`shorten_signature`] in a given language.
pub fn shorten_signature_in(language: Language) -> &'static str {
    match language {
        Language::German => "Signatur kürzen",
        Language::English => "Shorten signature",
    }
}

/// Anzeigen
pub fn show() -> &'static str {
    show_in(crate::language())
}

/// [`show`] in a given language.
pub fn show_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anzeigen",
        Language::English => "Show",
    }
}

/// Verlauf zeigen
pub fn show_history() -> &'static str {
    show_history_in(crate::language())
}

/// [`show_history`] in a given language.
pub fn show_history_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verlauf zeigen",
        Language::English => "Show history",
    }
}

/// Signatur
pub fn signature() -> &'static str {
    signature_in(crate::language())
}

/// [`signature`] in a given language.
pub fn signature_in(language: Language) -> &'static str {
    match language {
        Language::German => "Signatur",
        Language::English => "Signature",
    }
}

/// Signatur wie zuvor: {row}
pub fn signature_as_before(row: impl std::fmt::Display) -> String {
    signature_as_before_in(crate::language(), row)
}

/// [`signature_as_before`] in a given language.
pub fn signature_as_before_in(language: Language, row: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Signatur wie zuvor: {row}", row = row),
        Language::English => format!("Signature as before: {row}", row = row),
    }
}

/// Groß
pub fn size_large() -> &'static str {
    size_large_in(crate::language())
}

/// [`size_large`] in a given language.
pub fn size_large_in(language: Language) -> &'static str {
    match language {
        Language::German => "Groß",
        Language::English => "Large",
    }
}

/// Normal
pub fn size_normal() -> &'static str {
    size_normal_in(crate::language())
}

/// [`size_normal`] in a given language.
pub fn size_normal_in(language: Language) -> &'static str {
    match language {
        Language::German => "Normal",
        Language::English => "Normal",
    }
}

/// Klein
pub fn size_small() -> &'static str {
    size_small_in(crate::language())
}

/// [`size_small`] in a given language.
pub fn size_small_in(language: Language) -> &'static str {
    match language {
        Language::German => "Klein",
        Language::English => "Small",
    }
}

/// Schlummern
///
/// The action. The folder's displayed name is folder_snoozed (core).
pub fn snooze() -> &'static str {
    snooze_in(crate::language())
}

/// [`snooze`] in a given language.
pub fn snooze_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schlummern",
        Language::English => "Snooze",
    }
}

/// Schlummern bis
pub fn snooze_until() -> &'static str {
    snooze_until_in(crate::language())
}

/// [`snooze_until`] in a given language.
pub fn snooze_until_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schlummern bis",
        Language::English => "Snooze until",
    }
}

/// Neueste zuerst
pub fn sort_newest_first() -> &'static str {
    sort_newest_first_in(crate::language())
}

/// [`sort_newest_first`] in a given language.
pub fn sort_newest_first_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neueste zuerst",
        Language::English => "Newest first",
    }
}

/// Älteste zuerst
pub fn sort_oldest_first() -> &'static str {
    sort_oldest_first_in(crate::language())
}

/// [`sort_oldest_first`] in a given language.
pub fn sort_oldest_first_in(language: Language) -> &'static str {
    match language {
        Language::German => "Älteste zuerst",
        Language::English => "Oldest first",
    }
}

/// Absender A–Z
pub fn sort_sender() -> &'static str {
    sort_sender_in(crate::language())
}

/// [`sort_sender`] in a given language.
pub fn sort_sender_in(language: Language) -> &'static str {
    match language {
        Language::German => "Absender A–Z",
        Language::English => "Sender A–Z",
    }
}

/// Sortieren (dieser Ordner)
pub fn sort_this_folder() -> &'static str {
    sort_this_folder_in(crate::language())
}

/// [`sort_this_folder`] in a given language.
pub fn sort_this_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sortieren (dieser Ordner)",
        Language::English => "Sort (this folder)",
    }
}

/// Quelle
pub fn source() -> &'static str {
    source_in(crate::language())
}

/// [`source`] in a given language.
pub fn source_in(language: Language) -> &'static str {
    match language {
        Language::German => "Quelle",
        Language::English => "Source",
    }
}

/// Welches Modell der Assistent benutzt. Ohne Quelle ist RustyMail ein Mail-Client ohne Assistent.
pub fn source_explained() -> &'static str {
    source_explained_in(crate::language())
}

/// [`source_explained`] in a given language.
pub fn source_explained_in(language: Language) -> &'static str {
    match language {
        Language::German => "Welches Modell der Assistent benutzt. Ohne Quelle ist RustyMail ein Mail-Client ohne Assistent.",
        Language::English => "Which model the assistant uses. Without a source RustyMail is a mail client without an assistant.",
    }
}

/// Nicht mehr automatisch laden
pub fn stop_loading_automatically() -> &'static str {
    stop_loading_automatically_in(crate::language())
}

/// [`stop_loading_automatically`] in a given language.
pub fn stop_loading_automatically_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nicht mehr automatisch laden",
        Language::English => "Stop loading automatically",
    }
}

/// Durchgestrichen
pub fn strikethrough() -> &'static str {
    strikethrough_in(crate::language())
}

/// [`strikethrough`] in a given language.
pub fn strikethrough_in(language: Language) -> &'static str {
    match language {
        Language::German => "Durchgestrichen",
        Language::English => "Strikethrough",
    }
}

/// Betreff
pub fn subject() -> &'static str {
    subject_in(crate::language())
}

/// [`subject`] in a given language.
pub fn subject_in(language: Language) -> &'static str {
    match language {
        Language::German => "Betreff",
        Language::English => "Subject",
    }
}

/// Ordner vorschlagen
pub fn suggest_folder() -> &'static str {
    suggest_folder_in(crate::language())
}

/// [`suggest_folder`] in a given language.
pub fn suggest_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ordner vorschlagen",
        Language::English => "Suggest folder",
    }
}

/// Antwort vorschlagen
pub fn suggest_reply() -> &'static str {
    suggest_reply_in(crate::language())
}

/// [`suggest_reply`] in a given language.
pub fn suggest_reply_in(language: Language) -> &'static str {
    match language {
        Language::German => "Antwort vorschlagen",
        Language::English => "Suggest reply",
    }
}

/// {who} sucht einen passenden Ordner …
///
/// {who} as in summarizing.
pub fn suggesting_folder(who: impl std::fmt::Display) -> String {
    suggesting_folder_in(crate::language(), who)
}

/// [`suggesting_folder`] in a given language.
pub fn suggesting_folder_in(language: Language, who: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{who} sucht einen passenden Ordner …", who = who),
        Language::English => format!("{who} is looking for a fitting folder …", who = who),
    }
}

/// {who} schreibt einen Antwortvorschlag …
///
/// {who} as in summarizing.
pub fn suggesting_reply(who: impl std::fmt::Display) -> String {
    suggesting_reply_in(crate::language(), who)
}

/// [`suggesting_reply`] in a given language.
pub fn suggesting_reply_in(language: Language, who: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{who} schreibt einen Antwortvorschlag …", who = who),
        Language::English => format!("{who} is writing a reply suggestion …", who = who),
    }
}

/// Vorschlag {origin} · bitte prüfen
pub fn suggestion_check(origin: impl std::fmt::Display) -> String {
    suggestion_check_in(crate::language(), origin)
}

/// [`suggestion_check`] in a given language.
pub fn suggestion_check_in(language: Language, origin: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Vorschlag {origin} · bitte prüfen", origin = origin),
        Language::English => format!("Suggestion {origin} · please check", origin = origin),
    }
}

/// Zusammenfassen
pub fn summarize() -> &'static str {
    summarize_in(crate::language())
}

/// [`summarize`] in a given language.
pub fn summarize_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zusammenfassen",
        Language::English => "Summarize",
    }
}

/// {who} fasst zusammen …
///
/// {who} is Claude, Claude (Abo) or Ollama <model> — the apps stripped “von ” from the origin; pass the name instead.
pub fn summarizing(who: impl std::fmt::Display) -> String {
    summarizing_in(crate::language(), who)
}

/// [`summarizing`] in a given language.
pub fn summarizing_in(language: Language, who: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{who} fasst zusammen …", who = who),
        Language::English => format!("{who} is summarizing …", who = who),
    }
}

/// {who} fasst zusammen … Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das kann eine Weile dauern.
pub fn summarizing_ollama(who: impl std::fmt::Display) -> String {
    summarizing_ollama_in(crate::language(), who)
}

/// [`summarizing_ollama`] in a given language.
pub fn summarizing_ollama_in(language: Language, who: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{who} fasst zusammen … Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das kann eine Weile dauern.", who = who),
        Language::English => format!("{who} is summarizing … If the model is not loaded yet, Ollama loads it first; that can take a while.", who = who),
    }
}

/// Zusammenfassung
pub fn summary() -> &'static str {
    summary_in(crate::language())
}

/// [`summary`] in a given language.
pub fn summary_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zusammenfassung",
        Language::English => "Summary",
    }
}

/// Wechselst du zu einem anderen Ziel, musst du den Assistenten für jedes Konto neu einschalten.
pub fn switch_target_warning() -> &'static str {
    switch_target_warning_in(crate::language())
}

/// [`switch_target_warning`] in a given language.
pub fn switch_target_warning_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wechselst du zu einem anderen Ziel, musst du den Assistenten für jedes Konto neu einschalten.",
        Language::English => "If you switch to another target, you have to switch the assistant on again for each account.",
    }
}

/// {account} jetzt abgleichen
///
/// What a screen reader says for the button at an account.
pub fn sync_account_now(account: impl std::fmt::Display) -> String {
    sync_account_now_in(crate::language(), account)
}

/// [`sync_account_now`] in a given language.
pub fn sync_account_now_in(language: Language, account: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{account} jetzt abgleichen", account = account),
        Language::English => format!("Sync {account} now", account = account),
    }
}

/// Abgleich fehlgeschlagen
///
/// Under the account in the sidebar; the reason is in the tooltip.
pub fn sync_failed() -> &'static str {
    sync_failed_in(crate::language())
}

/// [`sync_failed`] in a given language.
pub fn sync_failed_in(language: Language) -> &'static str {
    match language {
        Language::German => "Abgleich fehlgeschlagen",
        Language::English => "Sync failed",
    }
}

/// Jetzt abgleichen
///
/// Tooltip of the button at an account in the sidebar.
pub fn sync_now() -> &'static str {
    sync_now_in(crate::language())
}

/// [`sync_now`] in a given language.
pub fn sync_now_in(language: Language) -> &'static str {
    match language {
        Language::German => "Jetzt abgleichen",
        Language::English => "Sync now",
    }
}

/// Wird abgeglichen …
///
/// While an account syncs: at its button, on iOS also under the title of the mail list.
pub fn syncing() -> &'static str {
    syncing_in(crate::language())
}

/// [`syncing`] in a given language.
pub fn syncing_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wird abgeglichen …",
        Language::English => "Syncing …",
    }
}

/// Bilder übernehmen ({count})
pub fn take_over_images(count: u64) -> String {
    take_over_images_in(crate::language(), count)
}

/// [`take_over_images`] in a given language.
pub fn take_over_images_in(language: Language, count: u64) -> String {
    match language {
        Language::German => format!("Bilder übernehmen ({count})", count = count),
        Language::English => format!("Take over images ({count})", count = count),
    }
}

/// Text
pub fn text() -> &'static str {
    text_in(crate::language())
}

/// [`text`] in a given language.
pub fn text_in(language: Language) -> &'static str {
    match language {
        Language::German => "Text",
        Language::English => "Text",
    }
}

/// Neu
pub fn text_after() -> &'static str {
    text_after_in(crate::language())
}

/// [`text_after`] in a given language.
pub fn text_after_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neu",
        Language::English => "After",
    }
}

/// Bisher
pub fn text_before() -> &'static str {
    text_before_in(crate::language())
}

/// [`text_before`] in a given language.
pub fn text_before_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bisher",
        Language::English => "Before",
    }
}

/// Der Text hat sich seit der Anfrage geändert. Es wurde nichts eingesetzt.
pub fn text_changed_since() -> &'static str {
    text_changed_since_in(crate::language())
}

/// [`text_changed_since`] in a given language.
pub fn text_changed_since_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Text hat sich seit der Anfrage geändert. Es wurde nichts eingesetzt.",
        Language::English => "The text has changed since the request. Nothing was put in.",
    }
}

/// Textfarbe
pub fn text_color() -> &'static str {
    text_color_in(crate::language())
}

/// [`text_color`] in a given language.
pub fn text_color_in(language: Language) -> &'static str {
    match language {
        Language::German => "Textfarbe",
        Language::English => "Text colour",
    }
}

/// Heute Abend
pub fn this_evening() -> &'static str {
    this_evening_in(crate::language())
}

/// [`this_evening`] in a given language.
pub fn this_evening_in(language: Language) -> &'static str {
    match language {
        Language::German => "Heute Abend",
        Language::English => "This evening",
    }
}

/// {count} Gespräch / {count} Gespräche
///
/// The apps showed only the plural form; the singular is new.
pub fn thread_count(count: u64) -> String {
    thread_count_in(crate::language(), count)
}

/// [`thread_count`] in a given language.
pub fn thread_count_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("{count} Gespräch", count = count),
        (Language::German, false) => format!("{count} Gespräche", count = count),
        (Language::English, true) => format!("{count} conversation", count = count),
        (Language::English, false) => format!("{count} conversations", count = count),
    }
}

/// An
///
/// Label of the recipients field.
pub fn to_field() -> &'static str {
    to_field_in(crate::language())
}

/// [`to_field`] in a given language.
pub fn to_field_in(language: Language) -> &'static str {
    match language {
        Language::German => "An",
        Language::English => "To",
    }
}

/// an {recipients}
pub fn to_recipients(recipients: impl std::fmt::Display) -> String {
    to_recipients_in(crate::language(), recipients)
}

/// [`to_recipients`] in a given language.
pub fn to_recipients_in(language: Language, recipients: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("an {recipients}", recipients = recipients),
        Language::English => format!("to {recipients}", recipients = recipients),
    }
}

/// Heute
pub fn today() -> &'static str {
    today_in(crate::language())
}

/// [`today`] in a given language.
pub fn today_in(language: Language) -> &'static str {
    match language {
        Language::German => "Heute",
        Language::English => "Today",
    }
}

/// morgen {time}
pub fn tomorrow_at(time: impl std::fmt::Display) -> String {
    tomorrow_at_in(crate::language(), time)
}

/// [`tomorrow_at`] in a given language.
pub fn tomorrow_at_in(language: Language, time: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("morgen {time}", time = time),
        Language::English => format!("tomorrow {time}", time = time),
    }
}

/// Morgen früh
pub fn tomorrow_morning() -> &'static str {
    tomorrow_morning_in(crate::language())
}

/// [`tomorrow_morning`] in a given language.
pub fn tomorrow_morning_in(language: Language) -> &'static str {
    match language {
        Language::German => "Morgen früh",
        Language::English => "Tomorrow morning",
    }
}

/// klarer
pub fn tone_clearer() -> &'static str {
    tone_clearer_in(crate::language())
}

/// [`tone_clearer`] in a given language.
pub fn tone_clearer_in(language: Language) -> &'static str {
    match language {
        Language::German => "klarer",
        Language::English => "clearer",
    }
}

/// freundlicher
pub fn tone_friendlier() -> &'static str {
    tone_friendlier_in(crate::language())
}

/// [`tone_friendlier`] in a given language.
pub fn tone_friendlier_in(language: Language) -> &'static str {
    match language {
        Language::German => "freundlicher",
        Language::English => "friendlier",
    }
}

/// lockerer
pub fn tone_more_casual() -> &'static str {
    tone_more_casual_in(crate::language())
}

/// [`tone_more_casual`] in a given language.
pub fn tone_more_casual_in(language: Language) -> &'static str {
    match language {
        Language::German => "lockerer",
        Language::English => "more casual",
    }
}

/// förmlicher
pub fn tone_more_formal() -> &'static str {
    tone_more_formal_in(crate::language())
}

/// [`tone_more_formal`] in a given language.
pub fn tone_more_formal_in(language: Language) -> &'static str {
    match language {
        Language::German => "förmlicher",
        Language::English => "more formal",
    }
}

/// kürzer
pub fn tone_shorter() -> &'static str {
    tone_shorter_in(crate::language())
}

/// [`tone_shorter`] in a given language.
pub fn tone_shorter_in(language: Language) -> &'static str {
    match language {
        Language::German => "kürzer",
        Language::English => "shorter",
    }
}

/// Zu viele Anfragen an das Modell. Bitte in etwa {seconds} Sekunde noch einmal. / Zu viele Anfragen an das Modell. Bitte in etwa {seconds} Sekunden noch einmal.
pub fn too_many_requests_retry_in(seconds: u64) -> String {
    too_many_requests_retry_in_in(crate::language(), seconds)
}

/// [`too_many_requests_retry_in`] in a given language.
pub fn too_many_requests_retry_in_in(language: Language, seconds: u64) -> String {
    match (language, seconds == 1) {
        (Language::German, true) => format!("Zu viele Anfragen an das Modell. Bitte in etwa {seconds} Sekunde noch einmal.", seconds = seconds),
        (Language::German, false) => format!("Zu viele Anfragen an das Modell. Bitte in etwa {seconds} Sekunden noch einmal.", seconds = seconds),
        (Language::English, true) => format!("Too many requests to the model. Please try again in about {seconds} second.", seconds = seconds),
        (Language::English, false) => format!("Too many requests to the model. Please try again in about {seconds} seconds.", seconds = seconds),
    }
}

/// Der Papierkorb ist schon leer.
pub fn trash_already_empty() -> &'static str {
    trash_already_empty_in(crate::language())
}

/// [`trash_already_empty`] in a given language.
pub fn trash_already_empty_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Papierkorb ist schon leer.",
        Language::English => "The trash is already empty.",
    }
}

/// Zähle die Mails im Papierkorb …
pub fn trash_counting() -> &'static str {
    trash_counting_in(crate::language())
}

/// [`trash_counting`] in a given language.
pub fn trash_counting_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zähle die Mails im Papierkorb …",
        Language::English => "Counting the emails in the trash…",
    }
}

/// Papierkorb geleert.
pub fn trash_emptied() -> &'static str {
    trash_emptied_in(crate::language())
}

/// [`trash_emptied`] in a given language.
pub fn trash_emptied_in(language: Language) -> &'static str {
    match language {
        Language::German => "Papierkorb geleert.",
        Language::English => "Trash emptied.",
    }
}

/// Papierkorb wird geleert …
pub fn trash_emptying() -> &'static str {
    trash_emptying_in(crate::language())
}

/// [`trash_emptying`] in a given language.
pub fn trash_emptying_in(language: Language) -> &'static str {
    match language {
        Language::German => "Papierkorb wird geleert …",
        Language::English => "Emptying the trash…",
    }
}

/// Papierkorb wird geleert … {done}/{total}
pub fn trash_emptying_progress(done: u64, total: u64) -> String {
    trash_emptying_progress_in(crate::language(), done, total)
}

/// [`trash_emptying_progress`] in a given language.
pub fn trash_emptying_progress_in(language: Language, done: u64, total: u64) -> String {
    match language {
        Language::German => format!("Papierkorb wird geleert … {done}/{total}", done = done, total = total),
        Language::English => format!("Emptying the trash… {done}/{total}", done = done, total = total),
    }
}

/// Papierkorb nicht geleert, es wurde nichts gelöscht. {reason}
pub fn trash_not_emptied(reason: impl std::fmt::Display) -> String {
    trash_not_emptied_in(crate::language(), reason)
}

/// [`trash_not_emptied`] in a given language.
pub fn trash_not_emptied_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Papierkorb nicht geleert, es wurde nichts gelöscht. {reason}", reason = reason),
        Language::English => format!("Trash not emptied, nothing was deleted. {reason}", reason = reason),
    }
}

/// Papierkorb nicht ganz geleert, noch da: {left} (von {total}). {reason}
pub fn trash_not_fully_emptied(left: u64, total: u64, reason: impl std::fmt::Display) -> String {
    trash_not_fully_emptied_in(crate::language(), left, total, reason)
}

/// [`trash_not_fully_emptied`] in a given language.
pub fn trash_not_fully_emptied_in(language: Language, left: u64, total: u64, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Papierkorb nicht ganz geleert, noch da: {left} (von {total}). {reason}", left = left, total = total, reason = reason),
        Language::English => format!("Trash not fully emptied, still there: {left} (of {total}). {reason}", left = left, total = total, reason = reason),
    }
}

/// Als gesendet behandeln
pub fn treat_as_sent() -> &'static str {
    treat_as_sent_in(crate::language())
}

/// [`treat_as_sent`] in a given language.
pub fn treat_as_sent_in(language: Language) -> &'static str {
    match language {
        Language::German => "Als gesendet behandeln",
        Language::English => "Treat as sent",
    }
}

/// Rückgängig
pub fn undo() -> &'static str {
    undo_in(crate::language())
}

/// [`undo`] in a given language.
pub fn undo_in(language: Language) -> &'static str {
    match language {
        Language::German => "Rückgängig",
        Language::English => "Undo",
    }
}

/// Markierung entfernen
pub fn unflag() -> &'static str {
    unflag_in(crate::language())
}

/// [`unflag`] in a given language.
pub fn unflag_in(language: Language) -> &'static str {
    match language {
        Language::German => "Markierung entfernen",
        Language::English => "Remove flag",
    }
}

/// bis {when}
pub fn until(when: impl std::fmt::Display) -> String {
    until_in(crate::language(), when)
}

/// [`until`] in a given language.
pub fn until_in(language: Language, when: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("bis {when}", when = when),
        Language::English => format!("until {when}", when = when),
    }
}

/// Anzeige
///
/// The button at an open message; it folds out images, signature, history and the plain view.
pub fn view_options() -> &'static str {
    view_options_in(crate::language())
}

/// [`view_options`] in a given language.
pub fn view_options_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anzeige",
        Language::English => "View",
    }
}

/// Fr
pub fn weekday_short_friday() -> &'static str {
    weekday_short_friday_in(crate::language())
}

/// [`weekday_short_friday`] in a given language.
pub fn weekday_short_friday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Fr",
        Language::English => "Fri",
    }
}

/// Mo
///
/// Before a snooze time, „Mo 21.12. 08:00“, and over the calendar; two letters without a dot in German.
pub fn weekday_short_monday() -> &'static str {
    weekday_short_monday_in(crate::language())
}

/// [`weekday_short_monday`] in a given language.
pub fn weekday_short_monday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mo",
        Language::English => "Mon",
    }
}

/// Sa
pub fn weekday_short_saturday() -> &'static str {
    weekday_short_saturday_in(crate::language())
}

/// [`weekday_short_saturday`] in a given language.
pub fn weekday_short_saturday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sa",
        Language::English => "Sat",
    }
}

/// So
pub fn weekday_short_sunday() -> &'static str {
    weekday_short_sunday_in(crate::language())
}

/// [`weekday_short_sunday`] in a given language.
pub fn weekday_short_sunday_in(language: Language) -> &'static str {
    match language {
        Language::German => "So",
        Language::English => "Sun",
    }
}

/// Do
pub fn weekday_short_thursday() -> &'static str {
    weekday_short_thursday_in(crate::language())
}

/// [`weekday_short_thursday`] in a given language.
pub fn weekday_short_thursday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Do",
        Language::English => "Thu",
    }
}

/// Di
pub fn weekday_short_tuesday() -> &'static str {
    weekday_short_tuesday_in(crate::language())
}

/// [`weekday_short_tuesday`] in a given language.
pub fn weekday_short_tuesday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Di",
        Language::English => "Tue",
    }
}

/// Mi
pub fn weekday_short_wednesday() -> &'static str {
    weekday_short_wednesday_in(crate::language())
}

/// [`weekday_short_wednesday`] in a given language.
pub fn weekday_short_wednesday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mi",
        Language::English => "Wed",
    }
}

/// Ganze Signatur
pub fn whole_signature() -> &'static str {
    whole_signature_in(crate::language())
}

/// [`whole_signature`] in a given language.
pub fn whole_signature_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ganze Signatur",
        Language::English => "Whole signature",
    }
}

/// Formatiert schreiben
pub fn write_formatted() -> &'static str {
    write_formatted_in(crate::language())
}

/// [`write_formatted`] in a given language.
pub fn write_formatted_in(language: Language) -> &'static str {
    match language {
        Language::German => "Formatiert schreiben",
        Language::English => "Write formatted",
    }
}

/// Gestern
pub fn yesterday() -> &'static str {
    yesterday_in(crate::language())
}

/// [`yesterday`] in a given language.
pub fn yesterday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gestern",
        Language::English => "Yesterday",
    }
}
