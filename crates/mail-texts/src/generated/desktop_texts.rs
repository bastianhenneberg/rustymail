// Generated from crates/mail-texts/texts/*.toml by `TEXTS_WRITE=1 cargo test -p mail-texts`. Do not edit.
// Source: texts/desktop.toml

use crate::Language;

/// Alle übernehmen ({count})
pub fn accept_all_suggestions(count: u64) -> String {
    accept_all_suggestions_in(crate::language(), count)
}

/// [`accept_all_suggestions`] in a given language.
pub fn accept_all_suggestions_in(language: Language, count: u64) -> String {
    match language {
        Language::German => format!("Alle übernehmen ({count})", count = count),
        Language::English => format!("Accept all ({count})", count = count),
    }
}

/// Gestört
pub fn account_broken() -> &'static str {
    account_broken_in(crate::language())
}

/// [`account_broken`] in a given language.
pub fn account_broken_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gestört",
        Language::English => "Disrupted",
    }
}

/// Verbunden
pub fn account_connected() -> &'static str {
    account_connected_in(crate::language())
}

/// [`account_connected`] in a given language.
pub fn account_connected_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verbunden",
        Language::English => "Connected",
    }
}

/// Konto angelegt.
pub fn account_created() -> &'static str {
    account_created_in(crate::language())
}

/// [`account_created`] in a given language.
pub fn account_created_in(language: Language) -> &'static str {
    match language {
        Language::German => "Konto angelegt.",
        Language::English => "Account created.",
    }
}

/// Bezeichnung (nur für dich, in der Seitenleiste)
pub fn account_label_field() -> &'static str {
    account_label_field_in(crate::language())
}

/// [`account_label_field`] in a given language.
pub fn account_label_field_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bezeichnung (nur für dich, in der Seitenleiste)",
        Language::English => "Label (only for you, in the sidebar)",
    }
}

/// Anmeldung nötig
pub fn account_login_needed() -> &'static str {
    account_login_needed_in(crate::language())
}

/// [`account_login_needed`] in a given language.
pub fn account_login_needed_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anmeldung nötig",
        Language::English => "Login needed",
    }
}

/// Nicht freigegeben
///
/// The person has not allowed the assistant to read this account.
pub fn account_not_allowed() -> &'static str {
    account_not_allowed_in(crate::language())
}

/// [`account_not_allowed`] in a given language.
pub fn account_not_allowed_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nicht freigegeben",
        Language::English => "Not allowed",
    }
}

/// Noch nicht geprüft
pub fn account_not_checked() -> &'static str {
    account_not_checked_in(crate::language())
}

/// [`account_not_checked`] in a given language.
pub fn account_not_checked_in(language: Language) -> &'static str {
    match language {
        Language::German => "Noch nicht geprüft",
        Language::English => "Not checked yet",
    }
}

/// Konto entfernt.
pub fn account_removed() -> &'static str {
    account_removed_in(crate::language())
}

/// [`account_removed`] in a given language.
pub fn account_removed_in(language: Language) -> &'static str {
    match language {
        Language::German => "Konto entfernt.",
        Language::English => "Account removed.",
    }
}

/// Verbindung wacklig
pub fn account_shaky() -> &'static str {
    account_shaky_in(crate::language())
}

/// [`account_shaky`] in a given language.
pub fn account_shaky_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verbindung wacklig",
        Language::English => "Connection shaky",
    }
}

/// Linksbündig
pub fn align_left_full() -> &'static str {
    align_left_full_in(crate::language())
}

/// [`align_left_full`] in a given language.
pub fn align_left_full_in(language: Language) -> &'static str {
    match language {
        Language::German => "Linksbündig",
        Language::English => "Align left",
    }
}

/// Rechtsbündig
pub fn align_right_full() -> &'static str {
    align_right_full_in(crate::language())
}

/// [`align_right_full`] in a given language.
pub fn align_right_full_in(language: Language) -> &'static str {
    match language {
        Language::German => "Rechtsbündig",
        Language::English => "Align right",
    }
}

/// Anthropic hat den API-Schlüssel abgelehnt. Bitte in den Einstellungen prüfen oder neu eintragen.
pub fn anthropic_key_rejected_check() -> &'static str {
    anthropic_key_rejected_check_in(crate::language())
}

/// [`anthropic_key_rejected_check`] in a given language.
pub fn anthropic_key_rejected_check_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anthropic hat den API-Schlüssel abgelehnt. Bitte in den Einstellungen prüfen oder neu eintragen.",
        Language::English => "Anthropic rejected the API key. Please check it in the settings or enter it again.",
    }
}

/// Darstellung gilt bis zum Beenden — speichern ging nicht: {error}
pub fn appearance_not_saved(error: impl std::fmt::Display) -> String {
    appearance_not_saved_in(crate::language(), error)
}

/// [`appearance_not_saved`] in a given language.
pub fn appearance_not_saved_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Darstellung gilt bis zum Beenden — speichern ging nicht: {error}", error = error),
        Language::English => format!("Appearance applies until you quit — saving failed: {error}", error = error),
    }
}

/// Gilt für alle Konten auf diesem Gerät.
pub fn applies_all_accounts() -> &'static str {
    applies_all_accounts_in(crate::language())
}

/// [`applies_all_accounts`] in a given language.
pub fn applies_all_accounts_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gilt für alle Konten auf diesem Gerät.",
        Language::English => "Applies to all accounts on this device.",
    }
}

/// Gilt für alle Konten auf diesem Gerät und wirkt sofort.
pub fn applies_all_accounts_at_once() -> &'static str {
    applies_all_accounts_at_once_in(crate::language())
}

/// [`applies_all_accounts_at_once`] in a given language.
pub fn applies_all_accounts_at_once_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gilt für alle Konten auf diesem Gerät und wirkt sofort.",
        Language::English => "Applies to all accounts on this device, at once.",
    }
}

/// Gilt für dieses Gerät.
pub fn applies_this_device() -> &'static str {
    applies_this_device_in(crate::language())
}

/// [`applies_this_device`] in a given language.
pub fn applies_this_device_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gilt für dieses Gerät.",
        Language::English => "Applies to this device.",
    }
}

/// Archiviert / {count} archiviert
pub fn archived_desktop(count: u64) -> String {
    archived_desktop_in(crate::language(), count)
}

/// [`archived_desktop`] in a given language.
pub fn archived_desktop_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => "Archiviert".to_owned(),
        (Language::German, false) => format!("{count} archiviert", count = count),
        (Language::English, true) => "Archived".to_owned(),
        (Language::English, false) => format!("{count} archived", count = count),
    }
}

/// Alle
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

/// Welche Konten und Aufgaben zu sehen sind
pub fn area_switch_hint() -> &'static str {
    area_switch_hint_in(crate::language())
}

/// [`area_switch_hint`] in a given language.
pub fn area_switch_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Welche Konten und Aufgaben zu sehen sind",
        Language::English => "Which accounts and tasks are shown",
    }
}

/// Frage Ollama nach seinen Modellen …
pub fn asking_ollama_models() -> &'static str {
    asking_ollama_models_in(crate::language())
}

/// [`asking_ollama_models`] in a given language.
pub fn asking_ollama_models_in(language: Language) -> &'static str {
    match language {
        Language::German => "Frage Ollama nach seinen Modellen …",
        Language::English => "Asking Ollama for its models …",
    }
}

/// Alles bleibt auf diesem Rechner (Ollama unter {address}). Gelesen wird nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.
pub fn assistant_target_ollama_here(address: impl std::fmt::Display) -> String {
    assistant_target_ollama_here_in(crate::language(), address)
}

/// [`assistant_target_ollama_here`] in a given language.
pub fn assistant_target_ollama_here_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Alles bleibt auf diesem Rechner (Ollama unter {address}). Gelesen wird nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.", address = address),
        Language::English => format!("Everything stays on this computer (Ollama at {address}). It reads only what you have processed at the press of a button: the conversation when summarizing, suggesting a reply and suggesting a folder, along with the names of your folders when suggesting a folder, and along with the previous suggestion and your instructions when changing a suggested reply, your own draft text when proofreading and rephrasing.", address = address),
    }
}

/// Über dein installiertes claude geht an Anthropic (USA) nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext. Abgerechnet wird über dein Abo.
pub fn assistant_target_subscription() -> &'static str {
    assistant_target_subscription_in(crate::language())
}

/// [`assistant_target_subscription`] in a given language.
pub fn assistant_target_subscription_in(language: Language) -> &'static str {
    match language {
        Language::German => "Über dein installiertes claude geht an Anthropic (USA) nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext. Abgerechnet wird über dein Abo.",
        Language::English => "Through your installed claude, Anthropic (USA) receives only what you have processed at the press of a button: the conversation when summarizing, suggesting a reply and suggesting a folder, along with the names of your folders when suggesting a folder, and along with the previous suggestion and your instructions when changing a suggested reply, your own draft text when proofreading and rephrasing. It is billed through your subscription.",
    }
}

/// „{name}“ ließ sich nicht lesen: {reason}
pub fn attach_file_unreadable(name: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    attach_file_unreadable_in(crate::language(), name, reason)
}

/// [`attach_file_unreadable`] in a given language.
pub fn attach_file_unreadable_in(language: Language, name: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{name}“ ließ sich nicht lesen: {reason}", name = name, reason = reason),
        Language::English => format!("“{name}” could not be read: {reason}", name = name, reason = reason),
    }
}

/// Dateien anhängen
pub fn attach_files() -> &'static str {
    attach_files_in(crate::language())
}

/// [`attach_files`] in a given language.
pub fn attach_files_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dateien anhängen",
        Language::English => "Attach files",
    }
}

/// „{name}“ ist {size} groß — mehr als {max} MB nimmt der Versand nicht an.
pub fn attachment_too_big_to_send(name: impl std::fmt::Display, size: impl std::fmt::Display, max: u64) -> String {
    attachment_too_big_to_send_in(crate::language(), name, size, max)
}

/// [`attachment_too_big_to_send`] in a given language.
pub fn attachment_too_big_to_send_in(language: Language, name: impl std::fmt::Display, size: impl std::fmt::Display, max: u64) -> String {
    match language {
        Language::German => format!("„{name}“ ist {size} groß — mehr als {max} MB nimmt der Versand nicht an.", name = name, size = size, max = max),
        Language::English => format!("“{name}” is {size} — sending takes no more than {max} MB.", name = name, size = size, max = max),
    }
}

/// Die Anhänge werden noch gelesen.
pub fn attachments_still_reading() -> &'static str {
    attachments_still_reading_in(crate::language())
}

/// [`attachments_still_reading`] in a given language.
pub fn attachments_still_reading_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Anhänge werden noch gelesen.",
        Language::English => "The attachments are still being read.",
    }
}

/// leer: automatisch suchen
pub fn auto_search_placeholder() -> &'static str {
    auto_search_placeholder_in(crate::language())
}

/// [`auto_search_placeholder`] in a given language.
pub fn auto_search_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "leer: automatisch suchen",
        Language::English => "empty: search automatically",
    }
}

/// Zurück zur Post
pub fn back_to_mail() -> &'static str {
    back_to_mail_in(crate::language())
}

/// [`back_to_mail`] in a given language.
pub fn back_to_mail_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zurück zur Post",
        Language::English => "Back to mail",
    }
}

/// Wieder neueste zuerst (dieser Ordner)
pub fn back_to_newest_first_this_folder() -> &'static str {
    back_to_newest_first_this_folder_in(crate::language())
}

/// [`back_to_newest_first_this_folder`] in a given language.
pub fn back_to_newest_first_this_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wieder neueste zuerst (dieser Ordner)",
        Language::English => "Newest first again (this folder)",
    }
}

/// markiert
pub fn batch_flagged() -> &'static str {
    batch_flagged_in(crate::language())
}

/// [`batch_flagged`] in a given language.
pub fn batch_flagged_in(language: Language) -> &'static str {
    match language {
        Language::German => "markiert",
        Language::English => "flagged",
    }
}

/// als gelesen markiert
///
/// Inside batch_partly_failed: 2 von 3 als gelesen markiert.
pub fn batch_marked_read() -> &'static str {
    batch_marked_read_in(crate::language())
}

/// [`batch_marked_read`] in a given language.
pub fn batch_marked_read_in(language: Language) -> &'static str {
    match language {
        Language::German => "als gelesen markiert",
        Language::English => "marked as read",
    }
}

/// als ungelesen markiert
pub fn batch_marked_unread() -> &'static str {
    batch_marked_unread_in(crate::language())
}

/// [`batch_marked_unread`] in a given language.
pub fn batch_marked_unread_in(language: Language) -> &'static str {
    match language {
        Language::German => "als ungelesen markiert",
        Language::English => "marked as unread",
    }
}

/// {done} von {total} {what}. {reason}
///
/// After read/flag over several conversations: {what} is e.g. als gelesen markiert.
pub fn batch_partly_failed(done: u64, total: u64, what: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    batch_partly_failed_in(crate::language(), done, total, what, reason)
}

/// [`batch_partly_failed`] in a given language.
pub fn batch_partly_failed_in(language: Language, done: u64, total: u64, what: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{done} von {total} {what}. {reason}", done = done, total = total, what = what, reason = reason),
        Language::English => format!("{done} of {total} {what}. {reason}", done = done, total = total, what = what, reason = reason),
    }
}

/// nicht mehr markiert
pub fn batch_unflagged() -> &'static str {
    batch_unflagged_in(crate::language())
}

/// [`batch_unflagged`] in a given language.
pub fn batch_unflagged_in(language: Language) -> &'static str {
    match language {
        Language::German => "nicht mehr markiert",
        Language::English => "unflagged",
    }
}

/// Bcc
pub fn bcc_label() -> &'static str {
    bcc_label_in(crate::language())
}

/// [`bcc_label`] in a given language.
pub fn bcc_label_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bcc",
        Language::English => "Bcc",
    }
}

/// sieht sonst niemand
pub fn bcc_placeholder() -> &'static str {
    bcc_placeholder_in(crate::language())
}

/// [`bcc_placeholder`] in a given language.
pub fn bcc_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "sieht sonst niemand",
        Language::English => "nobody else sees them",
    }
}

/// Blindkopie — sieht sonst niemand
pub fn bcc_tooltip() -> &'static str {
    bcc_tooltip_in(crate::language())
}

/// [`bcc_tooltip`] in a given language.
pub fn bcc_tooltip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Blindkopie — sieht sonst niemand",
        Language::English => "Blind copy — nobody else sees it",
    }
}

/// Fett ({shortcut})
pub fn bold_with_shortcut(shortcut: impl std::fmt::Display) -> String {
    bold_with_shortcut_in(crate::language(), shortcut)
}

/// [`bold_with_shortcut`] in a given language.
pub fn bold_with_shortcut_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Fett ({shortcut})", shortcut = shortcut),
        Language::English => format!("Bold ({shortcut})", shortcut = shortcut),
    }
}

/// Rückkehr aus dem Browser: {error}
pub fn browser_return_failed(error: impl std::fmt::Display) -> String {
    browser_return_failed_in(crate::language(), error)
}

/// [`browser_return_failed`] in a given language.
pub fn browser_return_failed_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Rückkehr aus dem Browser: {error}", error = error),
        Language::English => format!("Return from the browser: {error}", error = error),
    }
}

/// Cc
///
/// Short field label in the compose form; the same in both.
pub fn cc_label() -> &'static str {
    cc_label_in(crate::language())
}

/// [`cc_label`] in a given language.
pub fn cc_label_in(language: Language) -> &'static str {
    match language {
        Language::German => "Cc",
        Language::English => "Cc",
    }
}

/// Kopie {recipients}
pub fn cc_line(recipients: impl std::fmt::Display) -> String {
    cc_line_in(crate::language(), recipients)
}

/// [`cc_line`] in a given language.
pub fn cc_line_in(language: Language, recipients: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Kopie {recipients}", recipients = recipients),
        Language::English => format!("cc {recipients}", recipients = recipients),
    }
}

/// Kopie an weitere Empfänger
pub fn cc_tooltip() -> &'static str {
    cc_tooltip_in(crate::language())
}

/// [`cc_tooltip`] in a given language.
pub fn cc_tooltip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kopie an weitere Empfänger",
        Language::English => "Copy to more recipients",
    }
}

/// Erneut prüfen
pub fn check_again() -> &'static str {
    check_again_in(crate::language())
}

/// [`check_again`] in a given language.
pub fn check_again_in(language: Language) -> &'static str {
    match language {
        Language::German => "Erneut prüfen",
        Language::English => "Check again",
    }
}

/// Mit deinem eigenen API-Schlüssel von Anthropic (console.anthropic.com). Er liegt im Schlüsselbund des Systems, nicht in der Datenbank, und wird hier nie wieder angezeigt.
pub fn claude_api_key_hint() -> &'static str {
    claude_api_key_hint_in(crate::language())
}

/// [`claude_api_key_hint`] in a given language.
pub fn claude_api_key_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mit deinem eigenen API-Schlüssel von Anthropic (console.anthropic.com). Er liegt im Schlüsselbund des Systems, nicht in der Datenbank, und wird hier nie wieder angezeigt.",
        Language::English => "With your own API key from Anthropic (console.anthropic.com). It lives in the system's keyring, not in the database, and is never shown here again.",
    }
}

/// leer: Standardmodell von claude
pub fn claude_default_model_placeholder() -> &'static str {
    claude_default_model_placeholder_in(crate::language())
}

/// [`claude_default_model_placeholder`] in a given language.
pub fn claude_default_model_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "leer: Standardmodell von claude",
        Language::English => "empty: claude's default model",
    }
}

/// Ob claude angemeldet ist, ließ sich nicht feststellen.
pub fn claude_login_unknown() -> &'static str {
    claude_login_unknown_in(crate::language())
}

/// [`claude_login_unknown`] in a given language.
pub fn claude_login_unknown_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ob claude angemeldet ist, ließ sich nicht feststellen.",
        Language::English => "Whether claude is logged in could not be determined.",
    }
}

/// claude nicht gefunden.
pub fn claude_not_found() -> &'static str {
    claude_not_found_in(crate::language())
}

/// [`claude_not_found`] in a given language.
pub fn claude_not_found_in(language: Language) -> &'static str {
    match language {
        Language::German => "claude nicht gefunden.",
        Language::English => "claude not found.",
    }
}

/// Nicht angemeldet – bitte im Terminal `claude` starten und anmelden.
pub fn claude_not_logged_in() -> &'static str {
    claude_not_logged_in_in(crate::language())
}

/// [`claude_not_logged_in`] in a given language.
pub fn claude_not_logged_in_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nicht angemeldet – bitte im Terminal `claude` starten und anmelden.",
        Language::English => "Not logged in – please start `claude` in a terminal and log in.",
    }
}

/// Gesucht in /usr/bin, /usr/local/bin, ~/.local/bin, ~/.claude/local, ~/.npm-global/bin, dann im PATH. Liegt es woanders, trag den Pfad unten ein.
pub fn claude_search_paths() -> &'static str {
    claude_search_paths_in(crate::language())
}

/// [`claude_search_paths`] in a given language.
pub fn claude_search_paths_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gesucht in /usr/bin, /usr/local/bin, ~/.local/bin, ~/.claude/local, ~/.npm-global/bin, dann im PATH. Liegt es woanders, trag den Pfad unten ein.",
        Language::English => "Searched in /usr/bin, /usr/local/bin, ~/.local/bin, ~/.claude/local, ~/.npm-global/bin, then in PATH. If it is somewhere else, enter the path below.",
    }
}

/// Claude (Abo)
pub fn claude_subscription_choice() -> &'static str {
    claude_subscription_choice_in(crate::language())
}

/// [`claude_subscription_choice`] in a given language.
pub fn claude_subscription_choice_in(language: Language) -> &'static str {
    match language {
        Language::German => "Claude (Abo)",
        Language::English => "Claude (subscription)",
    }
}

/// Über das auf diesem Rechner installierte claude (Claude Code) und das Abo, mit dem es angemeldet ist. RustyMail ruft es ohne Werkzeuge auf: Es bekommt nur den Text der Mails und kann keine Dateien lesen und keine Befehle ausführen.
pub fn claude_subscription_hint() -> &'static str {
    claude_subscription_hint_in(crate::language())
}

/// [`claude_subscription_hint`] in a given language.
pub fn claude_subscription_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Über das auf diesem Rechner installierte claude (Claude Code) und das Abo, mit dem es angemeldet ist. RustyMail ruft es ohne Werkzeuge auf: Es bekommt nur den Text der Mails und kann keine Dateien lesen und keine Befehle ausführen.",
        Language::English => "Through the claude installed on this computer (Claude Code) and the subscription it is logged in with. RustyMail calls it without tools: it only gets the text of the mails and can read no files and run no commands.",
    }
}

/// Filter aufheben (Esc)
pub fn clear_filter_with_key() -> &'static str {
    clear_filter_with_key_in(crate::language())
}

/// [`clear_filter_with_key`] in a given language.
pub fn clear_filter_with_key_in(language: Language) -> &'static str {
    match language {
        Language::German => "Filter aufheben (Esc)",
        Language::English => "Clear filter (Esc)",
    }
}

/// Auswahl aufheben (Esc)
pub fn clear_selection_with_key() -> &'static str {
    clear_selection_with_key_in(crate::language())
}

/// [`clear_selection_with_key`] in a given language.
pub fn clear_selection_with_key_in(language: Language) -> &'static str {
    match language {
        Language::German => "Auswahl aufheben (Esc)",
        Language::English => "Clear selection (Esc)",
    }
}

/// {address} gibt es hier mehrfach. Nichts geändert.
pub fn cli_account_ambiguous(address: impl std::fmt::Display) -> String {
    cli_account_ambiguous_in(crate::language(), address)
}

/// [`cli_account_ambiguous`] in a given language.
pub fn cli_account_ambiguous_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{address} gibt es hier mehrfach. Nichts geändert.", address = address),
        Language::English => format!("{address} exists more than once here. Nothing changed.", address = address),
    }
}

/// Das Konto {address} gibt es schon. Nichts geändert.
pub fn cli_account_exists(address: impl std::fmt::Display) -> String {
    cli_account_exists_in(crate::language(), address)
}

/// [`cli_account_exists`] in a given language.
pub fn cli_account_exists_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Das Konto {address} gibt es schon. Nichts geändert.", address = address),
        Language::English => format!("The account {address} already exists. Nothing changed.", address = address),
    }
}

/// Verbindung: ok⏎Konto angelegt: {address} ({id})⏎Ein laufendes RustyMail zeigt es nach dem nächsten Start.
pub fn cli_created(address: impl std::fmt::Display, id: impl std::fmt::Display) -> String {
    cli_created_in(crate::language(), address, id)
}

/// [`cli_created`] in a given language.
pub fn cli_created_in(language: Language, address: impl std::fmt::Display, id: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Verbindung: ok\nKonto angelegt: {address} ({id})\nEin laufendes RustyMail zeigt es nach dem nächsten Start.", address = address, id = id),
        Language::English => format!("Connection: ok\nAccount created: {address} ({id})\nA running RustyMail shows it after its next start.", address = address, id = id),
    }
}

/// Konto {address} ist angelegt ({id}), aber unvollständig: {error}
pub fn cli_created_incomplete(address: impl std::fmt::Display, id: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    cli_created_incomplete_in(crate::language(), address, id, error)
}

/// [`cli_created_incomplete`] in a given language.
pub fn cli_created_incomplete_in(language: Language, address: impl std::fmt::Display, id: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Konto {address} ist angelegt ({id}), aber unvollständig: {error}", address = address, id = id, error = error),
        Language::English => format!("Account {address} is created ({id}), but incomplete: {error}", address = address, id = id, error = error),
    }
}

/// Konto {address} ist angelegt ({id}), die Verbindung mit dem gespeicherten Passwort ging danach aber nicht.
pub fn cli_created_login_failed(address: impl std::fmt::Display, id: impl std::fmt::Display) -> String {
    cli_created_login_failed_in(crate::language(), address, id)
}

/// [`cli_created_login_failed`] in a given language.
pub fn cli_created_login_failed_in(language: Language, address: impl std::fmt::Display, id: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Konto {address} ist angelegt ({id}), die Verbindung mit dem gespeicherten Passwort ging danach aber nicht.", address = address, id = id),
        Language::English => format!("Account {address} is created ({id}), but the connection with the stored password failed afterwards.", address = address, id = id),
    }
}

/// Datenverzeichnis: {dir}
pub fn cli_data_dir(dir: impl std::fmt::Display) -> String {
    cli_data_dir_in(crate::language(), dir)
}

/// [`cli_data_dir`] in a given language.
pub fn cli_data_dir_in(language: Language, dir: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Datenverzeichnis: {dir}", dir = dir),
        Language::English => format!("Data directory: {dir}", dir = dir),
    }
}

/// verschluesselung muss tls oder starttls sein.
///
/// verschluesselung, tls and starttls are a key and its values in the file; they stay.
pub fn cli_encryption_tls_or_starttls() -> &'static str {
    cli_encryption_tls_or_starttls_in(crate::language())
}

/// [`cli_encryption_tls_or_starttls`] in a given language.
pub fn cli_encryption_tls_or_starttls_in(language: Language) -> &'static str {
    match language {
        Language::German => "verschluesselung muss tls oder starttls sein.",
        Language::English => "verschluesselung must be tls or starttls.",
    }
}

/// Fehler: {reason}
pub fn cli_error(reason: impl std::fmt::Display) -> String {
    cli_error_in(crate::language(), reason)
}

/// [`cli_error`] in a given language.
pub fn cli_error_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Fehler: {reason}", reason = reason),
        Language::English => format!("Error: {reason}", reason = reason),
    }
}

/// In der Datei fehlt: {keys}.
pub fn cli_file_lacks(keys: impl std::fmt::Display) -> String {
    cli_file_lacks_in(crate::language(), keys)
}

/// [`cli_file_lacks`] in a given language.
pub fn cli_file_lacks_in(language: Language, keys: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("In der Datei fehlt: {keys}.", keys = keys),
        Language::English => format!("Missing from the file: {keys}.", keys = keys),
    }
}

/// {path} hat die Rechte {permissions}, verlangt sind 600 — darin steht ein Passwort.
///
/// {permissions} is octal, e.g. 644.
pub fn cli_file_permissions(path: impl std::fmt::Display, permissions: impl std::fmt::Display) -> String {
    cli_file_permissions_in(crate::language(), path, permissions)
}

/// [`cli_file_permissions`] in a given language.
pub fn cli_file_permissions_in(language: Language, path: impl std::fmt::Display, permissions: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{path} hat die Rechte {permissions}, verlangt sind 600 — darin steht ein Passwort.", path = path, permissions = permissions),
        Language::English => format!("{path} has the permissions {permissions}, 600 is required — it holds a password.", path = path, permissions = permissions),
    }
}

/// {path} ist nicht prüfbar: {error}
pub fn cli_file_uncheckable(path: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    cli_file_uncheckable_in(crate::language(), path, error)
}

/// [`cli_file_uncheckable`] in a given language.
pub fn cli_file_uncheckable_in(language: Language, path: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{path} ist nicht prüfbar: {error}", path = path, error = error),
        Language::English => format!("{path} cannot be checked: {error}", path = path, error = error),
    }
}

/// {path} ist nicht lesbar: {error}
pub fn cli_file_unreadable(path: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    cli_file_unreadable_in(crate::language(), path, error)
}

/// [`cli_file_unreadable`] in a given language.
pub fn cli_file_unreadable_in(language: Language, path: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{path} ist nicht lesbar: {error}", path = path, error = error),
        Language::English => format!("{path} cannot be read: {error}", path = path, error = error),
    }
}

/// Zeile {line}: „{key}“ steht doppelt da.
pub fn cli_line_duplicate_key(line: u64, key: impl std::fmt::Display) -> String {
    cli_line_duplicate_key_in(crate::language(), line, key)
}

/// [`cli_line_duplicate_key`] in a given language.
pub fn cli_line_duplicate_key_in(language: Language, line: u64, key: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Zeile {line}: „{key}“ steht doppelt da.", line = line, key = key),
        Language::English => format!("Line {line}: “{key}” appears twice.", line = line, key = key),
    }
}

/// Zeile {line}: erwartet ist schluessel=wert.
pub fn cli_line_not_key_value(line: u64) -> String {
    cli_line_not_key_value_in(crate::language(), line)
}

/// [`cli_line_not_key_value`] in a given language.
pub fn cli_line_not_key_value_in(language: Language, line: u64) -> String {
    match language {
        Language::German => format!("Zeile {line}: erwartet ist schluessel=wert.", line = line),
        Language::English => format!("Line {line}: expected key=value.", line = line),
    }
}

/// Zeile {line}: unbekannter Schlüssel. Es gibt: {keys}.
///
/// {keys} are the file's keys (adresse, protokoll …); they stay German.
pub fn cli_line_unknown_key(line: u64, keys: impl std::fmt::Display) -> String {
    cli_line_unknown_key_in(crate::language(), line, keys)
}

/// [`cli_line_unknown_key`] in a given language.
pub fn cli_line_unknown_key_in(language: Language, line: u64, keys: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Zeile {line}: unbekannter Schlüssel. Es gibt: {keys}.", line = line, keys = keys),
        Language::English => format!("Line {line}: unknown key. There are: {keys}.", line = line, keys = keys),
    }
}

/// {address} meldet sich nicht mit einem Passwort an. Nichts geändert.
pub fn cli_no_password_login(address: impl std::fmt::Display) -> String {
    cli_no_password_login_in(crate::language(), address)
}

/// [`cli_no_password_login`] in a given language.
pub fn cli_no_password_login_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{address} meldet sich nicht mit einem Passwort an. Nichts geändert.", address = address),
        Language::English => format!("{address} does not log in with a password. Nothing changed.", address = address),
    }
}

/// Ein Konto {address} gibt es hier nicht. Nichts geändert.
pub fn cli_no_such_account(address: impl std::fmt::Display) -> String {
    cli_no_such_account_in(crate::language(), address)
}

/// [`cli_no_such_account`] in a given language.
pub fn cli_no_such_account_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Ein Konto {address} gibt es hier nicht. Nichts geändert.", address = address),
        Language::English => format!("There is no account {address} here. Nothing changed.", address = address),
    }
}

/// {path} ist keine Datei.
pub fn cli_not_a_file(path: impl std::fmt::Display) -> String {
    cli_not_a_file_in(crate::language(), path)
}

/// [`cli_not_a_file`] in a given language.
pub fn cli_not_a_file_in(language: Language, path: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{path} ist keine Datei.", path = path),
        Language::English => format!("{path} is not a file.", path = path),
    }
}

/// {reason} — nichts geändert.
pub fn cli_nothing_changed(reason: impl std::fmt::Display) -> String {
    cli_nothing_changed_in(crate::language(), reason)
}

/// [`cli_nothing_changed`] in a given language.
pub fn cli_nothing_changed_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{reason} — nichts geändert.", reason = reason),
        Language::English => format!("{reason} — nothing changed.", reason = reason),
    }
}

/// {reason} — nichts angelegt.
pub fn cli_nothing_created(reason: impl std::fmt::Display) -> String {
    cli_nothing_created_in(crate::language(), reason)
}

/// [`cli_nothing_created`] in a given language.
pub fn cli_nothing_created_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{reason} — nichts angelegt.", reason = reason),
        Language::English => format!("{reason} — nothing created.", reason = reason),
    }
}

/// Verbindung: ok⏎Passwort erneuert: {address} ({id})⏎Ein laufendes RustyMail nimmt es nach dem nächsten Start.
pub fn cli_password_renewed(address: impl std::fmt::Display, id: impl std::fmt::Display) -> String {
    cli_password_renewed_in(crate::language(), address, id)
}

/// [`cli_password_renewed`] in a given language.
pub fn cli_password_renewed_in(language: Language, address: impl std::fmt::Display, id: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Verbindung: ok\nPasswort erneuert: {address} ({id})\nEin laufendes RustyMail nimmt es nach dem nächsten Start.", address = address, id = id),
        Language::English => format!("Connection: ok\nPassword renewed: {address} ({id})\nA running RustyMail uses it after its next start.", address = address, id = id),
    }
}

/// Das neue Passwort ist gespeichert, aber: {error}
pub fn cli_password_saved_but(error: impl std::fmt::Display) -> String {
    cli_password_saved_but_in(crate::language(), error)
}

/// [`cli_password_saved_but`] in a given language.
pub fn cli_password_saved_but_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Das neue Passwort ist gespeichert, aber: {error}", error = error),
        Language::English => format!("The new password is saved, but: {error}", error = error),
    }
}

/// Das neue Passwort von {address} ist gespeichert, die Verbindung damit ging danach aber nicht.
pub fn cli_password_saved_login_failed(address: impl std::fmt::Display) -> String {
    cli_password_saved_login_failed_in(crate::language(), address)
}

/// [`cli_password_saved_login_failed`] in a given language.
pub fn cli_password_saved_login_failed_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Das neue Passwort von {address} ist gespeichert, die Verbindung damit ging danach aber nicht.", address = address),
        Language::English => format!("The new password of {address} is saved, but the connection with it failed afterwards.", address = address),
    }
}

/// protokoll muss imap oder jmap sein.
///
/// protokoll, imap and jmap are a key and its values in the file; they stay.
pub fn cli_protocol_imap_or_jmap() -> &'static str {
    cli_protocol_imap_or_jmap_in(crate::language())
}

/// [`cli_protocol_imap_or_jmap`] in a given language.
pub fn cli_protocol_imap_or_jmap_in(language: Language) -> &'static str {
    match language {
        Language::German => "protokoll muss imap oder jmap sein.",
        Language::English => "protokoll must be imap or jmap.",
    }
}

/// Die Verbindung liess sich nicht prüfen — nichts geändert.
pub fn cli_unchecked_nothing_changed() -> &'static str {
    cli_unchecked_nothing_changed_in(crate::language())
}

/// [`cli_unchecked_nothing_changed`] in a given language.
pub fn cli_unchecked_nothing_changed_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Verbindung liess sich nicht prüfen — nichts geändert.",
        Language::English => "The connection could not be checked — nothing changed.",
    }
}

/// Die Verbindung liess sich nicht prüfen — nichts angelegt.
pub fn cli_unchecked_nothing_created() -> &'static str {
    cli_unchecked_nothing_created_in(crate::language())
}

/// [`cli_unchecked_nothing_created`] in a given language.
pub fn cli_unchecked_nothing_created_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Verbindung liess sich nicht prüfen — nichts angelegt.",
        Language::English => "The connection could not be checked — nothing created.",
    }
}

/// Den Befehl gibt es nur unter Linux und macOS.
pub fn cli_unix_only() -> &'static str {
    cli_unix_only_in(crate::language())
}

/// [`cli_unix_only`] in a given language.
pub fn cli_unix_only_in(language: Language) -> &'static str {
    match language {
        Language::German => "Den Befehl gibt es nur unter Linux und macOS.",
        Language::English => "This command exists only on Linux and macOS.",
    }
}

/// Aufruf: rustymail {command} <datei>
///
/// {command} is konto-einrichten or konto-passwort; the command names stay German.
pub fn cli_usage(command: impl std::fmt::Display) -> String {
    cli_usage_in(crate::language(), command)
}

/// [`cli_usage`] in a given language.
pub fn cli_usage_in(language: Language, command: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Aufruf: rustymail {command} <datei>", command = command),
        Language::English => format!("Usage: rustymail {command} <file>", command = command),
    }
}

/// Schließen — bleibt in „Entwürfe“
pub fn close_stays_in_drafts() -> &'static str {
    close_stays_in_drafts_in(crate::language())
}

/// [`close_stays_in_drafts`] in a given language.
pub fn close_stays_in_drafts_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schließen — bleibt in „Entwürfe“",
        Language::English => "Close — stays in “Drafts”",
    }
}

/// Zitat einklappen
pub fn collapse_quote() -> &'static str {
    collapse_quote_in(crate::language())
}

/// [`collapse_quote`] in a given language.
pub fn collapse_quote_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zitat einklappen",
        Language::English => "Collapse quote",
    }
}

/// Farbschema gilt bis zum Beenden — speichern ging nicht: {error}
pub fn color_scheme_not_saved(error: impl std::fmt::Display) -> String {
    color_scheme_not_saved_in(crate::language(), error)
}

/// [`color_scheme_not_saved`] in a given language.
pub fn color_scheme_not_saved_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Farbschema gilt bis zum Beenden — speichern ging nicht: {error}", error = error),
        Language::English => format!("Colour scheme applies until you quit — saving failed: {error}", error = error),
    }
}

/// Kopieren
pub fn copy() -> &'static str {
    copy_in(crate::language())
}

/// [`copy`] in a given language.
pub fn copy_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kopieren",
        Language::English => "Copy",
    }
}

/// Adresse kopieren
pub fn copy_address() -> &'static str {
    copy_address_in(crate::language())
}

/// [`copy_address`] in a given language.
pub fn copy_address_in(language: Language) -> &'static str {
    match language {
        Language::German => "Adresse kopieren",
        Language::English => "Copy address",
    }
}

/// Angelegt.
pub fn created() -> &'static str {
    created_in(crate::language())
}

/// [`created`] in a given language.
pub fn created_in(language: Language) -> &'static str {
    match language {
        Language::German => "Angelegt.",
        Language::English => "Created.",
    }
}

/// %d.%m.%Y, %H:%M
///
/// chrono pattern: the full date in the header of an opened message.
pub fn date_pattern_header() -> &'static str {
    date_pattern_header_in(crate::language())
}

/// [`date_pattern_header`] in a given language.
pub fn date_pattern_header_in(language: Language) -> &'static str {
    match language {
        Language::German => "%d.%m.%Y, %H:%M",
        Language::English => "%b %-d, %Y, %H:%M",
    }
}

/// %d.%m.%Y
///
/// chrono pattern: a mail in the list from an earlier year.
pub fn date_pattern_list_older() -> &'static str {
    date_pattern_list_older_in(crate::language())
}

/// [`date_pattern_list_older`] in a given language.
pub fn date_pattern_list_older_in(language: Language) -> &'static str {
    match language {
        Language::German => "%d.%m.%Y",
        Language::English => "%b %-d, %Y",
    }
}

/// %d.%m. %H:%M
///
/// chrono pattern: a mail in the list from this year, not today.
pub fn date_pattern_list_this_year() -> &'static str {
    date_pattern_list_this_year_in(crate::language())
}

/// [`date_pattern_list_this_year`] in a given language.
pub fn date_pattern_list_this_year_in(language: Language) -> &'static str {
    match language {
        Language::German => "%d.%m. %H:%M",
        Language::English => "%b %-d, %H:%M",
    }
}

/// %d.%m.%Y um %H:%M
///
/// chrono pattern: the date in the reply and forward header, which goes into the mail.
pub fn date_pattern_quote() -> &'static str {
    date_pattern_quote_in(crate::language())
}

/// [`date_pattern_quote`] in a given language.
pub fn date_pattern_quote_in(language: Language) -> &'static str {
    match language {
        Language::German => "%d.%m.%Y um %H:%M",
        Language::English => "%b %-d, %Y at %H:%M",
    }
}

/// %d.%m.
///
/// chrono pattern: day and month in a snooze time (Mo 22.12. 08:00).
pub fn date_pattern_snooze_day() -> &'static str {
    date_pattern_snooze_day_in(crate::language())
}

/// [`date_pattern_snooze_day`] in a given language.
pub fn date_pattern_snooze_day_in(language: Language) -> &'static str {
    match language {
        Language::German => "%d.%m.",
        Language::English => "%b %-d",
    }
}

/// Datum auswählen
pub fn date_placeholder() -> &'static str {
    date_placeholder_in(crate::language())
}

/// [`date_placeholder`] in a given language.
pub fn date_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Datum auswählen",
        Language::English => "Select date",
    }
}

/// Uhrzeit
pub fn date_time() -> &'static str {
    date_time_in(crate::language())
}

/// [`date_time`] in a given language.
pub fn date_time_in(language: Language) -> &'static str {
    match language {
        Language::German => "Uhrzeit",
        Language::English => "Time",
    }
}

/// {weekday}, {day}. {month}
///
/// A day in the conversation, this year: Montag, 21. Dezember.
pub fn day_heading(weekday: impl std::fmt::Display, day: u64, month: impl std::fmt::Display) -> String {
    day_heading_in(crate::language(), weekday, day, month)
}

/// [`day_heading`] in a given language.
pub fn day_heading_in(language: Language, weekday: impl std::fmt::Display, day: u64, month: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{weekday}, {day}. {month}", weekday = weekday, day = day, month = month),
        Language::English => format!("{weekday}, {month} {day}", weekday = weekday, month = month, day = day),
    }
}

/// {weekday}, {day}. {month} {year}
pub fn day_heading_with_year(weekday: impl std::fmt::Display, day: u64, month: impl std::fmt::Display, year: u64) -> String {
    day_heading_with_year_in(crate::language(), weekday, day, month, year)
}

/// [`day_heading_with_year`] in a given language.
pub fn day_heading_with_year_in(language: Language, weekday: impl std::fmt::Display, day: u64, month: impl std::fmt::Display, year: u64) -> String {
    match language {
        Language::German => format!("{weekday}, {day}. {month} {year}", weekday = weekday, day = day, month = month, year = year),
        Language::English => format!("{weekday}, {month} {day}, {year}", weekday = weekday, month = month, day = day, year = year),
    }
}

/// Löschen (Entf)
pub fn delete_with_key() -> &'static str {
    delete_with_key_in(crate::language())
}

/// [`delete_with_key`] in a given language.
pub fn delete_with_key_in(language: Language) -> &'static str {
    match language {
        Language::German => "Löschen (Entf)",
        Language::English => "Delete (Del)",
    }
}

/// OK
pub fn dialog_ok() -> &'static str {
    dialog_ok_in(crate::language())
}

/// [`dialog_ok`] in a given language.
pub fn dialog_ok_in(language: Language) -> &'static str {
    match language {
        Language::German => "OK",
        Language::English => "OK",
    }
}

/// Der Entwurf ließ sich nicht verwerfen: {error}
pub fn draft_discard_failed(error: impl std::fmt::Display) -> String {
    draft_discard_failed_in(crate::language(), error)
}

/// [`draft_discard_failed`] in a given language.
pub fn draft_discard_failed_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Entwurf ließ sich nicht verwerfen: {error}", error = error),
        Language::English => format!("The draft could not be discarded: {error}", error = error),
    }
}

/// Dieser Entwurf kam mit Formatierung aus einem anderen Programm. Schreibst du hier weiter, bleibt davon nur der Text.
pub fn draft_formatting_from_elsewhere() -> &'static str {
    draft_formatting_from_elsewhere_in(crate::language())
}

/// [`draft_formatting_from_elsewhere`] in a given language.
pub fn draft_formatting_from_elsewhere_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dieser Entwurf kam mit Formatierung aus einem anderen Programm. Schreibst du hier weiter, bleibt davon nur der Text.",
        Language::English => "This draft came with formatting from another program. If you go on writing here, only its text stays.",
    }
}

/// Entwurf nicht gesichert
pub fn draft_not_saved() -> &'static str {
    draft_not_saved_in(crate::language())
}

/// [`draft_not_saved`] in a given language.
pub fn draft_not_saved_in(language: Language) -> &'static str {
    match language {
        Language::German => "Entwurf nicht gesichert",
        Language::English => "Draft not saved",
    }
}

/// Der Entwurf ließ sich nicht sichern: {error}
pub fn draft_save_failed(error: impl std::fmt::Display) -> String {
    draft_save_failed_in(crate::language(), error)
}

/// [`draft_save_failed`] in a given language.
pub fn draft_save_failed_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Entwurf ließ sich nicht sichern: {error}", error = error),
        Language::English => format!("The draft could not be saved: {error}", error = error),
    }
}

/// Entwurf gespeichert
pub fn draft_saved() -> &'static str {
    draft_saved_in(crate::language())
}

/// [`draft_saved`] in a given language.
pub fn draft_saved_in(language: Language) -> &'static str {
    match language {
        Language::German => "Entwurf gespeichert",
        Language::English => "Draft saved",
    }
}

/// Entwurf gelöscht / {count} Entwürfe gelöscht
///
/// Next to the undo button. Not in the trash: a draft is gone at the server as well.
pub fn drafts_deleted(count: u64) -> String {
    drafts_deleted_in(crate::language(), count)
}

/// [`drafts_deleted`] in a given language.
pub fn drafts_deleted_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => "Entwurf gelöscht".to_owned(),
        (Language::German, false) => format!("{count} Entwürfe gelöscht", count = count),
        (Language::English, true) => "Draft deleted".to_owned(),
        (Language::English, false) => format!("{count} drafts deleted", count = count),
    }
}

/// Wird gezeichnet …
pub fn drawing_ellipsis() -> &'static str {
    drawing_ellipsis_in(crate::language())
}

/// [`drawing_ellipsis`] in a given language.
pub fn drawing_ellipsis_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wird gezeichnet …",
        Language::English => "Drawing …",
    }
}

/// E-Mail-Adresse
pub fn email_address_field() -> &'static str {
    email_address_field_in(crate::language())
}

/// [`email_address_field`] in a given language.
pub fn email_address_field_in(language: Language) -> &'static str {
    match language {
        Language::German => "E-Mail-Adresse",
        Language::English => "Email address",
    }
}

/// Verschlüsselung beim Lesen
pub fn encryption_for_reading() -> &'static str {
    encryption_for_reading_in(crate::language())
}

/// [`encryption_for_reading`] in a given language.
pub fn encryption_for_reading_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verschlüsselung beim Lesen",
        Language::English => "Encryption for reading",
    }
}

/// Ältere werden geholt …
pub fn fetching_older_short() -> &'static str {
    fetching_older_short_in(crate::language())
}

/// [`fetching_older_short`] in a given language.
pub fn fetching_older_short_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ältere werden geholt …",
        Language::English => "Fetching older …",
    }
}

/// Weniger Formate
pub fn fewer_formats() -> &'static str {
    fewer_formats_in(crate::language())
}

/// [`fewer_formats`] in a given language.
pub fn fewer_formats_in(language: Language) -> &'static str {
    match language {
        Language::German => "Weniger Formate",
        Language::English => "Fewer formats",
    }
}

/// Leeren
///
/// What a screen reader says for the cross in a field.
pub fn field_clear() -> &'static str {
    field_clear_in(crate::language())
}

/// [`field_clear`] in a given language.
pub fn field_clear_in(language: Language) -> &'static str {
    match language {
        Language::German => "Leeren",
        Language::English => "Clear",
    }
}

/// Ausschneiden
pub fn field_cut() -> &'static str {
    field_cut_in(crate::language())
}

/// [`field_cut`] in a given language.
pub fn field_cut_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ausschneiden",
        Language::English => "Cut",
    }
}

/// Verringern
pub fn field_decrement() -> &'static str {
    field_decrement_in(crate::language())
}

/// [`field_decrement`] in a given language.
pub fn field_decrement_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verringern",
        Language::English => "Decrease",
    }
}

/// Zur Definition
pub fn field_go_to_definition() -> &'static str {
    field_go_to_definition_in(crate::language())
}

/// [`field_go_to_definition`] in a given language.
pub fn field_go_to_definition_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zur Definition",
        Language::English => "Go to definition",
    }
}

/// Passwort ausblenden
pub fn field_hide_password() -> &'static str {
    field_hide_password_in(crate::language())
}

/// [`field_hide_password`] in a given language.
pub fn field_hide_password_in(language: Language) -> &'static str {
    match language {
        Language::German => "Passwort ausblenden",
        Language::English => "Hide password",
    }
}

/// Erhöhen
pub fn field_increment() -> &'static str {
    field_increment_in(crate::language())
}

/// [`field_increment`] in a given language.
pub fn field_increment_in(language: Language) -> &'static str {
    match language {
        Language::German => "Erhöhen",
        Language::English => "Increase",
    }
}

/// Schreibweise lernen
pub fn field_learn_spelling() -> &'static str {
    field_learn_spelling_in(crate::language())
}

/// [`field_learn_spelling`] in a given language.
pub fn field_learn_spelling_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schreibweise lernen",
        Language::English => "Learn spelling",
    }
}

/// Keine Vorschläge
pub fn field_no_guesses() -> &'static str {
    field_no_guesses_in(crate::language())
}

/// [`field_no_guesses`] in a given language.
pub fn field_no_guesses_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine Vorschläge",
        Language::English => "No guesses found",
    }
}

/// Einfügen
pub fn field_paste() -> &'static str {
    field_paste_in(crate::language())
}

/// [`field_paste`] in a given language.
pub fn field_paste_in(language: Language) -> &'static str {
    match language {
        Language::German => "Einfügen",
        Language::English => "Paste",
    }
}

/// Ersetzen
pub fn field_replace() -> &'static str {
    field_replace_in(crate::language())
}

/// [`field_replace`] in a given language.
pub fn field_replace_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ersetzen",
        Language::English => "Replace",
    }
}

/// Alle ersetzen
pub fn field_replace_all() -> &'static str {
    field_replace_all_in(crate::language())
}

/// [`field_replace_all`] in a given language.
pub fn field_replace_all_in(language: Language) -> &'static str {
    match language {
        Language::German => "Alle ersetzen",
        Language::English => "Replace all",
    }
}

/// Alles auswählen
pub fn field_select_all() -> &'static str {
    field_select_all_in(crate::language())
}

/// [`field_select_all`] in a given language.
pub fn field_select_all_in(language: Language) -> &'static str {
    match language {
        Language::German => "Alles auswählen",
        Language::English => "Select all",
    }
}

/// Code-Aktionen anzeigen
pub fn field_show_code_actions() -> &'static str {
    field_show_code_actions_in(crate::language())
}

/// [`field_show_code_actions`] in a given language.
pub fn field_show_code_actions_in(language: Language) -> &'static str {
    match language {
        Language::German => "Code-Aktionen anzeigen",
        Language::English => "Show code actions",
    }
}

/// Passwort anzeigen
pub fn field_show_password() -> &'static str {
    field_show_password_in(crate::language())
}

/// [`field_show_password`] in a given language.
pub fn field_show_password_in(language: Language) -> &'static str {
    match language {
        Language::German => "Passwort anzeigen",
        Language::English => "Show password",
    }
}

/// Die Dateiauswahl ging nicht auf: {error}
pub fn file_picker_failed(error: impl std::fmt::Display) -> String {
    file_picker_failed_in(crate::language(), error)
}

/// [`file_picker_failed`] in a given language.
pub fn file_picker_failed_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Die Dateiauswahl ging nicht auf: {error}", error = error),
        Language::English => format!("The file picker did not open: {error}", error = error),
    }
}

/// „{name}“: {reason}
pub fn file_reason(name: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    file_reason_in(crate::language(), name, reason)
}

/// [`file_reason`] in a given language.
pub fn file_reason_in(language: Language, name: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{name}“: {reason}", name = name, reason = reason),
        Language::English => format!("“{name}”: {reason}", name = name, reason = reason),
    }
}

/// Als gesendet abgelegt.
pub fn filed_as_sent() -> &'static str {
    filed_as_sent_in(crate::language())
}

/// [`filed_as_sent`] in a given language.
pub fn filed_as_sent_in(language: Language) -> &'static str {
    match language {
        Language::German => "Als gesendet abgelegt.",
        Language::English => "Filed as sent.",
    }
}

/// Filtern und sortieren ({sorting})
pub fn filter_and_sort_with(sorting: impl std::fmt::Display) -> String {
    filter_and_sort_with_in(crate::language(), sorting)
}

/// [`filter_and_sort_with`] in a given language.
pub fn filter_and_sort_with_in(language: Language, sorting: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Filtern und sortieren ({sorting})", sorting = sorting),
        Language::English => format!("Filter and sort ({sorting})", sorting = sorting),
    }
}

/// {count} offen
///
/// How many conversations of the list still wait for a decision.
pub fn folder_review_open(count: u64) -> String {
    folder_review_open_in(crate::language(), count)
}

/// [`folder_review_open`] in a given language.
pub fn folder_review_open_in(language: Language, count: u64) -> String {
    match language {
        Language::German => format!("{count} offen", count = count),
        Language::English => format!("{count} open", count = count),
    }
}

/// {done} von {total}
///
/// While the assistant works through the selected conversations.
pub fn folder_review_progress(done: u64, total: u64) -> String {
    folder_review_progress_in(crate::language(), done, total)
}

/// [`folder_review_progress`] in a given language.
pub fn folder_review_progress_in(language: Language, done: u64, total: u64) -> String {
    match language {
        Language::German => format!("{done} von {total}", done = done, total = total),
        Language::English => format!("{done} of {total}", done = done, total = total),
    }
}

/// Ordner vorschlagen geht für höchstens {limit} Gespräche auf einmal, ausgewählt sind {count}. Es wurde nichts angefragt.
pub fn folder_review_too_many(limit: u64, count: u64) -> String {
    folder_review_too_many_in(crate::language(), limit, count)
}

/// [`folder_review_too_many`] in a given language.
pub fn folder_review_too_many_in(language: Language, limit: u64, count: u64) -> String {
    match language {
        Language::German => format!("Ordner vorschlagen geht für höchstens {limit} Gespräche auf einmal, ausgewählt sind {count}. Es wurde nichts angefragt.", limit = limit, count = count),
        Language::English => format!("Folders can be suggested for at most {limit} conversations at once, {count} are selected. Nothing was asked.", limit = limit, count = count),
    }
}

/// Ordnervorschläge
///
/// Title of the list with one suggested folder per selected conversation.
pub fn folder_suggestions() -> &'static str {
    folder_suggestions_in(crate::language())
}

/// [`folder_suggestions`] in a given language.
pub fn folder_suggestions_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ordnervorschläge",
        Language::English => "Folder suggestions",
    }
}

/// Ordner nicht erreichbar
pub fn folder_unreachable() -> &'static str {
    folder_unreachable_in(crate::language())
}

/// [`folder_unreachable`] in a given language.
pub fn folder_unreachable_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ordner nicht erreichbar",
        Language::English => "Folder unreachable",
    }
}

/// Ordner von {account}
///
/// Accessibility label of the arrow at an account.
pub fn folders_of(account: impl std::fmt::Display) -> String {
    folders_of_in(crate::language(), account)
}

/// [`folders_of`] in a given language.
pub fn folders_of_in(language: Language, account: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Ordner von {account}", account = account),
        Language::English => format!("Folders of {account}", account = account),
    }
}

/// Gefunden: {path}
pub fn found_at(path: impl std::fmt::Display) -> String {
    found_at_in(crate::language(), path)
}

/// [`found_at`] in a given language.
pub fn found_at_in(language: Language, path: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Gefunden: {path}", path = path),
        Language::English => format!("Found: {path}", path = path),
    }
}

/// Von
pub fn from_label() -> &'static str {
    from_label_in(crate::language())
}

/// [`from_label`] in a given language.
pub fn from_label_in(language: Language) -> &'static str {
    match language {
        Language::German => "Von",
        Language::English => "From",
    }
}

/// Überschrift oder Absatz
pub fn heading_or_paragraph() -> &'static str {
    heading_or_paragraph_in(crate::language())
}

/// [`heading_or_paragraph`] in a given language.
pub fn heading_or_paragraph_in(language: Language) -> &'static str {
    match language {
        Language::German => "Überschrift oder Absatz",
        Language::English => "Heading or paragraph",
    }
}

/// Zitat ausblenden
pub fn hide_quote() -> &'static str {
    hide_quote_in(crate::language())
}

/// [`hide_quote`] in a given language.
pub fn hide_quote_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zitat ausblenden",
        Language::English => "Hide quote",
    }
}

/// 1 Treffer / {count} Treffer
pub fn hits(count: u64) -> String {
    hits_in(crate::language(), count)
}

/// [`hits`] in a given language.
pub fn hits_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => "1 Treffer".to_owned(),
        (Language::German, false) => format!("{count} Treffer", count = count),
        (Language::English, true) => "1 hit".to_owned(),
        (Language::English, false) => format!("{count} hits", count = count),
    }
}

/// [Bild: {what}]
pub fn image_alt_marker(what: impl std::fmt::Display) -> String {
    image_alt_marker_in(crate::language(), what)
}

/// [`image_alt_marker`] in a given language.
pub fn image_alt_marker_in(language: Language, what: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("[Bild: {what}]", what = what),
        Language::English => format!("[Image: {what}]", what = what),
    }
}

/// Dieses Bildformat geht nicht in eine Mail.
pub fn image_format_not_for_mail() -> &'static str {
    image_format_not_for_mail_in(crate::language())
}

/// [`image_format_not_for_mail`] in a given language.
pub fn image_format_not_for_mail_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dieses Bildformat geht nicht in eine Mail.",
        Language::English => "This image format cannot go into a mail.",
    }
}

/// „{name}“ ist zu groß für ein Bild im Text — als Anhang geht es.
pub fn image_too_big_inline(name: impl std::fmt::Display) -> String {
    image_too_big_inline_in(crate::language(), name)
}

/// [`image_too_big_inline`] in a given language.
pub fn image_too_big_inline_in(language: Language, name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{name}“ ist zu groß für ein Bild im Text — als Anhang geht es.", name = name),
        Language::English => format!("“{name}” is too big for an image in the text — as an attachment it works.", name = name),
    }
}

/// IMAP-Server
pub fn imap_server() -> &'static str {
    imap_server_in(crate::language())
}

/// [`imap_server`] in a given language.
pub fn imap_server_in(language: Language) -> &'static str {
    match language {
        Language::German => "IMAP-Server",
        Language::English => "IMAP server",
    }
}

/// In einer Minute (Test)
///
/// Only in test builds.
pub fn in_one_minute_test() -> &'static str {
    in_one_minute_test_in(crate::language())
}

/// [`in_one_minute_test`] in a given language.
pub fn in_one_minute_test_in(language: Language) -> &'static str {
    match language {
        Language::German => "In einer Minute (Test)",
        Language::English => "In one minute (test)",
    }
}

/// Einrücken (Tab)
pub fn indent_with_key() -> &'static str {
    indent_with_key_in(crate::language())
}

/// [`indent_with_key`] in a given language.
pub fn indent_with_key_in(language: Language) -> &'static str {
    match language {
        Language::German => "Einrücken (Tab)",
        Language::English => "Indent (Tab)",
    }
}

/// Einfügen
///
/// Button of the file dialog that picks an image.
pub fn insert_button() -> &'static str {
    insert_button_in(crate::language())
}

/// [`insert_button`] in a given language.
pub fn insert_button_in(language: Language) -> &'static str {
    match language {
        Language::German => "Einfügen",
        Language::English => "Insert",
    }
}

/// Bild einfügen (auch mit {shortcut})
pub fn insert_image_with_shortcut(shortcut: impl std::fmt::Display) -> String {
    insert_image_with_shortcut_in(crate::language(), shortcut)
}

/// [`insert_image_with_shortcut`] in a given language.
pub fn insert_image_with_shortcut_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Bild einfügen (auch mit {shortcut})", shortcut = shortcut),
        Language::English => format!("Insert image (also with {shortcut})", shortcut = shortcut),
    }
}

/// Einsetzen
pub fn insert_into_editor() -> &'static str {
    insert_into_editor_in(crate::language())
}

/// [`insert_into_editor`] in a given language.
pub fn insert_into_editor_in(language: Language) -> &'static str {
    match language {
        Language::German => "Einsetzen",
        Language::English => "Insert",
    }
}

/// Signatur einfügen
pub fn insert_signature() -> &'static str {
    insert_signature_in(crate::language())
}

/// [`insert_signature`] in a given language.
pub fn insert_signature_in(language: Language) -> &'static str {
    match language {
        Language::German => "Signatur einfügen",
        Language::English => "Insert signature",
    }
}

/// Interner Fehler: {error}
pub fn internal_error(error: impl std::fmt::Display) -> String {
    internal_error_in(crate::language(), error)
}

/// [`internal_error`] in a given language.
pub fn internal_error_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Interner Fehler: {error}", error = error),
        Language::English => format!("Internal error: {error}", error = error),
    }
}

/// Kursiv ({shortcut})
pub fn italic_with_shortcut(shortcut: impl std::fmt::Display) -> String {
    italic_with_shortcut_in(crate::language(), shortcut)
}

/// [`italic_with_shortcut`] in a given language.
pub fn italic_with_shortcut_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Kursiv ({shortcut})", shortcut = shortcut),
        Language::English => format!("Italic ({shortcut})", shortcut = shortcut),
    }
}

/// Verschlüsselung: HTTPS. Ohne Verschlüsselung meldet sich RustyMail nirgends an.
pub fn jmap_encryption_hint() -> &'static str {
    jmap_encryption_hint_in(crate::language())
}

/// [`jmap_encryption_hint`] in a given language.
pub fn jmap_encryption_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verschlüsselung: HTTPS. Ohne Verschlüsselung meldet sich RustyMail nirgends an.",
        Language::English => "Encryption: HTTPS. RustyMail never logs in without encryption.",
    }
}

/// JMAP-Server
pub fn jmap_server() -> &'static str {
    jmap_server_in(crate::language())
}

/// [`jmap_server`] in a given language.
pub fn jmap_server_in(language: Language) -> &'static str {
    match language {
        Language::German => "JMAP-Server",
        Language::English => "JMAP server",
    }
}

/// Strg
///
/// The Control key, as printed on the keyboard.
pub fn key_ctrl() -> &'static str {
    key_ctrl_in(crate::language())
}

/// [`key_ctrl`] in a given language.
pub fn key_ctrl_in(language: Language) -> &'static str {
    match language {
        Language::German => "Strg",
        Language::English => "Ctrl",
    }
}

/// Umschalt
pub fn key_shift() -> &'static str {
    key_shift_in(crate::language())
}

/// [`key_shift`] in a given language.
pub fn key_shift_in(language: Language) -> &'static str {
    match language {
        Language::German => "Umschalt",
        Language::English => "Shift",
    }
}

/// Tresoreintrag nicht löschbar: {reason}
pub fn keyring_entry_undeletable(reason: impl std::fmt::Display) -> String {
    keyring_entry_undeletable_in(crate::language(), reason)
}

/// [`keyring_entry_undeletable`] in a given language.
pub fn keyring_entry_undeletable_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Tresoreintrag nicht löschbar: {reason}", reason = reason),
        Language::English => format!("keyring entry cannot be deleted: {reason}", reason = reason),
    }
}

/// Kopf nicht lesbar
pub fn keyring_header_unreadable() -> &'static str {
    keyring_header_unreadable_in(crate::language())
}

/// [`keyring_header_unreadable`] in a given language.
pub fn keyring_header_unreadable_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kopf nicht lesbar",
        Language::English => "header not readable",
    }
}

/// Kopf ohne Anzahl
pub fn keyring_header_without_count() -> &'static str {
    keyring_header_without_count_in(crate::language())
}

/// [`keyring_header_without_count`] in a given language.
pub fn keyring_header_without_count_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kopf ohne Anzahl",
        Language::English => "header without a count",
    }
}

/// alter Eintrag ist kein UTF-16
pub fn keyring_legacy_not_utf16() -> &'static str {
    keyring_legacy_not_utf16_in(crate::language())
}

/// [`keyring_legacy_not_utf16`] in a given language.
pub fn keyring_legacy_not_utf16_in(language: Language) -> &'static str {
    match language {
        Language::German => "alter Eintrag ist kein UTF-16",
        Language::English => "old entry is not UTF-16",
    }
}

/// Anzahl der Teile nicht lesbar
pub fn keyring_part_count_unreadable() -> &'static str {
    keyring_part_count_unreadable_in(crate::language())
}

/// [`keyring_part_count_unreadable`] in a given language.
pub fn keyring_part_count_unreadable_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anzahl der Teile nicht lesbar",
        Language::English => "number of parts not readable",
    }
}

/// Teil {position} von {count} fehlt
pub fn keyring_part_missing(position: u64, count: u64) -> String {
    keyring_part_missing_in(crate::language(), position, count)
}

/// [`keyring_part_missing`] in a given language.
pub fn keyring_part_missing_in(language: Language, position: u64, count: u64) -> String {
    match language {
        Language::German => format!("Teil {position} von {count} fehlt", position = position, count = count),
        Language::English => format!("part {position} of {count} is missing", position = position, count = count),
    }
}

/// Geheimnis ist kein UTF-8
pub fn keyring_secret_not_utf8() -> &'static str {
    keyring_secret_not_utf8_in(crate::language())
}

/// [`keyring_secret_not_utf8`] in a given language.
pub fn keyring_secret_not_utf8_in(language: Language) -> &'static str {
    match language {
        Language::German => "Geheimnis ist kein UTF-8",
        Language::English => "secret is not UTF-8",
    }
}

/// kein Tresor erreichbar: {error}
pub fn keyring_unreachable(error: impl std::fmt::Display) -> String {
    keyring_unreachable_in(crate::language(), error)
}

/// [`keyring_unreachable`] in a given language.
pub fn keyring_unreachable_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("kein Tresor erreichbar: {error}", error = error),
        Language::English => format!("no keyring reachable: {error}", error = error),
    }
}

/// Tresor nicht lesbar: {reason}
pub fn keyring_unreadable_desktop(reason: impl std::fmt::Display) -> String {
    keyring_unreadable_desktop_in(crate::language(), reason)
}

/// [`keyring_unreadable_desktop`] in a given language.
pub fn keyring_unreadable_desktop_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Tresor nicht lesbar: {reason}", reason = reason),
        Language::English => format!("keyring not readable: {reason}", reason = reason),
    }
}

/// Tresor nicht beschreibbar: {reason}
pub fn keyring_unwritable(reason: impl std::fmt::Display) -> String {
    keyring_unwritable_in(crate::language(), reason)
}

/// [`keyring_unwritable`] in a given language.
pub fn keyring_unwritable_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Tresor nicht beschreibbar: {reason}", reason = reason),
        Language::English => format!("keyring not writable: {reason}", reason = reason),
    }
}

/// Automatisch (System)
pub fn language_automatic() -> &'static str {
    language_automatic_in(crate::language())
}

/// [`language_automatic`] in a given language.
pub fn language_automatic_in(language: Language) -> &'static str {
    match language {
        Language::German => "Automatisch (System)",
        Language::English => "Automatic (system)",
    }
}

/// Sprache
pub fn language_heading() -> &'static str {
    language_heading_in(crate::language())
}

/// [`language_heading`] in a given language.
pub fn language_heading_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sprache",
        Language::English => "Language",
    }
}

/// Automatisch folgt der Sprachliste des Systems; nennt sie weder Deutsch noch Englisch, gilt Deutsch.
pub fn language_hint() -> &'static str {
    language_hint_in(crate::language())
}

/// [`language_hint`] in a given language.
pub fn language_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Automatisch folgt der Sprachliste des Systems; nennt sie weder Deutsch noch Englisch, gilt Deutsch.",
        Language::English => "Automatic follows the system's list of languages; if it names neither German nor English, German applies.",
    }
}

/// Sprache gilt bis zum Beenden — speichern ging nicht: {error}
pub fn language_not_saved(error: impl std::fmt::Display) -> String {
    language_not_saved_in(crate::language(), error)
}

/// [`language_not_saved`] in a given language.
pub fn language_not_saved_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Sprache gilt bis zum Beenden — speichern ging nicht: {error}", error = error),
        Language::English => format!("Language applies until you quit — saving failed: {error}", error = error),
    }
}

/// Weglassen
pub fn leave_out() -> &'static str {
    leave_out_in(crate::language())
}

/// [`leave_out`] in a given language.
pub fn leave_out_in(language: Language) -> &'static str {
    match language {
        Language::German => "Weglassen",
        Language::English => "Leave out",
    }
}

/// Hell oder dunkel
pub fn light_or_dark() -> &'static str {
    light_or_dark_in(crate::language())
}

/// [`light_or_dark`] in a given language.
pub fn light_or_dark_in(language: Language) -> &'static str {
    match language {
        Language::German => "Hell oder dunkel",
        Language::English => "Light or dark",
    }
}

/// Vor dem Ziel steht „{username}@“ — das ist nur ein Benutzername. Der Verweis führt zu „{target}“.
pub fn link_has_user_part(username: impl std::fmt::Display, target: impl std::fmt::Display) -> String {
    link_has_user_part_in(crate::language(), username, target)
}

/// [`link_has_user_part`] in a given language.
pub fn link_has_user_part_in(language: Language, username: impl std::fmt::Display, target: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Vor dem Ziel steht „{username}@“ — das ist nur ein Benutzername. Der Verweis führt zu „{target}“.", username = username, target = target),
        Language::English => format!("Before the target stands “{username}@” — that is only a user name. The link leads to “{target}”.", username = username, target = target),
    }
}

/// Der Rechnername enthält Sonderzeichen; in ASCII heisst er „{host}“. Buchstaben aus anderen Schriften können wie lateinische aussehen.
pub fn link_idn_host(host: impl std::fmt::Display) -> String {
    link_idn_host_in(crate::language(), host)
}

/// [`link_idn_host`] in a given language.
pub fn link_idn_host_in(language: Language, host: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Rechnername enthält Sonderzeichen; in ASCII heisst er „{host}“. Buchstaben aus anderen Schriften können wie lateinische aussehen.", host = host),
        Language::English => format!("The host name contains special characters; in ASCII it is “{host}”. Letters from other scripts can look like Latin ones.", host = host),
    }
}

/// Dieser Verweis führt zu:
pub fn link_leads_to() -> &'static str {
    link_leads_to_in(crate::language())
}

/// [`link_leads_to`] in a given language.
pub fn link_leads_to_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dieser Verweis führt zu:",
        Language::English => "This link leads to:",
    }
}

/// Der Text des Verweises nennt „{named}“, er führt aber zu „{target}“.
pub fn link_names_other_domain(named: impl std::fmt::Display, target: impl std::fmt::Display) -> String {
    link_names_other_domain_in(crate::language(), named, target)
}

/// [`link_names_other_domain`] in a given language.
pub fn link_names_other_domain_in(language: Language, named: impl std::fmt::Display, target: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Text des Verweises nennt „{named}“, er führt aber zu „{target}“.", named = named, target = target),
        Language::English => format!("The link text names “{named}”, but it leads to “{target}”.", named = named, target = target),
    }
}

/// „{target}“ wird nicht geöffnet.
pub fn link_not_opened(target: impl std::fmt::Display) -> String {
    link_not_opened_in(crate::language(), target)
}

/// [`link_not_opened`] in a given language.
pub fn link_not_opened_in(language: Language, target: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{target}“ wird nicht geöffnet.", target = target),
        Language::English => format!("“{target}” will not be opened.", target = target),
    }
}

/// Dieses Ziel lässt sich nicht als Verweis setzen. Erlaubt sind Webadressen (https://…) und Mailadressen.
pub fn link_target_not_allowed() -> &'static str {
    link_target_not_allowed_in(crate::language())
}

/// [`link_target_not_allowed`] in a given language.
pub fn link_target_not_allowed_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dieses Ziel lässt sich nicht als Verweis setzen. Erlaubt sind Webadressen (https://…) und Mailadressen.",
        Language::English => "This target cannot be a link. Web addresses (https://…) and mail addresses are allowed.",
    }
}

/// https://… oder name@…
pub fn link_target_placeholder() -> &'static str {
    link_target_placeholder_in(crate::language())
}

/// [`link_target_placeholder`] in a given language.
pub fn link_target_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "https://… oder name@…",
        Language::English => "https://… or name@…",
    }
}

/// Verweis auf
pub fn link_to() -> &'static str {
    link_to_in(crate::language())
}

/// [`link_to`] in a given language.
pub fn link_to_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verweis auf",
        Language::English => "Link to",
    }
}

/// Verweis ({shortcut})
pub fn link_with_shortcut(shortcut: impl std::fmt::Display) -> String {
    link_with_shortcut_in(crate::language(), shortcut)
}

/// [`link_with_shortcut`] in a given language.
pub fn link_with_shortcut_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Verweis ({shortcut})", shortcut = shortcut),
        Language::English => format!("Link ({shortcut})", shortcut = shortcut),
    }
}

/// Keine Treffer
pub fn list_empty() -> &'static str {
    list_empty_in(crate::language())
}

/// [`list_empty`] in a given language.
pub fn list_empty_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine Treffer",
        Language::English => "No results",
    }
}

/// Suchen …
pub fn list_search_placeholder() -> &'static str {
    list_search_placeholder_in(crate::language())
}

/// [`list_search_placeholder`] in a given language.
pub fn list_search_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Suchen …",
        Language::English => "Search…",
    }
}

/// HTML laden
///
/// Button of the file dialog that picks a signature file.
pub fn load_html() -> &'static str {
    load_html_in(crate::language())
}

/// [`load_html`] in a given language.
pub fn load_html_in(language: Language) -> &'static str {
    match language {
        Language::German => "HTML laden",
        Language::English => "Load HTML",
    }
}

/// Wird geladen …
pub fn loading_ellipsis() -> &'static str {
    loading_ellipsis_in(crate::language())
}

/// [`loading_ellipsis`] in a given language.
pub fn loading_ellipsis_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wird geladen …",
        Language::English => "Loading …",
    }
}

/// lädt…
pub fn loading_short() -> &'static str {
    loading_short_in(crate::language())
}

/// [`loading_short`] in a given language.
pub fn loading_short_in(language: Language) -> &'static str {
    match language {
        Language::German => "lädt…",
        Language::English => "loading…",
    }
}

/// Neu anmelden
pub fn log_in_again() -> &'static str {
    log_in_again_in(crate::language())
}

/// [`log_in_again`] in a given language.
pub fn log_in_again_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neu anmelden",
        Language::English => "Log in again",
    }
}

/// Bitte im Browser bei {provider} anmelden. Danach geht es hier weiter.
pub fn log_in_at_browser(provider: impl std::fmt::Display) -> String {
    log_in_at_browser_in(crate::language(), provider)
}

/// [`log_in_at_browser`] in a given language.
pub fn log_in_at_browser_in(language: Language, provider: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Bitte im Browser bei {provider} anmelden. Danach geht es hier weiter.", provider = provider),
        Language::English => format!("Please log in at {provider} in the browser. Then it continues here.", provider = provider),
    }
}

/// Im Browser anmelden
pub fn log_in_in_browser() -> &'static str {
    log_in_in_browser_in(crate::language())
}

/// [`log_in_in_browser`] in a given language.
pub fn log_in_in_browser_in(language: Language) -> &'static str {
    match language {
        Language::German => "Im Browser anmelden",
        Language::English => "Log in in the browser",
    }
}

/// Mit Google anmelden
pub fn log_in_with_google() -> &'static str {
    log_in_with_google_in(crate::language())
}

/// [`log_in_with_google`] in a given language.
pub fn log_in_with_google_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mit Google anmelden",
        Language::English => "Log in with Google",
    }
}

/// Mit Microsoft anmelden
pub fn log_in_with_microsoft() -> &'static str {
    log_in_with_microsoft_in(crate::language())
}

/// [`log_in_with_microsoft`] in a given language.
pub fn log_in_with_microsoft_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mit Microsoft anmelden",
        Language::English => "Log in with Microsoft",
    }
}

/// Angemeldet.
pub fn logged_in() -> &'static str {
    logged_in_in(crate::language())
}

/// [`logged_in`] in a given language.
pub fn logged_in_in(language: Language) -> &'static str {
    match language {
        Language::German => "Angemeldet.",
        Language::English => "Logged in.",
    }
}

/// Neu angemeldet.
pub fn logged_in_again() -> &'static str {
    logged_in_again_in(crate::language())
}

/// [`logged_in_again`] in a given language.
pub fn logged_in_again_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neu angemeldet.",
        Language::English => "Logged in again.",
    }
}

/// Angemeldet (Abo: {subscription}).
pub fn logged_in_subscription(subscription: impl std::fmt::Display) -> String {
    logged_in_subscription_in(crate::language(), subscription)
}

/// [`logged_in_subscription`] in a given language.
pub fn logged_in_subscription_in(language: Language, subscription: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Angemeldet (Abo: {subscription}).", subscription = subscription),
        Language::English => format!("Logged in (subscription: {subscription}).", subscription = subscription),
    }
}

/// Angemeldet über {provider}.
pub fn logged_in_via(provider: impl std::fmt::Display) -> String {
    logged_in_via_in(crate::language(), provider)
}

/// [`logged_in_via`] in a given language.
pub fn logged_in_via_in(language: Language, provider: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Angemeldet über {provider}.", provider = provider),
        Language::English => format!("Logged in via {provider}.", provider = provider),
    }
}

/// Anmeldung klappt — Posteingang und Postausgang.
pub fn login_works_both() -> &'static str {
    login_works_both_in(crate::language())
}

/// [`login_works_both`] in a given language.
pub fn login_works_both_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anmeldung klappt — Posteingang und Postausgang.",
        Language::English => "Login works — incoming and outgoing.",
    }
}

/// Anmeldung klappt.
pub fn login_works_desktop() -> &'static str {
    login_works_desktop_in(crate::language())
}

/// [`login_works_desktop`] in a given language.
pub fn login_works_desktop_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anmeldung klappt.",
        Language::English => "Login works.",
    }
}

/// Schrift gilt bis zum Beenden — speichern ging nicht: {error}
pub fn mail_font_not_saved(error: impl std::fmt::Display) -> String {
    mail_font_not_saved_in(crate::language(), error)
}

/// [`mail_font_not_saved`] in a given language.
pub fn mail_font_not_saved_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Schrift gilt bis zum Beenden — speichern ging nicht: {error}", error = error),
        Language::English => format!("Font applies until you quit — saving failed: {error}", error = error),
    }
}

/// Nachricht
///
/// Placeholder of the empty compose field.
pub fn message_placeholder() -> &'static str {
    message_placeholder_in(crate::language())
}

/// [`message_placeholder`] in a given language.
pub fn message_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nachricht",
        Language::English => "Message",
    }
}

/// Modell (z. B. sonnet oder opus)
pub fn model_example_field() -> &'static str {
    model_example_field_in(crate::language())
}

/// [`model_example_field`] in a given language.
pub fn model_example_field_in(language: Language) -> &'static str {
    match language {
        Language::German => "Modell (z. B. sonnet oder opus)",
        Language::English => "Model (e.g. sonnet or opus)",
    }
}

/// Mail
pub fn module_mail() -> &'static str {
    module_mail_in(crate::language())
}

/// [`module_mail`] in a given language.
pub fn module_mail_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mail",
        Language::English => "Mail",
    }
}

/// Aufgaben
pub fn module_tasks() -> &'static str {
    module_tasks_in(crate::language())
}

/// [`module_tasks`] in a given language.
pub fn module_tasks_in(language: Language) -> &'static str {
    match language {
        Language::German => "Aufgaben",
        Language::English => "Tasks",
    }
}

/// {month} {year}
///
/// Heading of the snooze calendar.
pub fn month_and_year(month: impl std::fmt::Display, year: u64) -> String {
    month_and_year_in(crate::language(), month, year)
}

/// [`month_and_year`] in a given language.
pub fn month_and_year_in(language: Language, month: impl std::fmt::Display, year: u64) -> String {
    match language {
        Language::German => format!("{month} {year}", month = month, year = year),
        Language::English => format!("{month} {year}", month = month, year = year),
    }
}

/// April
pub fn month_april() -> &'static str {
    month_april_in(crate::language())
}

/// [`month_april`] in a given language.
pub fn month_april_in(language: Language) -> &'static str {
    match language {
        Language::German => "April",
        Language::English => "April",
    }
}

/// August
pub fn month_august() -> &'static str {
    month_august_in(crate::language())
}

/// [`month_august`] in a given language.
pub fn month_august_in(language: Language) -> &'static str {
    match language {
        Language::German => "August",
        Language::English => "August",
    }
}

/// Dezember
pub fn month_december() -> &'static str {
    month_december_in(crate::language())
}

/// [`month_december`] in a given language.
pub fn month_december_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dezember",
        Language::English => "December",
    }
}

/// Februar
pub fn month_february() -> &'static str {
    month_february_in(crate::language())
}

/// [`month_february`] in a given language.
pub fn month_february_in(language: Language) -> &'static str {
    match language {
        Language::German => "Februar",
        Language::English => "February",
    }
}

/// Januar
pub fn month_january() -> &'static str {
    month_january_in(crate::language())
}

/// [`month_january`] in a given language.
pub fn month_january_in(language: Language) -> &'static str {
    match language {
        Language::German => "Januar",
        Language::English => "January",
    }
}

/// Juli
pub fn month_july() -> &'static str {
    month_july_in(crate::language())
}

/// [`month_july`] in a given language.
pub fn month_july_in(language: Language) -> &'static str {
    match language {
        Language::German => "Juli",
        Language::English => "July",
    }
}

/// Juni
pub fn month_june() -> &'static str {
    month_june_in(crate::language())
}

/// [`month_june`] in a given language.
pub fn month_june_in(language: Language) -> &'static str {
    match language {
        Language::German => "Juni",
        Language::English => "June",
    }
}

/// März
pub fn month_march() -> &'static str {
    month_march_in(crate::language())
}

/// [`month_march`] in a given language.
pub fn month_march_in(language: Language) -> &'static str {
    match language {
        Language::German => "März",
        Language::English => "March",
    }
}

/// Mai
pub fn month_may() -> &'static str {
    month_may_in(crate::language())
}

/// [`month_may`] in a given language.
pub fn month_may_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mai",
        Language::English => "May",
    }
}

/// November
pub fn month_november() -> &'static str {
    month_november_in(crate::language())
}

/// [`month_november`] in a given language.
pub fn month_november_in(language: Language) -> &'static str {
    match language {
        Language::German => "November",
        Language::English => "November",
    }
}

/// Oktober
pub fn month_october() -> &'static str {
    month_october_in(crate::language())
}

/// [`month_october`] in a given language.
pub fn month_october_in(language: Language) -> &'static str {
    match language {
        Language::German => "Oktober",
        Language::English => "October",
    }
}

/// September
pub fn month_september() -> &'static str {
    month_september_in(crate::language())
}

/// [`month_september`] in a given language.
pub fn month_september_in(language: Language) -> &'static str {
    match language {
        Language::German => "September",
        Language::English => "September",
    }
}

/// Mehr Formate: Überschrift, Größe, Farbe, Ausrichtung …
pub fn more_formats() -> &'static str {
    more_formats_in(crate::language())
}

/// [`more_formats`] in a given language.
pub fn more_formats_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mehr Formate: Überschrift, Größe, Farbe, Ausrichtung …",
        Language::English => "More formats: heading, size, colour, alignment …",
    }
}

/// Als Spam verschieben
pub fn move_to_spam() -> &'static str {
    move_to_spam_in(crate::language())
}

/// [`move_to_spam`] in a given language.
pub fn move_to_spam_in(language: Language) -> &'static str {
    match language {
        Language::German => "Als Spam verschieben",
        Language::English => "Move to spam",
    }
}

/// In den Papierkorb
pub fn move_to_trash() -> &'static str {
    move_to_trash_in(crate::language())
}

/// [`move_to_trash`] in a given language.
pub fn move_to_trash_in(language: Language) -> &'static str {
    match language {
        Language::German => "In den Papierkorb",
        Language::English => "Move to trash",
    }
}

/// Verschoben nach „{name}“ / {count} verschoben nach „{name}“
pub fn moved_to_folder(count: u64, name: impl std::fmt::Display) -> String {
    moved_to_folder_in(crate::language(), count, name)
}

/// [`moved_to_folder`] in a given language.
pub fn moved_to_folder_in(language: Language, count: u64, name: impl std::fmt::Display) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("Verschoben nach „{name}“", name = name),
        (Language::German, false) => format!("{count} verschoben nach „{name}“", count = count, name = name),
        (Language::English, true) => format!("Moved to “{name}”", name = name),
        (Language::English, false) => format!("{count} moved to “{name}”", count = count, name = name),
    }
}

/// {count} verschoben in {folders} Ordner / {count} verschoben in {folders} Ordner
///
/// Undo bar after “accept all”: several conversations, always at least two folders.
pub fn moved_to_folders(count: u64, folders: u64) -> String {
    moved_to_folders_in(crate::language(), count, folders)
}

/// [`moved_to_folders`] in a given language.
pub fn moved_to_folders_in(language: Language, count: u64, folders: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("{count} verschoben in {folders} Ordner", count = count, folders = folders),
        (Language::German, false) => format!("{count} verschoben in {folders} Ordner", count = count, folders = folders),
        (Language::English, true) => format!("{count} moved to {folders} folders", count = count, folders = folders),
        (Language::English, false) => format!("{count} moved to {folders} folders", count = count, folders = folders),
    }
}

/// Ohne Adresse geht es nicht.
pub fn needs_address() -> &'static str {
    needs_address_in(crate::language())
}

/// [`needs_address`] in a given language.
pub fn needs_address_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ohne Adresse geht es nicht.",
        Language::English => "An address is required.",
    }
}

/// Neue E-Mail
pub fn new_email() -> &'static str {
    new_email_in(crate::language())
}

/// [`new_email`] in a given language.
pub fn new_email_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neue E-Mail",
        Language::English => "New email",
    }
}

/// Wenn das Fenster nicht vorn ist: Absender und Betreff neuer Mails im Eingang.
pub fn new_mail_notification_hint() -> &'static str {
    new_mail_notification_hint_in(crate::language())
}

/// [`new_mail_notification_hint`] in a given language.
pub fn new_mail_notification_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wenn das Fenster nicht vorn ist: Absender und Betreff neuer Mails im Eingang.",
        Language::English => "When the window is not in front: sender and subject of new mails in the inbox.",
    }
}

/// Neues Passwort (leer = unverändert)
pub fn new_password_field() -> &'static str {
    new_password_field_in(crate::language())
}

/// [`new_password_field`] in a given language.
pub fn new_password_field_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neues Passwort (leer = unverändert)",
        Language::English => "New password (empty = unchanged)",
    }
}

/// die neuesten {count}
///
/// When the search shows only its limit of hits.
pub fn newest_hits(count: u64) -> String {
    newest_hits_in(crate::language(), count)
}

/// [`newest_hits`] in a given language.
pub fn newest_hits_in(language: Language, count: u64) -> String {
    match language {
        Language::German => format!("die neuesten {count}", count = count),
        Language::English => format!("the newest {count}", count = count),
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

/// Noch kein Absender. In einer Mail mit externen Bildern: „Immer von … laden“.
pub fn no_approved_sender_yet() -> &'static str {
    no_approved_sender_yet_in(crate::language())
}

/// [`no_approved_sender_yet`] in a given language.
pub fn no_approved_sender_yet_in(language: Language) -> &'static str {
    match language {
        Language::German => "Noch kein Absender. In einer Mail mit externen Bildern: „Immer von … laden“.",
        Language::English => "No sender yet. In a mail with external images: “Always load from …”.",
    }
}

/// Kein Browser offen? Adresse kopieren
pub fn no_browser_copy_address() -> &'static str {
    no_browser_copy_address_in(crate::language())
}

/// [`no_browser_copy_address`] in a given language.
pub fn no_browser_copy_address_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kein Browser offen? Adresse kopieren",
        Language::English => "No browser open? Copy address",
    }
}

/// Kein Gespräch ausgewählt
pub fn no_conversation_selected() -> &'static str {
    no_conversation_selected_in(crate::language())
}

/// [`no_conversation_selected`] in a given language.
pub fn no_conversation_selected_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kein Gespräch ausgewählt",
        Language::English => "No conversation selected",
    }
}

/// Keine markierten Mails in {folder}.
pub fn no_flagged_mails_in(folder: impl std::fmt::Display) -> String {
    no_flagged_mails_in_in(crate::language(), folder)
}

/// [`no_flagged_mails_in`] in a given language.
pub fn no_flagged_mails_in_in(language: Language, folder: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Keine markierten Mails in {folder}.", folder = folder),
        Language::English => format!("No flagged mails in {folder}.", folder = folder),
    }
}

/// Kein Ordner gewählt.
pub fn no_folder_chosen() -> &'static str {
    no_folder_chosen_in(crate::language())
}

/// [`no_folder_chosen`] in a given language.
pub fn no_folder_chosen_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kein Ordner gewählt.",
        Language::English => "No folder chosen.",
    }
}

/// keine Treffer
pub fn no_hits() -> &'static str {
    no_hits_in(crate::language())
}

/// [`no_hits`] in a given language.
pub fn no_hits_in(language: Language) -> &'static str {
    match language {
        Language::German => "keine Treffer",
        Language::English => "no hits",
    }
}

/// Keine Treffer in den Mails, die hier liegen.
pub fn no_hits_here() -> &'static str {
    no_hits_here_in(crate::language())
}

/// [`no_hits_here`] in a given language.
pub fn no_hits_here_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine Treffer in den Mails, die hier liegen.",
        Language::English => "No hits in the mails stored here.",
    }
}

/// Keine Treffer, auch nicht auf dem Server.
pub fn no_hits_on_server_either() -> &'static str {
    no_hits_on_server_either_in(crate::language())
}

/// [`no_hits_on_server_either`] in a given language.
pub fn no_hits_on_server_either_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine Treffer, auch nicht auf dem Server.",
        Language::English => "No hits, not on the server either.",
    }
}

/// Ohne Verschlüsselung meldet sich RustyMail nirgends an.
pub fn no_login_without_encryption() -> &'static str {
    no_login_without_encryption_in(crate::language())
}

/// [`no_login_without_encryption`] in a given language.
pub fn no_login_without_encryption_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ohne Verschlüsselung meldet sich RustyMail nirgends an.",
        Language::English => "RustyMail never logs in without encryption.",
    }
}

/// Nicht mehr in diesem Ordner
pub fn no_longer_in_folder() -> &'static str {
    no_longer_in_folder_in(crate::language())
}

/// [`no_longer_in_folder`] in a given language.
pub fn no_longer_in_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nicht mehr in diesem Ordner",
        Language::English => "No longer in this folder",
    }
}

/// Keine Mails mit Anhang in {folder}.
pub fn no_mails_with_attachment_in(folder: impl std::fmt::Display) -> String {
    no_mails_with_attachment_in_in(crate::language(), folder)
}

/// [`no_mails_with_attachment_in`] in a given language.
pub fn no_mails_with_attachment_in_in(language: Language, folder: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Keine Mails mit Anhang in {folder}.", folder = folder),
        Language::English => format!("No mails with attachments in {folder}.", folder = folder),
    }
}

/// Keine Nachrichten in diesem Gespräch.
pub fn no_messages_in_thread() -> &'static str {
    no_messages_in_thread_in(crate::language())
}

/// [`no_messages_in_thread`] in a given language.
pub fn no_messages_in_thread_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine Nachrichten in diesem Gespräch.",
        Language::English => "No messages in this conversation.",
    }
}

/// Noch keine Modelle abgerufen.
pub fn no_models_fetched_yet() -> &'static str {
    no_models_fetched_yet_in(crate::language())
}

/// [`no_models_fetched_yet`] in a given language.
pub fn no_models_fetched_yet_in(language: Language) -> &'static str {
    match language {
        Language::German => "Noch keine Modelle abgerufen.",
        Language::English => "No models fetched yet.",
    }
}

/// Keine tokio-Laufzeit: {error}
pub fn no_tokio_runtime(error: impl std::fmt::Display) -> String {
    no_tokio_runtime_in(crate::language(), error)
}

/// [`no_tokio_runtime`] in a given language.
pub fn no_tokio_runtime_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Keine tokio-Laufzeit: {error}", error = error),
        Language::English => format!("No tokio runtime: {error}", error = error),
    }
}

/// Hier gibt es keinen Papierkorb.
pub fn no_trash_here() -> &'static str {
    no_trash_here_in(crate::language())
}

/// [`no_trash_here`] in a given language.
pub fn no_trash_here_in(language: Language) -> &'static str {
    match language {
        Language::German => "Hier gibt es keinen Papierkorb.",
        Language::English => "There is no trash here.",
    }
}

/// Keine ungelesenen Mails in {folder}.
pub fn no_unread_mails_in(folder: impl std::fmt::Display) -> String {
    no_unread_mails_in_in(crate::language(), folder)
}

/// [`no_unread_mails_in`] in a given language.
pub fn no_unread_mails_in_in(language: Language, folder: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Keine ungelesenen Mails in {folder}.", folder = folder),
        Language::English => format!("No unread mails in {folder}.", folder = folder),
    }
}

/// „{text}“ ist kein Port
pub fn not_a_port(text: impl std::fmt::Display) -> String {
    not_a_port_in(crate::language(), text)
}

/// [`not_a_port`] in a given language.
pub fn not_a_port_in(language: Language, text: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{text}“ ist kein Port", text = text),
        Language::English => format!("“{text}” is not a port", text = text),
    }
}

/// „{text}“ ist kein SMTP-Port
pub fn not_an_smtp_port(text: impl std::fmt::Display) -> String {
    not_an_smtp_port_in(crate::language(), text)
}

/// [`not_an_smtp_port`] in a given language.
pub fn not_an_smtp_port_in(language: Language, text: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{text}“ ist kein SMTP-Port", text = text),
        Language::English => format!("“{text}” is not an SMTP port", text = text),
    }
}

/// Noch nicht geprüft.
pub fn not_checked_yet_sentence() -> &'static str {
    not_checked_yet_sentence_in(crate::language())
}

/// [`not_checked_yet_sentence`] in a given language.
pub fn not_checked_yet_sentence_in(language: Language) -> &'static str {
    match language {
        Language::German => "Noch nicht geprüft.",
        Language::English => "Not checked yet.",
    }
}

/// Für dieses Konto nicht eingeschaltet
pub fn not_enabled_for_account() -> &'static str {
    not_enabled_for_account_in(crate::language())
}

/// [`not_enabled_for_account`] in a given language.
pub fn not_enabled_for_account_in(language: Language) -> &'static str {
    match language {
        Language::German => "Für dieses Konto nicht eingeschaltet",
        Language::English => "Not switched on for this account",
    }
}

/// Benachrichtigungen gelten bis zum Beenden — speichern ging nicht: {error}
pub fn notifications_not_saved(error: impl std::fmt::Display) -> String {
    notifications_not_saved_in(crate::language(), error)
}

/// [`notifications_not_saved`] in a given language.
pub fn notifications_not_saved_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Benachrichtigungen gelten bis zum Beenden — speichern ging nicht: {error}", error = error),
        Language::English => format!("Notifications apply until you quit — saving failed: {error}", error = error),
    }
}

/// Bei neuer Post benachrichtigen
pub fn notify_on_new_mail() -> &'static str {
    notify_on_new_mail_in(crate::language())
}

/// [`notify_on_new_mail`] in a given language.
pub fn notify_on_new_mail_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bei neuer Post benachrichtigen",
        Language::English => "Notify on new mail",
    }
}

/// Offline. Ältere Mails fehlen noch.
pub fn offline_older_missing() -> &'static str {
    offline_older_missing_in(crate::language())
}

/// [`offline_older_missing`] in a given language.
pub fn offline_older_missing_in(language: Language) -> &'static str {
    match language {
        Language::German => "Offline. Ältere Mails fehlen noch.",
        Language::English => "Offline. Older mails are still missing.",
    }
}

/// Dieses Ollama hat keine Modelle. RustyMail lädt keine herunter; das geht mit „ollama pull“ auf dem Rechner, auf dem Ollama läuft.
pub fn ollama_has_no_models_desktop() -> &'static str {
    ollama_has_no_models_desktop_in(crate::language())
}

/// [`ollama_has_no_models_desktop`] in a given language.
pub fn ollama_has_no_models_desktop_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dieses Ollama hat keine Modelle. RustyMail lädt keine herunter; das geht mit „ollama pull“ auf dem Rechner, auf dem Ollama läuft.",
        Language::English => "This Ollama has no models. RustyMail downloads none; that works with “ollama pull” on the computer Ollama runs on.",
    }
}

/// Ein Ollama, das schon läuft — auf diesem Rechner oder einem anderen im Netz oder VPN. RustyMail startet und installiert nichts.
pub fn ollama_hint() -> &'static str {
    ollama_hint_in(crate::language())
}

/// [`ollama_hint`] in a given language.
pub fn ollama_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ein Ollama, das schon läuft — auf diesem Rechner oder einem anderen im Netz oder VPN. RustyMail startet und installiert nichts.",
        Language::English => "An Ollama that is already running — on this computer or another one in the network or VPN. RustyMail starts and installs nothing.",
    }
}

/// oder Enter
pub fn or_enter() -> &'static str {
    or_enter_in(crate::language())
}

/// [`or_enter`] in a given language.
pub fn or_enter_in(language: Language) -> &'static str {
    match language {
        Language::German => "oder Enter",
        Language::English => "or Enter",
    }
}

/// Oder ein anderes Postfach mit Server und Passwort:
pub fn or_other_mailbox() -> &'static str {
    or_other_mailbox_in(crate::language())
}

/// [`or_other_mailbox`] in a given language.
pub fn or_other_mailbox_in(language: Language) -> &'static str {
    match language {
        Language::German => "Oder ein anderes Postfach mit Server und Passwort:",
        Language::English => "Or another mailbox with server and password:",
    }
}

/// Reihenfolge im Gespräch
pub fn order_in_conversation() -> &'static str {
    order_in_conversation_in(crate::language())
}

/// [`order_in_conversation`] in a given language.
pub fn order_in_conversation_in(language: Language) -> &'static str {
    match language {
        Language::German => "Reihenfolge im Gespräch",
        Language::English => "Order in a conversation",
    }
}

/// Wo die neueste Nachricht steht: unten, wie in einem Chat, oder oben.
pub fn order_in_conversation_hint() -> &'static str {
    order_in_conversation_hint_in(crate::language())
}

/// [`order_in_conversation_hint`] in a given language.
pub fn order_in_conversation_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wo die neueste Nachricht steht: unten, wie in einem Chat, oder oben.",
        Language::English => "Where the newest message stands: at the bottom, like in a chat, or at the top.",
    }
}

/// Anderer Ordner
pub fn other_folder() -> &'static str {
    other_folder_in(crate::language())
}

/// [`other_folder`] in a given language.
pub fn other_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anderer Ordner",
        Language::English => "Other folder",
    }
}

/// Ausrücken (Umschalt+Tab)
pub fn outdent_with_key() -> &'static str {
    outdent_with_key_in(crate::language())
}

/// [`outdent_with_key`] in a given language.
pub fn outdent_with_key_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ausrücken (Umschalt+Tab)",
        Language::English => "Outdent (Shift+Tab)",
    }
}

/// Eigener Pfad zu claude
pub fn own_claude_path() -> &'static str {
    own_claude_path_in(crate::language())
}

/// [`own_claude_path`] in a given language.
pub fn own_claude_path_in(language: Language) -> &'static str {
    match language {
        Language::German => "Eigener Pfad zu claude",
        Language::English => "Own path to claude",
    }
}

/// Spaltenbreite gilt bis zum Beenden — speichern ging nicht: {error}
pub fn pane_widths_not_saved(error: impl std::fmt::Display) -> String {
    pane_widths_not_saved_in(crate::language(), error)
}

/// [`pane_widths_not_saved`] in a given language.
pub fn pane_widths_not_saved_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Spaltenbreite gilt bis zum Beenden — speichern ging nicht: {error}", error = error),
        Language::English => format!("Column width applies until you quit — saving failed: {error}", error = error),
    }
}

/// Absatz
pub fn paragraph() -> &'static str {
    paragraph_in(crate::language())
}

/// [`paragraph`] in a given language.
pub fn paragraph_in(language: Language) -> &'static str {
    match language {
        Language::German => "Absatz",
        Language::English => "Paragraph",
    }
}

/// Absatzart
pub fn paragraph_kind() -> &'static str {
    paragraph_kind_in(crate::language())
}

/// [`paragraph_kind`] in a given language.
pub fn paragraph_kind_in(language: Language) -> &'static str {
    match language {
        Language::German => "Absatzart",
        Language::English => "Paragraph style",
    }
}

/// Größe des Absatzes
pub fn paragraph_size() -> &'static str {
    paragraph_size_in(crate::language())
}

/// [`paragraph_size`] in a given language.
pub fn paragraph_size_in(language: Language) -> &'static str {
    match language {
        Language::German => "Größe des Absatzes",
        Language::English => "Paragraph size",
    }
}

/// {done} von {total} {rest}
///
/// 2 von 3 archiviert: {rest} is the notice without its leading number.
pub fn partial_count(done: u64, total: u64, rest: impl std::fmt::Display) -> String {
    partial_count_in(crate::language(), done, total, rest)
}

/// [`partial_count`] in a given language.
pub fn partial_count_in(language: Language, done: u64, total: u64, rest: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{done} von {total} {rest}", done = done, total = total, rest = rest),
        Language::English => format!("{done} of {total} {rest}", done = done, total = total, rest = rest),
    }
}

/// {text} ({done} von {total})
pub fn partial_count_after(text: impl std::fmt::Display, done: u64, total: u64) -> String {
    partial_count_after_in(crate::language(), text, done, total)
}

/// [`partial_count_after`] in a given language.
pub fn partial_count_after_in(language: Language, text: impl std::fmt::Display, done: u64, total: u64) -> String {
    match language {
        Language::German => format!("{text} ({done} von {total})", text = text, done = done, total = total),
        Language::English => format!("{text} ({done} of {total})", text = text, done = done, total = total),
    }
}

/// Bild.{extension}
///
/// File name of an image pasted into a mail.
pub fn pasted_image_name(extension: impl std::fmt::Display) -> String {
    pasted_image_name_in(crate::language(), extension)
}

/// [`pasted_image_name`] in a given language.
pub fn pasted_image_name_in(language: Language, extension: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Bild.{extension}", extension = extension),
        Language::English => format!("Image.{extension}", extension = extension),
    }
}

/// Erst ein Gespräch wählen.
pub fn pick_conversation_first() -> &'static str {
    pick_conversation_first_in(crate::language())
}

/// [`pick_conversation_first`] in a given language.
pub fn pick_conversation_first_in(language: Language) -> &'static str {
    match language {
        Language::German => "Erst ein Gespräch wählen.",
        Language::English => "Pick a conversation first.",
    }
}

/// Tag wählen
pub fn pick_day() -> &'static str {
    pick_day_in(crate::language())
}

/// [`pick_day`] in a given language.
pub fn pick_day_in(language: Language) -> &'static str {
    match language {
        Language::German => "Tag wählen",
        Language::English => "Pick a day",
    }
}

/// Erst ein Postfach wählen.
pub fn pick_mailbox_first() -> &'static str {
    pick_mailbox_first_in(crate::language())
}

/// [`pick_mailbox_first`] in a given language.
pub fn pick_mailbox_first_in(language: Language) -> &'static str {
    match language {
        Language::German => "Erst ein Postfach wählen.",
        Language::English => "Pick a mailbox first.",
    }
}

/// Ohne Formatierung — die Mail geht als reiner Text
pub fn plain_text_tooltip() -> &'static str {
    plain_text_tooltip_in(crate::language())
}

/// [`plain_text_tooltip`] in a given language.
pub fn plain_text_tooltip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ohne Formatierung — die Mail geht als reiner Text",
        Language::English => "Without formatting — the mail goes as plain text",
    }
}

/// Port (leer = {port})
pub fn port_empty_means(port: impl std::fmt::Display) -> String {
    port_empty_means_in(crate::language(), port)
}

/// [`port_empty_means`] in a given language.
pub fn port_empty_means_in(language: Language, port: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Port (leer = {port})", port = port),
        Language::English => format!("Port (empty = {port})", port = port),
    }
}

/// Übernommen, wie es war (Tabelle oder Layout). Bleibt beim Senden unverändert; markieren und löschen nimmt es heraus.
pub fn preserved_block_tooltip() -> &'static str {
    preserved_block_tooltip_in(crate::language())
}

/// [`preserved_block_tooltip`] in a given language.
pub fn preserved_block_tooltip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Übernommen, wie es war (Tabelle oder Layout). Bleibt beim Senden unverändert; markieren und löschen nimmt es heraus.",
        Language::English => "Taken over as it was (table or layout). Stays unchanged when sent; selecting and deleting takes it out.",
    }
}

/// Rechtschreibung, Grammatik und Zeichensetzung prüfen: die Markierung oder deinen ganzen Text
pub fn proofread_tooltip() -> &'static str {
    proofread_tooltip_in(crate::language())
}

/// [`proofread_tooltip`] in a given language.
pub fn proofread_tooltip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Rechtschreibung, Grammatik und Zeichensetzung prüfen: die Markierung oder deinen ganzen Text",
        Language::English => "Check spelling, grammar and punctuation: the selection or your whole text",
    }
}

/// Server und Zugang legt der Anbieter fest; ein Passwort gibt es für dieses Konto nicht.
pub fn provider_sets_server() -> &'static str {
    provider_sets_server_in(crate::language())
}

/// [`provider_sets_server`] in a given language.
pub fn provider_sets_server_in(language: Language) -> &'static str {
    match language {
        Language::German => "Server und Zugang legt der Anbieter fest; ein Passwort gibt es für dieses Konto nicht.",
        Language::English => "The provider sets server and access; there is no password for this account.",
    }
}

/// In den Papierkorb gelegt / {count} in den Papierkorb gelegt
pub fn put_in_trash(count: u64) -> String {
    put_in_trash_in(crate::language(), count)
}

/// [`put_in_trash`] in a given language.
pub fn put_in_trash_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => "In den Papierkorb gelegt".to_owned(),
        (Language::German, false) => format!("{count} in den Papierkorb gelegt", count = count),
        (Language::English, true) => "Moved to the trash".to_owned(),
        (Language::English, false) => format!("{count} moved to the trash", count = count),
    }
}

/// RustyMail beenden
///
/// macOS app menu.
pub fn quit_rustymail() -> &'static str {
    quit_rustymail_in(crate::language())
}

/// [`quit_rustymail`] in a given language.
pub fn quit_rustymail_in(language: Language) -> &'static str {
    match language {
        Language::German => "RustyMail beenden",
        Language::English => "Quit RustyMail",
    }
}

/// 1 zitierte Nachricht ausgeblendet — sie steht oben im Gespräch / {count} zitierte Nachrichten ausgeblendet — alle stehen oben im Gespräch
pub fn quoted_hidden_above(count: u64) -> String {
    quoted_hidden_above_in(crate::language(), count)
}

/// [`quoted_hidden_above`] in a given language.
pub fn quoted_hidden_above_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => "1 zitierte Nachricht ausgeblendet — sie steht oben im Gespräch".to_owned(),
        (Language::German, false) => format!("{count} zitierte Nachrichten ausgeblendet — alle stehen oben im Gespräch", count = count),
        (Language::English, true) => "1 quoted message hidden — it is further up in the conversation".to_owned(),
        (Language::English, false) => format!("{count} quoted messages hidden — all are further up in the conversation", count = count),
    }
}

/// Wirklich entfernen?
pub fn really_remove() -> &'static str {
    really_remove_in(crate::language())
}

/// [`really_remove`] in a given language.
pub fn really_remove_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wirklich entfernen?",
        Language::English => "Really remove?",
    }
}

/// Empfänger, durch Komma getrennt
pub fn recipients_placeholder() -> &'static str {
    recipients_placeholder_in(crate::language())
}

/// [`recipients_placeholder`] in a given language.
pub fn recipients_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Empfänger, durch Komma getrennt",
        Language::English => "Recipients, separated by commas",
    }
}

/// Wiederholen ({shortcut})
pub fn redo_with_shortcut(shortcut: impl std::fmt::Display) -> String {
    redo_with_shortcut_in(crate::language(), shortcut)
}

/// [`redo_with_shortcut`] in a given language.
pub fn redo_with_shortcut_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Wiederholen ({shortcut})", shortcut = shortcut),
        Language::English => format!("Redo ({shortcut})", shortcut = shortcut),
    }
}

/// Bilder aus dem Netz lädt RustyMail nur von diesen Absendern ohne Nachfrage.
pub fn remote_images_hint() -> &'static str {
    remote_images_hint_in(crate::language())
}

/// [`remote_images_hint`] in a given language.
pub fn remote_images_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bilder aus dem Netz lädt RustyMail nur von diesen Absendern ohne Nachfrage.",
        Language::English => "RustyMail loads images from the web without asking only from these senders.",
    }
}

/// Konto entfernen …
pub fn remove_account_ellipsis() -> &'static str {
    remove_account_ellipsis_in(crate::language())
}

/// [`remove_account_ellipsis`] in a given language.
pub fn remove_account_ellipsis_in(language: Language) -> &'static str {
    match language {
        Language::German => "Konto entfernen …",
        Language::English => "Remove account …",
    }
}

/// Löscht die Kopie auf diesem Rechner und das gespeicherte Passwort. Das Postfach auf dem Server bleibt, wie es ist.
pub fn remove_account_explanation() -> &'static str {
    remove_account_explanation_in(crate::language())
}

/// [`remove_account_explanation`] in a given language.
pub fn remove_account_explanation_in(language: Language) -> &'static str {
    match language {
        Language::German => "Löscht die Kopie auf diesem Rechner und das gespeicherte Passwort. Das Postfach auf dem Server bleibt, wie es ist.",
        Language::English => "Deletes the copy on this computer and the stored password. The mailbox on the server stays as it is.",
    }
}

/// Anders formulieren: die Markierung oder deinen ganzen Text
pub fn rephrase_tooltip() -> &'static str {
    rephrase_tooltip_in(crate::language())
}

/// [`rephrase_tooltip`] in a given language.
pub fn rephrase_tooltip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anders formulieren: die Markierung oder deinen ganzen Text",
        Language::English => "Put into other words: the selection or your whole text",
    }
}

/// Ergänzung zu deiner Nachricht
///
/// The same heading when the open message is one's own.
pub fn reply_suggestion_own() -> &'static str {
    reply_suggestion_own_in(crate::language())
}

/// [`reply_suggestion_own`] in a given language.
pub fn reply_suggestion_own_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ergänzung zu deiner Nachricht",
        Language::English => "Addition to your message",
    }
}

/// Antwortvorschlag an {name}
///
/// Heading of the card, naming whose message is answered.
pub fn reply_suggestion_to(name: impl std::fmt::Display) -> String {
    reply_suggestion_to_in(crate::language(), name)
}

/// [`reply_suggestion_to`] in a given language.
pub fn reply_suggestion_to_in(language: Language, name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Antwortvorschlag an {name}", name = name),
        Language::English => format!("Reply suggestion to {name}", name = name),
    }
}

/// Fortsetzen
pub fn resume() -> &'static str {
    resume_in(crate::language())
}

/// [`resume`] in a given language.
pub fn resume_in(language: Language) -> &'static str {
    match language {
        Language::German => "Fortsetzen",
        Language::English => "Resume",
    }
}

/// Signatur speichern
pub fn save_signature() -> &'static str {
    save_signature_in(crate::language())
}

/// [`save_signature`] in a given language.
pub fn save_signature_in(language: Language) -> &'static str {
    match language {
        Language::German => "Signatur speichern",
        Language::English => "Save signature",
    }
}

/// In Downloads speichern
pub fn save_to_downloads() -> &'static str {
    save_to_downloads_in(crate::language())
}

/// [`save_to_downloads`] in a given language.
pub fn save_to_downloads_in(language: Language) -> &'static str {
    match language {
        Language::German => "In Downloads speichern",
        Language::English => "Save to Downloads",
    }
}

/// Gespeichert: {path}
pub fn saved_at_path(path: impl std::fmt::Display) -> String {
    saved_at_path_in(crate::language(), path)
}

/// [`saved_at_path`] in a given language.
pub fn saved_at_path_in(language: Language, path: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Gespeichert: {path}", path = path),
        Language::English => format!("Saved: {path}", path = path),
    }
}

/// Gespeichert · {time}
pub fn saved_at_time(time: impl std::fmt::Display) -> String {
    saved_at_time_in(crate::language(), time)
}

/// [`saved_at_time`] in a given language.
pub fn saved_at_time_in(language: Language, time: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Gespeichert · {time}", time = time),
        Language::English => format!("Saved · {time}", time = time),
    }
}

/// Gespeichert.
pub fn saved_sentence_short() -> &'static str {
    saved_sentence_short_in(crate::language())
}

/// [`saved_sentence_short`] in a given language.
pub fn saved_sentence_short_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gespeichert.",
        Language::English => "Saved.",
    }
}

/// Gespeichert wird, sobald ein Modell gewählt ist. Bis dahin gilt die bisherige Quelle.
pub fn saved_when_model_chosen() -> &'static str {
    saved_when_model_chosen_in(crate::language())
}

/// [`saved_when_model_chosen`] in a given language.
pub fn saved_when_model_chosen_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gespeichert wird, sobald ein Modell gewählt ist. Bis dahin gilt die bisherige Quelle.",
        Language::English => "It is saved as soon as a model is chosen. Until then the previous source applies.",
    }
}

/// Schrift suchen
pub fn search_font() -> &'static str {
    search_font_in(crate::language())
}

/// [`search_font`] in a given language.
pub fn search_font_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schrift suchen",
        Language::English => "Search font",
    }
}

/// Suchen  ({shortcut} oder /)
pub fn search_placeholder(shortcut: impl std::fmt::Display) -> String {
    search_placeholder_in(crate::language(), shortcut)
}

/// [`search_placeholder`] in a given language.
pub fn search_placeholder_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Suchen  ({shortcut} oder /)", shortcut = shortcut),
        Language::English => format!("Search  ({shortcut} or /)", shortcut = shortcut),
    }
}

/// Auch auf dem Server gesucht — nicht in {folders}.
pub fn searched_on_server_except_desktop(folders: impl std::fmt::Display) -> String {
    searched_on_server_except_desktop_in(crate::language(), folders)
}

/// [`searched_on_server_except_desktop`] in a given language.
pub fn searched_on_server_except_desktop_in(language: Language, folders: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Auch auf dem Server gesucht — nicht in {folders}.", folders = folders),
        Language::English => format!("Searched on the server too — not in {folders}.", folders = folders),
    }
}

/// Suche claude …
pub fn searching_claude() -> &'static str {
    searching_claude_in(crate::language())
}

/// [`searching_claude`] in a given language.
pub fn searching_claude_in(language: Language) -> &'static str {
    match language {
        Language::German => "Suche claude …",
        Language::English => "Searching for claude …",
    }
}

/// Bitte auswählen
pub fn select_placeholder() -> &'static str {
    select_placeholder_in(crate::language())
}

/// [`select_placeholder`] in a given language.
pub fn select_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bitte auswählen",
        Language::English => "Please select",
    }
}

/// Die Signatur des Kontos mitsenden
pub fn send_with_account_signature() -> &'static str {
    send_with_account_signature_in(crate::language())
}

/// [`send_with_account_signature`] in a given language.
pub fn send_with_account_signature_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Signatur des Kontos mitsenden",
        Language::English => "Send the account's signature along",
    }
}

/// Senden ({shortcut})
pub fn send_with_shortcut(shortcut: impl std::fmt::Display) -> String {
    send_with_shortcut_in(crate::language(), shortcut)
}

/// [`send_with_shortcut`] in a given language.
pub fn send_with_shortcut_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Senden ({shortcut})", shortcut = shortcut),
        Language::English => format!("Send ({shortcut})", shortcut = shortcut),
    }
}

/// Diese Mail ohne Signatur senden
pub fn send_without_signature() -> &'static str {
    send_without_signature_in(crate::language())
}

/// [`send_without_signature`] in a given language.
pub fn send_without_signature_in(language: Language) -> &'static str {
    match language {
        Language::German => "Diese Mail ohne Signatur senden",
        Language::English => "Send this mail without signature",
    }
}

/// Absender
pub fn sender_group() -> &'static str {
    sender_group_in(crate::language())
}

/// [`sender_group`] in a given language.
pub fn sender_group_in(language: Language) -> &'static str {
    match language {
        Language::German => "Absender",
        Language::English => "Sender",
    }
}

/// So erscheinst du bei den Empfängern.
pub fn sender_group_hint() -> &'static str {
    sender_group_hint_in(crate::language())
}

/// [`sender_group_hint`] in a given language.
pub fn sender_group_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "So erscheinst du bei den Empfängern.",
        Language::English => "This is how recipients see you.",
    }
}

/// Absendername (steht im „Von“)
pub fn sender_name_field() -> &'static str {
    sender_name_field_in(crate::language())
}

/// [`sender_name_field`] in a given language.
pub fn sender_name_field_in(language: Language) -> &'static str {
    match language {
        Language::German => "Absendername (steht im „Von“)",
        Language::English => "Sender name (stands in “From”)",
    }
}

/// Absender nicht bestätigt, Bilder bleiben aus — die Mail nennt {sender}, aber dein Mailserver konnte das nicht bestätigen.
pub fn sender_unconfirmed_images_off(sender: impl std::fmt::Display) -> String {
    sender_unconfirmed_images_off_in(crate::language(), sender)
}

/// [`sender_unconfirmed_images_off`] in a given language.
pub fn sender_unconfirmed_images_off_in(language: Language, sender: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Absender nicht bestätigt, Bilder bleiben aus — die Mail nennt {sender}, aber dein Mailserver konnte das nicht bestätigen.", sender = sender),
        Language::English => format!("Sender not confirmed, images stay off — the mail names {sender}, but your mail server could not confirm that.", sender = sender),
    }
}

/// sendet…
pub fn sending_ellipsis() -> &'static str {
    sending_ellipsis_in(crate::language())
}

/// [`sending_ellipsis`] in a given language.
pub fn sending_ellipsis_in(language: Language) -> &'static str {
    match language {
        Language::German => "sendet…",
        Language::English => "sending…",
    }
}

/// Ob die Mail rausging, ist unklar — in „Gesendet“ nicht gefunden. Beim Senden am {when} brach die App ab.
pub fn sending_unclear(when: impl std::fmt::Display) -> String {
    sending_unclear_in(crate::language(), when)
}

/// [`sending_unclear`] in a given language.
pub fn sending_unclear_in(language: Language, when: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Ob die Mail rausging, ist unklar — in „Gesendet“ nicht gefunden. Beim Senden am {when} brach die App ab.", when = when),
        Language::English => format!("Whether the mail went out is unclear — not found in “Sent”. The app broke off while sending on {when}.", when = when),
    }
}

/// Server und Anmeldung
pub fn server_and_login() -> &'static str {
    server_and_login_in(crate::language())
}

/// [`server_and_login`] in a given language.
pub fn server_and_login_in(language: Language) -> &'static str {
    match language {
        Language::German => "Server und Anmeldung",
        Language::English => "Server and login",
    }
}

/// Suche auf dem Server: {error}
pub fn server_search_failed(error: impl std::fmt::Display) -> String {
    server_search_failed_in(crate::language(), error)
}

/// [`server_search_failed`] in a given language.
pub fn server_search_failed_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Suche auf dem Server: {error}", error = error),
        Language::English => format!("Search on the server: {error}", error = error),
    }
}

/// Sitzungsadresse (leer = https://Server)
pub fn session_address_field() -> &'static str {
    session_address_field_in(crate::language())
}

/// [`session_address_field`] in a given language.
pub fn session_address_field_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sitzungsadresse (leer = https://Server)",
        Language::English => "Session address (empty = https://server)",
    }
}

/// Ein Postfach auf diesem Gerät einrichten.
pub fn set_up_mailbox_here() -> &'static str {
    set_up_mailbox_here_in(crate::language())
}

/// [`set_up_mailbox_here`] in a given language.
pub fn set_up_mailbox_here_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ein Postfach auf diesem Gerät einrichten.",
        Language::English => "Set up a mailbox on this device.",
    }
}

/// Allgemein
pub fn settings_general() -> &'static str {
    settings_general_in(crate::language())
}

/// [`settings_general`] in a given language.
pub fn settings_general_in(language: Language) -> &'static str {
    match language {
        Language::German => "Allgemein",
        Language::English => "General",
    }
}

/// {shortcut} sendet
pub fn shortcut_sends(shortcut: impl std::fmt::Display) -> String {
    shortcut_sends_in(crate::language(), shortcut)
}

/// [`shortcut_sends`] in a given language.
pub fn shortcut_sends_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{shortcut} sendet", shortcut = shortcut),
        Language::English => format!("{shortcut} sends", shortcut = shortcut),
    }
}

/// Zitat einblenden (1 Zeile) / Zitat einblenden ({rows} Zeilen)
pub fn show_quote_rows(rows: u64) -> String {
    show_quote_rows_in(crate::language(), rows)
}

/// [`show_quote_rows`] in a given language.
pub fn show_quote_rows_in(language: Language, rows: u64) -> String {
    match (language, rows == 1) {
        (Language::German, true) => "Zitat einblenden (1 Zeile)".to_owned(),
        (Language::German, false) => format!("Zitat einblenden ({rows} Zeilen)", rows = rows),
        (Language::English, true) => "Show quote (1 line)".to_owned(),
        (Language::English, false) => format!("Show quote ({rows} lines)", rows = rows),
    }
}

/// Zitierte Nachricht anzeigen
pub fn show_quoted_message() -> &'static str {
    show_quoted_message_in(crate::language())
}

/// [`show_quoted_message`] in a given language.
pub fn show_quoted_message_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zitierte Nachricht anzeigen",
        Language::English => "Show quoted message",
    }
}

/// Seitenleiste gilt bis zum Beenden — speichern ging nicht: {error}
pub fn sidebar_not_saved(error: impl std::fmt::Display) -> String {
    sidebar_not_saved_in(crate::language(), error)
}

/// [`sidebar_not_saved`] in a given language.
pub fn sidebar_not_saved_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Seitenleiste gilt bis zum Beenden — speichern ging nicht: {error}", error = error),
        Language::English => format!("Sidebar applies until you quit — saving failed: {error}", error = error),
    }
}

/// Diese Signatur lädt Bilder von einem fremden Server. Viele Empfänger blockieren das — „Bilder übernehmen“ holt sie einmal und bettet sie ein.
pub fn signature_foreign_images() -> &'static str {
    signature_foreign_images_in(crate::language())
}

/// [`signature_foreign_images`] in a given language.
pub fn signature_foreign_images_in(language: Language) -> &'static str {
    match language {
        Language::German => "Diese Signatur lädt Bilder von einem fremden Server. Viele Empfänger blockieren das — „Bilder übernehmen“ holt sie einmal und bettet sie ein.",
        Language::English => "This signature loads images from a foreign server. Many recipients block that — “Take over images” fetches them once and embeds them.",
    }
}

/// <table>…</table> — HTML der Signatur hier einfügen
pub fn signature_html_placeholder() -> &'static str {
    signature_html_placeholder_in(crate::language())
}

/// [`signature_html_placeholder`] in a given language.
pub fn signature_html_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "<table>…</table> — HTML der Signatur hier einfügen",
        Language::English => "<table>…</table> — paste the signature's HTML here",
    }
}

/// HTML aus Outlook, einem Generator oder vom Webdesigner. Skripte, Formulare und fremdes CSS entfernt RustyMail; danach steht es oben im Editor und lässt sich weiter bearbeiten.
pub fn signature_html_source_hint() -> &'static str {
    signature_html_source_hint_in(crate::language())
}

/// [`signature_html_source_hint`] in a given language.
pub fn signature_html_source_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "HTML aus Outlook, einem Generator oder vom Webdesigner. Skripte, Formulare und fremdes CSS entfernt RustyMail; danach steht es oben im Editor und lässt sich weiter bearbeiten.",
        Language::English => "HTML from Outlook, a generator or a web designer. RustyMail removes scripts, forms and foreign CSS; after that it stands in the editor above and can be edited further.",
    }
}

/// Viele Grüße⏎Vorname Nachname
pub fn signature_placeholder() -> &'static str {
    signature_placeholder_in(crate::language())
}

/// [`signature_placeholder`] in a given language.
pub fn signature_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Viele Grüße\nVorname Nachname",
        Language::English => "Best regards\nFirst name Last name",
    }
}

/// {count} Teil(e) mit Tabellen oder Layout bleiben genau so erhalten, wie sie eingesetzt wurden (gestrichelt umrandet). Der Editor ändert sie nicht; markieren und löschen entfernt sie als Ganzes.
pub fn signature_preserved_parts(count: u64) -> String {
    signature_preserved_parts_in(crate::language(), count)
}

/// [`signature_preserved_parts`] in a given language.
pub fn signature_preserved_parts_in(language: Language, count: u64) -> String {
    match language {
        Language::German => format!("{count} Teil(e) mit Tabellen oder Layout bleiben genau so erhalten, wie sie eingesetzt wurden (gestrichelt umrandet). Der Editor ändert sie nicht; markieren und löschen entfernt sie als Ganzes.", count = count),
        Language::English => format!("{count} part(s) with tables or layout stay exactly as they were inserted (dashed outline). The editor does not change them; selecting and deleting removes them as a whole.", count = count),
    }
}

/// So sieht sie beim Empfänger aus (gespeicherter Stand):
pub fn signature_preview_heading() -> &'static str {
    signature_preview_heading_in(crate::language())
}

/// [`signature_preview_heading`] in a given language.
pub fn signature_preview_heading_in(language: Language) -> &'static str {
    match language {
        Language::German => "So sieht sie beim Empfänger aus (gespeicherter Stand):",
        Language::English => "This is how recipients see it (saved state):",
    }
}

/// Viele Grüße …
pub fn signature_text_placeholder() -> &'static str {
    signature_text_placeholder_in(crate::language())
}

/// [`signature_text_placeholder`] in a given language.
pub fn signature_text_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Viele Grüße …",
        Language::English => "Best regards …",
    }
}

/// Signatur (steht unter jeder neuen Mail)
pub fn signature_under_every_mail() -> &'static str {
    signature_under_every_mail_in(crate::language())
}

/// [`signature_under_every_mail`] in a given language.
pub fn signature_under_every_mail_in(language: Language) -> &'static str {
    match language {
        Language::German => "Signatur (steht unter jeder neuen Mail)",
        Language::English => "Signature (stands under every new mail)",
    }
}

/// Überspringen
pub fn skip() -> &'static str {
    skip_in(crate::language())
}

/// [`skip`] in a given language.
pub fn skip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Überspringen",
        Language::English => "Skip",
    }
}

/// Übersprungen
pub fn skipped() -> &'static str {
    skipped_in(crate::language())
}

/// [`skipped`] in a given language.
pub fn skipped_in(language: Language) -> &'static str {
    match language {
        Language::German => "Übersprungen",
        Language::English => "Skipped",
    }
}

/// 465 mit TLS, 587 mit STARTTLS.
pub fn smtp_ports_hint() -> &'static str {
    smtp_ports_hint_in(crate::language())
}

/// [`smtp_ports_hint`] in a given language.
pub fn smtp_ports_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "465 mit TLS, 587 mit STARTTLS.",
        Language::English => "465 with TLS, 587 with STARTTLS.",
    }
}

/// SMTP-Server (leer = wie IMAP)
pub fn smtp_server_field() -> &'static str {
    smtp_server_field_in(crate::language())
}

/// [`smtp_server_field`] in a given language.
pub fn smtp_server_field_in(language: Language) -> &'static str {
    match language {
        Language::German => "SMTP-Server (leer = wie IMAP)",
        Language::English => "SMTP server (empty = like IMAP)",
    }
}

/// {weekday} {date} {time}
///
/// {weekday} is short (Mo), {date} from date_pattern_snooze_day.
pub fn snooze_when_day(weekday: impl std::fmt::Display, date: impl std::fmt::Display, time: impl std::fmt::Display) -> String {
    snooze_when_day_in(crate::language(), weekday, date, time)
}

/// [`snooze_when_day`] in a given language.
pub fn snooze_when_day_in(language: Language, weekday: impl std::fmt::Display, date: impl std::fmt::Display, time: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{weekday} {date} {time}", weekday = weekday, date = date, time = time),
        Language::English => format!("{weekday} {date} {time}", weekday = weekday, date = date, time = time),
    }
}

/// heute {time}
pub fn snooze_when_today(time: impl std::fmt::Display) -> String {
    snooze_when_today_in(crate::language(), time)
}

/// [`snooze_when_today`] in a given language.
pub fn snooze_when_today_in(language: Language, time: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("heute {time}", time = time),
        Language::English => format!("today {time}", time = time),
    }
}

/// Schlummert bis {when} / {count} schlummern bis {when}
pub fn snoozed_until_notice(count: u64, when: impl std::fmt::Display) -> String {
    snoozed_until_notice_in(crate::language(), count, when)
}

/// [`snoozed_until_notice`] in a given language.
pub fn snoozed_until_notice_in(language: Language, count: u64, when: impl std::fmt::Display) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("Schlummert bis {when}", when = when),
        (Language::German, false) => format!("{count} schlummern bis {when}", count = count, when = when),
        (Language::English, true) => format!("Snoozed until {when}", when = when),
        (Language::English, false) => format!("{count} snoozed until {when}", count = count, when = when),
    }
}

/// Bestimmte Schrift
pub fn specific_font() -> &'static str {
    specific_font_in(crate::language())
}

/// [`specific_font`] in a given language.
pub fn specific_font_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bestimmte Schrift",
        Language::English => "Specific font",
    }
}

/// Einen Ordner für das Gespräch vorschlagen lassen. Verschoben wird nichts.
pub fn suggest_folder_tooltip() -> &'static str {
    suggest_folder_tooltip_in(crate::language())
}

/// [`suggest_folder_tooltip`] in a given language.
pub fn suggest_folder_tooltip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Einen Ordner für das Gespräch vorschlagen lassen. Verschoben wird nichts.",
        Language::English => "Have a folder suggested for the conversation. Nothing is moved.",
    }
}

/// Eine Ergänzung zu deiner eigenen offenen Nachricht vorschlagen lassen. Für eine andere Nachricht klapp deine zu. Gesendet wird nichts.
pub fn suggest_reply_own_tooltip() -> &'static str {
    suggest_reply_own_tooltip_in(crate::language())
}

/// [`suggest_reply_own_tooltip`] in a given language.
pub fn suggest_reply_own_tooltip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Eine Ergänzung zu deiner eigenen offenen Nachricht vorschlagen lassen. Für eine andere Nachricht klapp deine zu. Gesendet wird nichts.",
        Language::English => "Have an addition to your own open message suggested. For another message, collapse yours. Nothing is sent.",
    }
}

/// Eine Antwort auf die offene Nachricht von {name} vorschlagen lassen. Gesendet wird nichts.
///
/// The same message the button “Reply” answers.
pub fn suggest_reply_tooltip(name: impl std::fmt::Display) -> String {
    suggest_reply_tooltip_in(crate::language(), name)
}

/// [`suggest_reply_tooltip`] in a given language.
pub fn suggest_reply_tooltip_in(language: Language, name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Eine Antwort auf die offene Nachricht von {name} vorschlagen lassen. Gesendet wird nichts.", name = name),
        Language::English => format!("Have a reply to the open message from {name} suggested. Nothing is sent.", name = name),
    }
}

/// Nicht angefragt
pub fn suggestion_not_asked() -> &'static str {
    suggestion_not_asked_in(crate::language())
}

/// [`suggestion_not_asked`] in a given language.
pub fn suggestion_not_asked_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nicht angefragt",
        Language::English => "Not asked",
    }
}

/// Sucht einen Ordner …
pub fn suggestion_searching() -> &'static str {
    suggestion_searching_in(crate::language())
}

/// [`suggestion_searching`] in a given language.
pub fn suggestion_searching_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sucht einen Ordner …",
        Language::English => "Looking for a folder …",
    }
}

/// Wartet
pub fn suggestion_waiting() -> &'static str {
    suggestion_waiting_in(crate::language())
}

/// [`suggestion_waiting`] in a given language.
pub fn suggestion_waiting_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wartet",
        Language::English => "Waiting",
    }
}

/// Das Gespräch zusammenfassen lassen
pub fn summarize_tooltip() -> &'static str {
    summarize_tooltip_in(crate::language())
}

/// [`summarize_tooltip`] in a given language.
pub fn summarize_tooltip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das Gespräch zusammenfassen lassen",
        Language::English => "Have the conversation summarized",
    }
}

/// Systemstandard
///
/// First entry of the font choice: no specific font.
pub fn system_default_font() -> &'static str {
    system_default_font_in(crate::language())
}

/// [`system_default_font`] in a given language.
pub fn system_default_font_in(language: Language) -> &'static str {
    match language {
        Language::German => "Systemstandard",
        Language::English => "System default",
    }
}

/// Das System zeigt gerade: dunkel
pub fn system_shows_dark() -> &'static str {
    system_shows_dark_in(crate::language())
}

/// [`system_shows_dark`] in a given language.
pub fn system_shows_dark_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das System zeigt gerade: dunkel",
        Language::English => "The system shows right now: dark",
    }
}

/// Das System zeigt gerade: hell
pub fn system_shows_light() -> &'static str {
    system_shows_light_in(crate::language())
}

/// [`system_shows_light`] in a given language.
pub fn system_shows_light_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das System zeigt gerade: hell",
        Language::English => "The system shows right now: light",
    }
}

/// {target} Eingeschaltet am {when}.
pub fn target_switched_on_at(target: impl std::fmt::Display, when: impl std::fmt::Display) -> String {
    target_switched_on_at_in(crate::language(), target, when)
}

/// [`target_switched_on_at`] in a given language.
pub fn target_switched_on_at_in(language: Language, target: impl std::fmt::Display, when: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{target} Eingeschaltet am {when}.", target = target, when = when),
        Language::English => format!("{target} Switched on {when}.", target = target, when = when),
    }
}

/// Aufschlüsselung
pub fn task_breakdown() -> &'static str {
    task_breakdown_in(crate::language())
}

/// [`task_breakdown`] in a given language.
pub fn task_breakdown_in(language: Language) -> &'static str {
    match language {
        Language::German => "Aufschlüsselung",
        Language::English => "Breakdown",
    }
}

/// Fällig
pub fn task_due() -> &'static str {
    task_due_in(crate::language())
}

/// [`task_due`] in a given language.
pub fn task_due_in(language: Language) -> &'static str {
    match language {
        Language::German => "Fällig",
        Language::English => "Due",
    }
}

/// TT.MM.JJJJ
pub fn task_due_format() -> &'static str {
    task_due_format_in(crate::language())
}

/// [`task_due_format`] in a given language.
pub fn task_due_format_in(language: Language) -> &'static str {
    match language {
        Language::German => "TT.MM.JJJJ",
        Language::English => "YYYY-MM-DD",
    }
}

/// Das ist kein Datum. Beispiel: 24.12.2027
pub fn task_due_not_a_date() -> &'static str {
    task_due_not_a_date_in(crate::language())
}

/// [`task_due_not_a_date`] in a given language.
pub fn task_due_not_a_date_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das ist kein Datum. Beispiel: 24.12.2027",
        Language::English => "This is not a date. Example: 2027-12-24",
    }
}

/// Alter
pub fn task_factor_age() -> &'static str {
    task_factor_age_in(crate::language())
}

/// [`task_factor_age`] in a given language.
pub fn task_factor_age_in(language: Language) -> &'static str {
    match language {
        Language::German => "Alter",
        Language::English => "Age",
    }
}

/// Wartet auf eine andere Aufgabe
pub fn task_factor_blocked() -> &'static str {
    task_factor_blocked_in(crate::language())
}

/// [`task_factor_blocked`] in a given language.
pub fn task_factor_blocked_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wartet auf eine andere Aufgabe",
        Language::English => "Waits for another task",
    }
}

/// Hält eine andere Aufgabe auf
pub fn task_factor_blocking() -> &'static str {
    task_factor_blocking_in(crate::language())
}

/// [`task_factor_blocking`] in a given language.
pub fn task_factor_blocking_in(language: Language) -> &'static str {
    match language {
        Language::German => "Hält eine andere Aufgabe auf",
        Language::English => "Holds up another task",
    }
}

/// Als Nächstes
pub fn task_factor_next() -> &'static str {
    task_factor_next_in(crate::language())
}

/// [`task_factor_next`] in a given language.
pub fn task_factor_next_in(language: Language) -> &'static str {
    match language {
        Language::German => "Als Nächstes",
        Language::English => "Up next",
    }
}

/// Eingang
///
/// Name of the first list of a space, the word the Wabe's command line uses.
pub fn task_list_base() -> &'static str {
    task_list_base_in(crate::language())
}

/// [`task_list_base`] in a given language.
pub fn task_list_base_in(language: Language) -> &'static str {
    match language {
        Language::German => "Eingang",
        Language::English => "Inbox",
    }
}

/// Name der Liste
pub fn task_list_name() -> &'static str {
    task_list_name_in(crate::language())
}

/// [`task_list_name`] in a given language.
pub fn task_list_name_in(language: Language) -> &'static str {
    match language {
        Language::German => "Name der Liste",
        Language::English => "Name of the list",
    }
}

/// Neue Liste
pub fn task_list_new() -> &'static str {
    task_list_new_in(crate::language())
}

/// [`task_list_new`] in a given language.
pub fn task_list_new_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neue Liste",
        Language::English => "New list",
    }
}

/// Liste umbenennen
pub fn task_list_rename() -> &'static str {
    task_list_rename_in(crate::language())
}

/// [`task_list_rename`] in a given language.
pub fn task_list_rename_in(language: Language) -> &'static str {
    match language {
        Language::German => "Liste umbenennen",
        Language::English => "Rename list",
    }
}

/// Privat oder geschäftlich?
pub fn task_list_which_area() -> &'static str {
    task_list_which_area_in(crate::language())
}

/// [`task_list_which_area`] in a given language.
pub fn task_list_which_area_in(language: Language) -> &'static str {
    match language {
        Language::German => "Privat oder geschäftlich?",
        Language::English => "Private or business?",
    }
}

/// Neue Aufgabe …
pub fn task_new() -> &'static str {
    task_new_in(crate::language())
}

/// [`task_new`] in a given language.
pub fn task_new_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neue Aufgabe …",
        Language::English => "New task …",
    }
}

/// Keine Aufgabe ausgewählt
pub fn task_none_selected() -> &'static str {
    task_none_selected_in(crate::language())
}

/// [`task_none_selected`] in a given language.
pub fn task_none_selected_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine Aufgabe ausgewählt",
        Language::English => "No task selected",
    }
}

/// Notiz
pub fn task_notes() -> &'static str {
    task_notes_in(crate::language())
}

/// [`task_notes`] in a given language.
pub fn task_notes_in(language: Language) -> &'static str {
    match language {
        Language::German => "Notiz",
        Language::English => "Note",
    }
}

/// Ordnen
pub fn task_order() -> &'static str {
    task_order_in(crate::language())
}

/// [`task_order`] in a given language.
pub fn task_order_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ordnen",
        Language::English => "Order",
    }
}

/// von Hand
pub fn task_order_manual() -> &'static str {
    task_order_manual_in(crate::language())
}

/// [`task_order_manual`] in a given language.
pub fn task_order_manual_in(language: Language) -> &'static str {
    match language {
        Language::German => "von Hand",
        Language::English => "by hand",
    }
}

/// nach Dringlichkeit
pub fn task_order_urgency() -> &'static str {
    task_order_urgency_in(crate::language())
}

/// [`task_order_urgency`] in a given language.
pub fn task_order_urgency_in(language: Language) -> &'static str {
    match language {
        Language::German => "nach Dringlichkeit",
        Language::English => "by urgency",
    }
}

/// Priorität
pub fn task_priority() -> &'static str {
    task_priority_in(crate::language())
}

/// [`task_priority`] in a given language.
pub fn task_priority_in(language: Language) -> &'static str {
    match language {
        Language::German => "Priorität",
        Language::English => "Priority",
    }
}

/// Hoch
pub fn task_priority_high() -> &'static str {
    task_priority_high_in(crate::language())
}

/// [`task_priority_high`] in a given language.
pub fn task_priority_high_in(language: Language) -> &'static str {
    match language {
        Language::German => "Hoch",
        Language::English => "High",
    }
}

/// Niedrig
pub fn task_priority_low() -> &'static str {
    task_priority_low_in(crate::language())
}

/// [`task_priority_low`] in a given language.
pub fn task_priority_low_in(language: Language) -> &'static str {
    match language {
        Language::German => "Niedrig",
        Language::English => "Low",
    }
}

/// Mittel
pub fn task_priority_medium() -> &'static str {
    task_priority_medium_in(crate::language())
}

/// [`task_priority_medium`] in a given language.
pub fn task_priority_medium_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mittel",
        Language::English => "Medium",
    }
}

/// Keine
pub fn task_priority_none() -> &'static str {
    task_priority_none_in(crate::language())
}

/// [`task_priority_none`] in a given language.
pub fn task_priority_none_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine",
        Language::English => "None",
    }
}

/// Dringend
pub fn task_priority_urgent() -> &'static str {
    task_priority_urgent_in(crate::language())
}

/// [`task_priority_urgent`] in a given language.
pub fn task_priority_urgent_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dringend",
        Language::English => "Urgent",
    }
}

/// Status
pub fn task_status() -> &'static str {
    task_status_in(crate::language())
}

/// [`task_status`] in a given language.
pub fn task_status_in(language: Language) -> &'static str {
    match language {
        Language::German => "Status",
        Language::English => "Status",
    }
}

/// Abgebrochen
pub fn task_status_cancelled() -> &'static str {
    task_status_cancelled_in(crate::language())
}

/// [`task_status_cancelled`] in a given language.
pub fn task_status_cancelled_in(language: Language) -> &'static str {
    match language {
        Language::German => "Abgebrochen",
        Language::English => "Cancelled",
    }
}

/// Erledigt
pub fn task_status_done() -> &'static str {
    task_status_done_in(crate::language())
}

/// [`task_status_done`] in a given language.
pub fn task_status_done_in(language: Language) -> &'static str {
    match language {
        Language::German => "Erledigt",
        Language::English => "Done",
    }
}

/// In Arbeit
pub fn task_status_in_progress() -> &'static str {
    task_status_in_progress_in(crate::language())
}

/// [`task_status_in_progress`] in a given language.
pub fn task_status_in_progress_in(language: Language) -> &'static str {
    match language {
        Language::German => "In Arbeit",
        Language::English => "In progress",
    }
}

/// Offen
pub fn task_status_open() -> &'static str {
    task_status_open_in(crate::language())
}

/// [`task_status_open`] in a given language.
pub fn task_status_open_in(language: Language) -> &'static str {
    match language {
        Language::German => "Offen",
        Language::English => "Open",
    }
}

/// Wartet
pub fn task_status_waiting() -> &'static str {
    task_status_waiting_in(crate::language())
}

/// [`task_status_waiting`] in a given language.
pub fn task_status_waiting_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wartet",
        Language::English => "Waiting",
    }
}

/// Titel
pub fn task_title() -> &'static str {
    task_title_in(crate::language())
}

/// [`task_title`] in a given language.
pub fn task_title_in(language: Language) -> &'static str {
    match language {
        Language::German => "Titel",
        Language::English => "Title",
    }
}

/// Morgen
pub fn task_tomorrow() -> &'static str {
    task_tomorrow_in(crate::language())
}

/// [`task_tomorrow`] in a given language.
pub fn task_tomorrow_in(language: Language) -> &'static str {
    match language {
        Language::German => "Morgen",
        Language::English => "Tomorrow",
    }
}

/// Dringlichkeit
pub fn task_urgency() -> &'static str {
    task_urgency_in(crate::language())
}

/// [`task_urgency`] in a given language.
pub fn task_urgency_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dringlichkeit",
        Language::English => "Urgency",
    }
}

/// für alle geschäftlichen Listen
pub fn task_urgency_business() -> &'static str {
    task_urgency_business_in(crate::language())
}

/// [`task_urgency_business`] in a given language.
pub fn task_urgency_business_in(language: Language) -> &'static str {
    match language {
        Language::German => "für alle geschäftlichen Listen",
        Language::English => "for all business lists",
    }
}

/// für alle privaten Listen
pub fn task_urgency_private() -> &'static str {
    task_urgency_private_in(crate::language())
}

/// [`task_urgency_private`] in a given language.
pub fn task_urgency_private_in(language: Language) -> &'static str {
    match language {
        Language::German => "für alle privaten Listen",
        Language::English => "for all private lists",
    }
}

/// Geschäftliche Aufgaben brauchen eine neuere Wabe.
pub fn tasks_business_missing() -> &'static str {
    tasks_business_missing_in(crate::language())
}

/// [`tasks_business_missing`] in a given language.
pub fn tasks_business_missing_in(language: Language) -> &'static str {
    match language {
        Language::German => "Geschäftliche Aufgaben brauchen eine neuere Wabe.",
        Language::English => "Business tasks need a newer Wabe.",
    }
}

/// Verbindung zur Wabe …
pub fn tasks_connecting() -> &'static str {
    tasks_connecting_in(crate::language())
}

/// [`tasks_connecting`] in a given language.
pub fn tasks_connecting_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verbindung zur Wabe …",
        Language::English => "Connecting to the Wabe …",
    }
}

/// Die Aufgaben sind beschädigt. Im Terminal sagt wabe check records, was kaputt ist.
pub fn tasks_damaged() -> &'static str {
    tasks_damaged_in(crate::language())
}

/// [`tasks_damaged`] in a given language.
pub fn tasks_damaged_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Aufgaben sind beschädigt. Im Terminal sagt wabe check records, was kaputt ist.",
        Language::English => "The tasks are damaged. In a terminal, wabe check records says what is broken.",
    }
}

/// Das hat nicht geklappt.
pub fn tasks_failed() -> &'static str {
    tasks_failed_in(crate::language())
}

/// [`tasks_failed`] in a given language.
pub fn tasks_failed_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das hat nicht geklappt.",
        Language::English => "That did not work.",
    }
}

/// Das hat nicht geklappt: {reason}
pub fn tasks_failed_because(reason: impl std::fmt::Display) -> String {
    tasks_failed_because_in(crate::language(), reason)
}

/// [`tasks_failed_because`] in a given language.
pub fn tasks_failed_because_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Das hat nicht geklappt: {reason}", reason = reason),
        Language::English => format!("That did not work: {reason}", reason = reason),
    }
}

/// Erledigt ({count})
pub fn tasks_finished(count: u64) -> String {
    tasks_finished_in(crate::language(), count)
}

/// [`tasks_finished`] in a given language.
pub fn tasks_finished_in(language: Language, count: u64) -> String {
    match language {
        Language::German => format!("Erledigt ({count})", count = count),
        Language::English => format!("Done ({count})", count = count),
    }
}

/// RustyMail wurde von einem Agenten gestartet und darf die Aufgaben nicht sehen.
pub fn tasks_forbidden() -> &'static str {
    tasks_forbidden_in(crate::language())
}

/// [`tasks_forbidden`] in a given language.
pub fn tasks_forbidden_in(language: Language) -> &'static str {
    match language {
        Language::German => "RustyMail wurde von einem Agenten gestartet und darf die Aufgaben nicht sehen.",
        Language::English => "RustyMail was started by an agent and may not see the tasks.",
    }
}

/// In der Wabe ist niemand angemeldet. In einem Terminal eingeben:
pub fn tasks_log_in() -> &'static str {
    tasks_log_in_in(crate::language())
}

/// [`tasks_log_in`] in a given language.
pub fn tasks_log_in_in(language: Language) -> &'static str {
    match language {
        Language::German => "In der Wabe ist niemand angemeldet. In einem Terminal eingeben:",
        Language::English => "Nobody is logged in at the Wabe. Enter in a terminal:",
    }
}

/// Für Aufgaben braucht RustyMail die Wabe.
pub fn tasks_need_wabe() -> &'static str {
    tasks_need_wabe_in(crate::language())
}

/// [`tasks_need_wabe`] in a given language.
pub fn tasks_need_wabe_in(language: Language) -> &'static str {
    match language {
        Language::German => "Für Aufgaben braucht RustyMail die Wabe.",
        Language::English => "RustyMail needs the Wabe for tasks.",
    }
}

/// Keine offenen Aufgaben
pub fn tasks_none_open() -> &'static str {
    tasks_none_open_in(crate::language())
}

/// [`tasks_none_open`] in a given language.
pub fn tasks_none_open_in(language: Language) -> &'static str {
    match language {
        Language::German => "Keine offenen Aufgaben",
        Language::English => "No open tasks",
    }
}

/// Die Wabe antwortet nicht.
pub fn tasks_not_answering() -> &'static str {
    tasks_not_answering_in(crate::language())
}

/// [`tasks_not_answering`] in a given language.
pub fn tasks_not_answering_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Wabe antwortet nicht.",
        Language::English => "The Wabe does not answer.",
    }
}

/// Die Wabe läuft nicht.
pub fn tasks_not_running() -> &'static str {
    tasks_not_running_in(crate::language())
}

/// [`tasks_not_running`] in a given language.
pub fn tasks_not_running_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Wabe läuft nicht.",
        Language::English => "The Wabe is not running.",
    }
}

/// Priorität, Status und Dringlichkeit brauchen eine neuere Wabe.
pub fn tasks_old_wabe() -> &'static str {
    tasks_old_wabe_in(crate::language())
}

/// [`tasks_old_wabe`] in a given language.
pub fn tasks_old_wabe_in(language: Language) -> &'static str {
    match language {
        Language::German => "Priorität, Status und Dringlichkeit brauchen eine neuere Wabe.",
        Language::English => "Priority, status and urgency need a newer Wabe.",
    }
}

/// Eine neuere Wabe hat das geschrieben. Hier lässt es sich nur ansehen.
pub fn tasks_read_only() -> &'static str {
    tasks_read_only_in(crate::language())
}

/// [`tasks_read_only`] in a given language.
pub fn tasks_read_only_in(language: Language) -> &'static str {
    match language {
        Language::German => "Eine neuere Wabe hat das geschrieben. Hier lässt es sich nur ansehen.",
        Language::English => "A newer Wabe wrote this. Here it can only be viewed.",
    }
}

/// Diese Wabe kennt noch keine Aufgaben.
pub fn tasks_too_old() -> &'static str {
    tasks_too_old_in(crate::language())
}

/// [`tasks_too_old`] in a given language.
pub fn tasks_too_old_in(language: Language) -> &'static str {
    match language {
        Language::German => "Diese Wabe kennt noch keine Aufgaben.",
        Language::English => "This Wabe does not know tasks yet.",
    }
}

/// Diesen Bereich der Wabe kennt RustyMail noch nicht.
pub fn tasks_unknown_space() -> &'static str {
    tasks_unknown_space_in(crate::language())
}

/// [`tasks_unknown_space`] in a given language.
pub fn tasks_unknown_space_in(language: Language) -> &'static str {
    match language {
        Language::German => "Diesen Bereich der Wabe kennt RustyMail noch nicht.",
        Language::English => "RustyMail does not know this space of the Wabe yet.",
    }
}

/// Reihenfolge gilt bis zum Beenden — speichern ging nicht: {error}
pub fn time_order_not_saved(error: impl std::fmt::Display) -> String {
    time_order_not_saved_in(crate::language(), error)
}

/// [`time_order_not_saved`] in a given language.
pub fn time_order_not_saved_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Reihenfolge gilt bis zum Beenden — speichern ging nicht: {error}", error = error),
        Language::English => format!("Order applies until you quit — saving failed: {error}", error = error),
    }
}

/// „{name}“ ist zu groß für eine Signatur.
pub fn too_big_for_signature(name: impl std::fmt::Display) -> String {
    too_big_for_signature_in(crate::language(), name)
}

/// [`too_big_for_signature`] in a given language.
pub fn too_big_for_signature_in(language: Language, name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{name}“ ist zu groß für eine Signatur.", name = name),
        Language::English => format!("“{name}” is too big for a signature.", name = name),
    }
}

/// Unterstrichen ({shortcut})
pub fn underline_with_shortcut(shortcut: impl std::fmt::Display) -> String {
    underline_with_shortcut_in(crate::language(), shortcut)
}

/// [`underline_with_shortcut`] in a given language.
pub fn underline_with_shortcut_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Unterstrichen ({shortcut})", shortcut = shortcut),
        Language::English => format!("Underline ({shortcut})", shortcut = shortcut),
    }
}

/// Zurücknehmen ({shortcut})
pub fn undo_edit_with_shortcut(shortcut: impl std::fmt::Display) -> String {
    undo_edit_with_shortcut_in(crate::language(), shortcut)
}

/// [`undo_edit_with_shortcut`] in a given language.
pub fn undo_edit_with_shortcut_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Zurücknehmen ({shortcut})", shortcut = shortcut),
        Language::English => format!("Undo ({shortcut})", shortcut = shortcut),
    }
}

/// Rückgängig ({shortcut})
pub fn undo_with_shortcut(shortcut: impl std::fmt::Display) -> String {
    undo_with_shortcut_in(crate::language(), shortcut)
}

/// [`undo_with_shortcut`] in a given language.
pub fn undo_with_shortcut_in(language: Language, shortcut: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Rückgängig ({shortcut})", shortcut = shortcut),
        Language::English => format!("Undo ({shortcut})", shortcut = shortcut),
    }
}

/// {count} ungelesen
pub fn unread_count(count: u64) -> String {
    unread_count_in(crate::language(), count)
}

/// [`unread_count`] in a given language.
pub fn unread_count_in(language: Language, count: u64) -> String {
    match language {
        Language::German => format!("{count} ungelesen", count = count),
        Language::English => format!("{count} unread", count = count),
    }
}

/// Benutzername (leer = Adresse)
pub fn username_field() -> &'static str {
    username_field_in(crate::language())
}

/// [`username_field`] in a given language.
pub fn username_field_in(language: Language) -> &'static str {
    match language {
        Language::German => "Benutzername (leer = Adresse)",
        Language::English => "User name (empty = address)",
    }
}

/// Hier läuft schon eine andere Wabe: {path}. Bitte dort aktualisieren.
pub fn wabe_elsewhere(path: impl std::fmt::Display) -> String {
    wabe_elsewhere_in(crate::language(), path)
}

/// [`wabe_elsewhere`] in a given language.
pub fn wabe_elsewhere_in(language: Language, path: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Hier läuft schon eine andere Wabe: {path}. Bitte dort aktualisieren.", path = path),
        Language::English => format!("Another Wabe is in use here: {path}. Please update it there.", path = path),
    }
}

/// Installieren
pub fn wabe_install() -> &'static str {
    wabe_install_in(crate::language())
}

/// [`wabe_install`] in a given language.
pub fn wabe_install_in(language: Language) -> &'static str {
    match language {
        Language::German => "Installieren",
        Language::English => "Install",
    }
}

/// Auf diesem System lässt sich die Wabe nicht einrichten.
pub fn wabe_not_here() -> &'static str {
    wabe_not_here_in(crate::language())
}

/// [`wabe_not_here`] in a given language.
pub fn wabe_not_here_in(language: Language) -> &'static str {
    match language {
        Language::German => "Auf diesem System lässt sich die Wabe nicht einrichten.",
        Language::English => "The Wabe cannot be set up on this system.",
    }
}

/// Die Wabe gehört der Paketverwaltung. Bitte dort aktualisieren.
pub fn wabe_of_package_manager() -> &'static str {
    wabe_of_package_manager_in(crate::language())
}

/// [`wabe_of_package_manager`] in a given language.
pub fn wabe_of_package_manager_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Wabe gehört der Paketverwaltung. Bitte dort aktualisieren.",
        Language::English => "The Wabe belongs to the package manager. Please update it there.",
    }
}

/// Wabe wird eingerichtet …
pub fn wabe_setting_up() -> &'static str {
    wabe_setting_up_in(crate::language())
}

/// [`wabe_setting_up`] in a given language.
pub fn wabe_setting_up_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wabe wird eingerichtet …",
        Language::English => "Setting up the Wabe …",
    }
}

/// Aktualisieren
pub fn wabe_update() -> &'static str {
    wabe_update_in(crate::language())
}

/// [`wabe_update`] in a given language.
pub fn wabe_update_in(language: Language) -> &'static str {
    match language {
        Language::German => "Aktualisieren",
        Language::English => "Update",
    }
}

/// Freitag
pub fn weekday_friday() -> &'static str {
    weekday_friday_in(crate::language())
}

/// [`weekday_friday`] in a given language.
pub fn weekday_friday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Freitag",
        Language::English => "Friday",
    }
}

/// Montag
pub fn weekday_monday() -> &'static str {
    weekday_monday_in(crate::language())
}

/// [`weekday_monday`] in a given language.
pub fn weekday_monday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Montag",
        Language::English => "Monday",
    }
}

/// Samstag
pub fn weekday_saturday() -> &'static str {
    weekday_saturday_in(crate::language())
}

/// [`weekday_saturday`] in a given language.
pub fn weekday_saturday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Samstag",
        Language::English => "Saturday",
    }
}

/// So
///
/// 0 is Sunday, as in the calendar of gpui-component.
pub fn weekday_short_0() -> &'static str {
    weekday_short_0_in(crate::language())
}

/// [`weekday_short_0`] in a given language.
pub fn weekday_short_0_in(language: Language) -> &'static str {
    match language {
        Language::German => "So",
        Language::English => "Su",
    }
}

/// Mo
pub fn weekday_short_1() -> &'static str {
    weekday_short_1_in(crate::language())
}

/// [`weekday_short_1`] in a given language.
pub fn weekday_short_1_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mo",
        Language::English => "Mo",
    }
}

/// Di
pub fn weekday_short_2() -> &'static str {
    weekday_short_2_in(crate::language())
}

/// [`weekday_short_2`] in a given language.
pub fn weekday_short_2_in(language: Language) -> &'static str {
    match language {
        Language::German => "Di",
        Language::English => "Tu",
    }
}

/// Mi
pub fn weekday_short_3() -> &'static str {
    weekday_short_3_in(crate::language())
}

/// [`weekday_short_3`] in a given language.
pub fn weekday_short_3_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mi",
        Language::English => "We",
    }
}

/// Do
pub fn weekday_short_4() -> &'static str {
    weekday_short_4_in(crate::language())
}

/// [`weekday_short_4`] in a given language.
pub fn weekday_short_4_in(language: Language) -> &'static str {
    match language {
        Language::German => "Do",
        Language::English => "Th",
    }
}

/// Fr
pub fn weekday_short_5() -> &'static str {
    weekday_short_5_in(crate::language())
}

/// [`weekday_short_5`] in a given language.
pub fn weekday_short_5_in(language: Language) -> &'static str {
    match language {
        Language::German => "Fr",
        Language::English => "Fr",
    }
}

/// Sa
pub fn weekday_short_6() -> &'static str {
    weekday_short_6_in(crate::language())
}

/// [`weekday_short_6`] in a given language.
pub fn weekday_short_6_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sa",
        Language::English => "Sa",
    }
}

/// Sonntag
pub fn weekday_sunday() -> &'static str {
    weekday_sunday_in(crate::language())
}

/// [`weekday_sunday`] in a given language.
pub fn weekday_sunday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sonntag",
        Language::English => "Sunday",
    }
}

/// Donnerstag
pub fn weekday_thursday() -> &'static str {
    weekday_thursday_in(crate::language())
}

/// [`weekday_thursday`] in a given language.
pub fn weekday_thursday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Donnerstag",
        Language::English => "Thursday",
    }
}

/// Dienstag
pub fn weekday_tuesday() -> &'static str {
    weekday_tuesday_in(crate::language())
}

/// [`weekday_tuesday`] in a given language.
pub fn weekday_tuesday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dienstag",
        Language::English => "Tuesday",
    }
}

/// Mittwoch
pub fn weekday_wednesday() -> &'static str {
    weekday_wednesday_in(crate::language())
}

/// [`weekday_wednesday`] in a given language.
pub fn weekday_wednesday_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mittwoch",
        Language::English => "Wednesday",
    }
}

///  ({count} ohne Message-ID lassen sich nicht zurückholen)
///
/// Appended to the notice after moving; starts with a space.
pub fn without_message_id_not_undoable(count: u64) -> String {
    without_message_id_not_undoable_in(crate::language(), count)
}

/// [`without_message_id_not_undoable`] in a given language.
pub fn without_message_id_not_undoable_in(language: Language, count: u64) -> String {
    match language {
        Language::German => format!(" ({count} ohne Message-ID lassen sich nicht zurückholen)", count = count),
        Language::English => format!(" ({count} without a Message-ID cannot be brought back)", count = count),
    }
}

/// Ohne Signatur
pub fn without_signature() -> &'static str {
    without_signature_in(crate::language())
}

/// [`without_signature`] in a given language.
pub fn without_signature_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ohne Signatur",
        Language::English => "Without signature",
    }
}

/// Mit Formatierung, Listen, Verweisen und Bildern
pub fn write_formatted_tooltip() -> &'static str {
    write_formatted_tooltip_in(crate::language())
}

/// [`write_formatted_tooltip`] in a given language.
pub fn write_formatted_tooltip_in(language: Language) -> &'static str {
    match language {
        Language::German => "Mit Formatierung, Listen, Verweisen und Bildern",
        Language::English => "With formatting, lists, links and images",
    }
}

/// Neue Mails schreiben
pub fn write_new_mails() -> &'static str {
    write_new_mails_in(crate::language())
}

/// [`write_new_mails`] in a given language.
pub fn write_new_mails_in(language: Language) -> &'static str {
    match language {
        Language::German => "Neue Mails schreiben",
        Language::English => "Write new mails",
    }
}

/// Schreiben und Signatur
pub fn writing_and_signature() -> &'static str {
    writing_and_signature_in(crate::language())
}

/// [`writing_and_signature`] in a given language.
pub fn writing_and_signature_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schreiben und Signatur",
        Language::English => "Writing and signature",
    }
}

/// Dieses Konto meldet sich mit XOAUTH2 an. Das Passwortfeld nimmt dann ein Zugriffstoken.
pub fn xoauth2_hint() -> &'static str {
    xoauth2_hint_in(crate::language())
}

/// [`xoauth2_hint`] in a given language.
pub fn xoauth2_hint_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dieses Konto meldet sich mit XOAUTH2 an. Das Passwortfeld nimmt dann ein Zugriffstoken.",
        Language::English => "This account logs in with XOAUTH2. The password field then takes an access token.",
    }
}

/// Ja, entfernen
pub fn yes_remove() -> &'static str {
    yes_remove_in(crate::language())
}

/// [`yes_remove`] in a given language.
pub fn yes_remove_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ja, entfernen",
        Language::English => "Yes, remove",
    }
}

/// Du
///
/// Avatar circle for one's own messages.
pub fn you_short() -> &'static str {
    you_short_in(crate::language())
}

/// [`you_short`] in a given language.
pub fn you_short_in(language: Language) -> &'static str {
    match language {
        Language::German => "Du",
        Language::English => "You",
    }
}
