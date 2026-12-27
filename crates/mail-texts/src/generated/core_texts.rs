// Generated from crates/mail-texts/texts/*.toml by `TEXTS_WRITE=1 cargo test -p mail-texts`. Do not edit.
// Source: texts/core.toml

use crate::Language;

/// Das Konto braucht eine Adresse.
pub fn account_needs_address() -> &'static str {
    account_needs_address_in(crate::language())
}

/// [`account_needs_address`] in a given language.
pub fn account_needs_address_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das Konto braucht eine Adresse.",
        Language::English => "The account needs an address.",
    }
}

/// Das Konto braucht einen Server.
pub fn account_needs_server() -> &'static str {
    account_needs_server_in(crate::language())
}

/// [`account_needs_server`] in a given language.
pub fn account_needs_server_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das Konto braucht einen Server.",
        Language::English => "The account needs a server.",
    }
}

/// Der Assistent ist nicht einrichtbar: {reason}
pub fn assistant_core_config(reason: impl std::fmt::Display) -> String {
    assistant_core_config_in(crate::language(), reason)
}

/// [`assistant_core_config`] in a given language.
pub fn assistant_core_config_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Assistent ist nicht einrichtbar: {reason}", reason = reason),
        Language::English => format!("The assistant cannot be set up: {reason}", reason = reason),
    }
}

/// „{address}“ ist keine Adresse für Ollama (etwa http://127.0.0.1:11434).
pub fn assistant_invalid_address(address: impl std::fmt::Display) -> String {
    assistant_invalid_address_in(crate::language(), address)
}

/// [`assistant_invalid_address`] in a given language.
pub fn assistant_invalid_address_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{address}“ ist keine Adresse für Ollama (etwa http://127.0.0.1:11434).", address = address),
        Language::English => format!("“{address}” is not an address for Ollama (such as http://127.0.0.1:11434).", address = address),
    }
}

/// Anthropic hat den API-Schlüssel abgelehnt.
pub fn assistant_key_rejected() -> &'static str {
    assistant_key_rejected_in(crate::language())
}

/// [`assistant_key_rejected`] in a given language.
pub fn assistant_key_rejected_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anthropic hat den API-Schlüssel abgelehnt.",
        Language::English => "Anthropic rejected the API key.",
    }
}

/// Der Tresor ist nicht erreichbar: {reason}
pub fn assistant_keyring(reason: impl std::fmt::Display) -> String {
    assistant_keyring_in(crate::language(), reason)
}

/// [`assistant_keyring`] in a given language.
pub fn assistant_keyring_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Tresor ist nicht erreichbar: {reason}", reason = reason),
        Language::English => format!("The keyring is not reachable: {reason}", reason = reason),
    }
}

/// Das Gespräch ist nicht lesbar: {reason}
pub fn assistant_mail(reason: impl std::fmt::Display) -> String {
    assistant_mail_in(crate::language(), reason)
}

/// [`assistant_mail`] in a given language.
pub fn assistant_mail_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Das Gespräch ist nicht lesbar: {reason}", reason = reason),
        Language::English => format!("The conversation cannot be read: {reason}", reason = reason),
    }
}

/// Für Anthropic ist kein API-Schlüssel hinterlegt.
pub fn assistant_missing_key() -> &'static str {
    assistant_missing_key_in(crate::language())
}

/// [`assistant_missing_key`] in a given language.
pub fn assistant_missing_key_in(language: Language) -> &'static str {
    match language {
        Language::German => "Für Anthropic ist kein API-Schlüssel hinterlegt.",
        Language::English => "No API key is stored for Anthropic.",
    }
}

/// Das Modell „{model}“ gibt es bei Anthropic nicht (oder nicht für dieses Konto).
pub fn assistant_model_not_found(model: impl std::fmt::Display) -> String {
    assistant_model_not_found_in(crate::language(), model)
}

/// [`assistant_model_not_found`] in a given language.
pub fn assistant_model_not_found_in(language: Language, model: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Das Modell „{model}“ gibt es bei Anthropic nicht (oder nicht für dieses Konto).", model = model),
        Language::English => format!("Anthropic has no model “{model}” (or not for this account).", model = model),
    }
}

/// Modell {model} ist nicht geladen.
pub fn assistant_model_not_loaded(model: impl std::fmt::Display) -> String {
    assistant_model_not_loaded_in(crate::language(), model)
}

/// [`assistant_model_not_loaded`] in a given language.
pub fn assistant_model_not_loaded_in(language: Language, model: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Modell {model} ist nicht geladen.", model = model),
        Language::English => format!("Model {model} is not loaded.", model = model),
    }
}

/// Keine Verbindung zum Modell: {reason}
pub fn assistant_network(reason: impl std::fmt::Display) -> String {
    assistant_network_in(crate::language(), reason)
}

/// [`assistant_network`] in a given language.
pub fn assistant_network_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Keine Verbindung zum Modell: {reason}", reason = reason),
        Language::English => format!("No connection to the model: {reason}", reason = reason),
    }
}

/// Für dieses Konto ist der Assistent nicht freigegeben.
pub fn assistant_no_consent() -> &'static str {
    assistant_no_consent_in(crate::language())
}

/// [`assistant_no_consent`] in a given language.
pub fn assistant_no_consent_in(language: Language) -> &'static str {
    match language {
        Language::German => "Für dieses Konto ist der Assistent nicht freigegeben.",
        Language::English => "The assistant is not allowed for this account.",
    }
}

/// Das Anthropic-Konto hat kein Guthaben mehr, oder seine Ausgabengrenze ist erreicht.
pub fn assistant_no_credit() -> &'static str {
    assistant_no_credit_in(crate::language())
}

/// [`assistant_no_credit`] in a given language.
pub fn assistant_no_credit_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das Anthropic-Konto hat kein Guthaben mehr, oder seine Ausgabengrenze ist erreicht.",
        Language::English => "The Anthropic account has no credit left, or its spending limit has been reached.",
    }
}

/// Es gibt keinen anderen Ordner, in den das Gespräch gehören könnte.
pub fn assistant_no_folder() -> &'static str {
    assistant_no_folder_in(crate::language())
}

/// [`assistant_no_folder`] in a given language.
pub fn assistant_no_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Es gibt keinen anderen Ordner, in den das Gespräch gehören könnte.",
        Language::English => "There is no other folder this conversation could belong in.",
    }
}

/// {program} ist nicht angemeldet – bitte im Terminal `{program}` starten und anmelden.
pub fn assistant_not_logged_in(program: impl std::fmt::Display) -> String {
    assistant_not_logged_in_in(crate::language(), program)
}

/// [`assistant_not_logged_in`] in a given language.
pub fn assistant_not_logged_in_in(language: Language, program: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{program} ist nicht angemeldet – bitte im Terminal `{program}` starten und anmelden.", program = program),
        Language::English => format!("{program} is not logged in – please start `{program}` in a terminal and log in.", program = program),
    }
}

/// Der Assistent ist ausgeschaltet.
pub fn assistant_off() -> &'static str {
    assistant_off_in(crate::language())
}

/// [`assistant_off`] in a given language.
pub fn assistant_off_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Assistent ist ausgeschaltet.",
        Language::English => "The assistant is switched off.",
    }
}

/// Ollama läuft nicht unter {address}.
pub fn assistant_ollama_unreachable(address: impl std::fmt::Display) -> String {
    assistant_ollama_unreachable_in(crate::language(), address)
}

/// [`assistant_ollama_unreachable`] in a given language.
pub fn assistant_ollama_unreachable_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Ollama läuft nicht unter {address}.", address = address),
        Language::English => format!("Ollama is not running at {address}.", address = address),
    }
}

/// {program} ist mit einem Fehler beendet.
pub fn assistant_program_failed(program: impl std::fmt::Display) -> String {
    assistant_program_failed_in(crate::language(), program)
}

/// [`assistant_program_failed`] in a given language.
pub fn assistant_program_failed_in(language: Language, program: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{program} ist mit einem Fehler beendet.", program = program),
        Language::English => format!("{program} ended with an error.", program = program),
    }
}

/// {program} nicht gefunden.
pub fn assistant_program_not_found(program: impl std::fmt::Display) -> String {
    assistant_program_not_found_in(crate::language(), program)
}

/// [`assistant_program_not_found`] in a given language.
pub fn assistant_program_not_found_in(language: Language, program: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{program} nicht gefunden.", program = program),
        Language::English => format!("{program} not found.", program = program),
    }
}

/// Das Modell hat abgelehnt.
pub fn assistant_rejected() -> &'static str {
    assistant_rejected_in(crate::language())
}

/// [`assistant_rejected`] in a given language.
pub fn assistant_rejected_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das Modell hat abgelehnt.",
        Language::English => "The model declined.",
    }
}

/// Für dieses Gespräch läuft der Auftrag schon.
pub fn assistant_running() -> &'static str {
    assistant_running_in(crate::language())
}

/// [`assistant_running`] in a given language.
pub fn assistant_running_in(language: Language) -> &'static str {
    match language {
        Language::German => "Für dieses Gespräch läuft der Auftrag schon.",
        Language::English => "This request is already running for this conversation.",
    }
}

/// Der Dienst hat mit Fehler {status} geantwortet.
pub fn assistant_service(status: u64) -> String {
    assistant_service_in(crate::language(), status)
}

/// [`assistant_service`] in a given language.
pub fn assistant_service_in(language: Language, status: u64) -> String {
    match language {
        Language::German => format!("Der Dienst hat mit Fehler {status} geantwortet.", status = status),
        Language::English => format!("The service answered with error {status}.", status = status),
    }
}

/// Der lokale Speicher dieser App ist nicht lesbar: {reason}
pub fn assistant_store(reason: impl std::fmt::Display) -> String {
    assistant_store_in(crate::language(), reason)
}

/// [`assistant_store`] in a given language.
pub fn assistant_store_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der lokale Speicher dieser App ist nicht lesbar: {reason}", reason = reason),
        Language::English => format!("This app's local storage cannot be read: {reason}", reason = reason),
    }
}

/// Abo-Grenze erreicht. Bitte später noch einmal.
pub fn assistant_subscription_limit() -> &'static str {
    assistant_subscription_limit_in(crate::language())
}

/// [`assistant_subscription_limit`] in a given language.
pub fn assistant_subscription_limit_in(language: Language) -> &'static str {
    match language {
        Language::German => "Abo-Grenze erreicht. Bitte später noch einmal.",
        Language::English => "Subscription limit reached. Please try again later.",
    }
}

/// Das Modell hat nicht innerhalb von {seconds} Sekunden geantwortet.
pub fn assistant_timeout(seconds: u64) -> String {
    assistant_timeout_in(crate::language(), seconds)
}

/// [`assistant_timeout`] in a given language.
pub fn assistant_timeout_in(language: Language, seconds: u64) -> String {
    match language {
        Language::German => format!("Das Modell hat nicht innerhalb von {seconds} Sekunden geantwortet.", seconds = seconds),
        Language::English => format!("The model did not answer within {seconds} seconds.", seconds = seconds),
    }
}

/// Das Gespräch ist zu lang für den Assistenten ({chars} Zeichen, höchstens {limit}).
pub fn assistant_too_long(chars: u64, limit: u64) -> String {
    assistant_too_long_in(crate::language(), chars, limit)
}

/// [`assistant_too_long`] in a given language.
pub fn assistant_too_long_in(language: Language, chars: u64, limit: u64) -> String {
    match language {
        Language::German => format!("Das Gespräch ist zu lang für den Assistenten ({chars} Zeichen, höchstens {limit}).", chars = chars, limit = limit),
        Language::English => format!("The conversation is too long for the assistant ({chars} characters, at most {limit}).", chars = chars, limit = limit),
    }
}

/// Dieses Konto hat zu viele Ordner für einen Vorschlag ({count}, höchstens {limit}).
pub fn assistant_too_many_folders(count: u64, limit: u64) -> String {
    assistant_too_many_folders_in(crate::language(), count, limit)
}

/// [`assistant_too_many_folders`] in a given language.
pub fn assistant_too_many_folders_in(language: Language, count: u64, limit: u64) -> String {
    match language {
        Language::German => format!("Dieses Konto hat zu viele Ordner für einen Vorschlag ({count}, höchstens {limit}).", count = count, limit = limit),
        Language::English => format!("This account has too many folders for a suggestion ({count}, at most {limit}).", count = count, limit = limit),
    }
}

/// Zu viele Anfragen an das Modell. Bitte etwas später noch einmal.
pub fn assistant_too_many_requests() -> &'static str {
    assistant_too_many_requests_in(crate::language())
}

/// [`assistant_too_many_requests`] in a given language.
pub fn assistant_too_many_requests_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zu viele Anfragen an das Modell. Bitte etwas später noch einmal.",
        Language::English => "Too many requests to the model. Please try again a little later.",
    }
}

/// Das Modell hat seine Antwort nicht zu Ende geschrieben.
pub fn assistant_truncated() -> &'static str {
    assistant_truncated_in(crate::language())
}

/// [`assistant_truncated`] in a given language.
pub fn assistant_truncated_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das Modell hat seine Antwort nicht zu Ende geschrieben.",
        Language::English => "The model did not finish its answer.",
    }
}

/// Die Antwort des Modells ist unbrauchbar: {reason}
pub fn assistant_unusable(reason: impl std::fmt::Display) -> String {
    assistant_unusable_in(crate::language(), reason)
}

/// [`assistant_unusable`] in a given language.
pub fn assistant_unusable_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Die Antwort des Modells ist unbrauchbar: {reason}", reason = reason),
        Language::English => format!("The model's answer is unusable: {reason}", reason = reason),
    }
}

/// Anhang
///
/// File name of an attachment that has none.
pub fn attachment_fallback() -> &'static str {
    attachment_fallback_in(crate::language())
}

/// [`attachment_fallback`] in a given language.
pub fn attachment_fallback_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anhang",
        Language::English => "Attachment",
    }
}

/// Anhang-{position}
///
/// File name of the n-th attachment that has none.
pub fn attachment_numbered(position: u64) -> String {
    attachment_numbered_in(crate::language(), position)
}

/// [`attachment_numbered`] in a given language.
pub fn attachment_numbered_in(language: Language, position: u64) -> String {
    match language {
        Language::German => format!("Anhang-{position}", position = position),
        Language::English => format!("Attachment-{position}", position = position),
    }
}

/// Die Anhänge sind zusammen {size} MB groß. Mehr als {max} MB nehmen viele Mailserver nicht an — bitte eine Datei weglassen oder als Link schicken.
///
/// {size} has one decimal, with the language's decimal separator.
pub fn attachments_too_big(size: impl std::fmt::Display, max: u64) -> String {
    attachments_too_big_in(crate::language(), size, max)
}

/// [`attachments_too_big`] in a given language.
pub fn attachments_too_big_in(language: Language, size: impl std::fmt::Display, max: u64) -> String {
    match language {
        Language::German => format!("Die Anhänge sind zusammen {size} MB groß. Mehr als {max} MB nehmen viele Mailserver nicht an — bitte eine Datei weglassen oder als Link schicken.", size = size, max = max),
        Language::English => format!("The attachments are {size} MB together. Many mail servers do not accept more than {max} MB — please leave out a file or send it as a link.", size = size, max = max),
    }
}

/// 1 Mail, die du gelöscht hattest, ist wieder in „{folder}“, weil das Löschen den Server nicht erreicht hat. Bitte erneut löschen. / {count} Mails, die du gelöscht hattest, sind wieder in „{folder}“, weil das Löschen den Server nicht erreicht hat. Bitte erneut löschen.
///
/// Once, after an update: an earlier version gave such jobs up without a word (#2005).
pub fn delete_never_arrived(count: u64, folder: impl std::fmt::Display) -> String {
    delete_never_arrived_in(crate::language(), count, folder)
}

/// [`delete_never_arrived`] in a given language.
pub fn delete_never_arrived_in(language: Language, count: u64, folder: impl std::fmt::Display) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("1 Mail, die du gelöscht hattest, ist wieder in „{folder}“, weil das Löschen den Server nicht erreicht hat. Bitte erneut löschen.", folder = folder),
        (Language::German, false) => format!("{count} Mails, die du gelöscht hattest, sind wieder in „{folder}“, weil das Löschen den Server nicht erreicht hat. Bitte erneut löschen.", count = count, folder = folder),
        (Language::English, true) => format!("1 mail you had deleted is back in “{folder}” because the deletion did not reach the server. Please delete it again.", folder = folder),
        (Language::English, false) => format!("{count} mails you had deleted are back in “{folder}” because the deletion did not reach the server. Please delete them again.", count = count, folder = folder),
    }
}

/// 1 Nachricht konnte nicht gelöscht werden und bleibt in „{folder}“. {reason} / {count} Nachrichten konnten nicht gelöscht werden und bleiben in „{folder}“. {reason}
///
/// {reason} is a whole sentence, usually error_unexpected with the server's answer.
pub fn delete_refused(count: u64, folder: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    delete_refused_in(crate::language(), count, folder, reason)
}

/// [`delete_refused`] in a given language.
pub fn delete_refused_in(language: Language, count: u64, folder: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("1 Nachricht konnte nicht gelöscht werden und bleibt in „{folder}“. {reason}", folder = folder, reason = reason),
        (Language::German, false) => format!("{count} Nachrichten konnten nicht gelöscht werden und bleiben in „{folder}“. {reason}", count = count, folder = folder, reason = reason),
        (Language::English, true) => format!("1 message could not be deleted and stays in “{folder}”. {reason}", folder = folder, reason = reason),
        (Language::English, false) => format!("{count} messages could not be deleted and stay in “{folder}”. {reason}", count = count, folder = folder, reason = reason),
    }
}

/// Anmeldung abgelehnt: {reason}
pub fn error_login_rejected(reason: impl std::fmt::Display) -> String {
    error_login_rejected_in(crate::language(), reason)
}

/// [`error_login_rejected`] in a given language.
pub fn error_login_rejected_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Anmeldung abgelehnt: {reason}", reason = reason),
        Language::English => format!("Login rejected: {reason}", reason = reason),
    }
}

/// Nicht gefunden: {what}
pub fn error_not_found(what: impl std::fmt::Display) -> String {
    error_not_found_in(crate::language(), what)
}

/// [`error_not_found`] in a given language.
pub fn error_not_found_in(language: Language, what: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Nicht gefunden: {what}", what = what),
        Language::English => format!("Not found: {what}", what = what),
    }
}

/// Noch nicht gebaut: {what}
pub fn error_not_yet_built(what: impl std::fmt::Display) -> String {
    error_not_yet_built_in(crate::language(), what)
}

/// [`error_not_yet_built`] in a given language.
pub fn error_not_yet_built_in(language: Language, what: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Noch nicht gebaut: {what}", what = what),
        Language::English => format!("Not built yet: {what}", what = what),
    }
}

/// Ob die Mail rausging, ist unklar — in „Gesendet“ nicht gefunden. Beim letzten Versuch brach das Senden ab. Bitte „Trotzdem senden“ oder „Als gesendet behandeln“ wählen.
///
/// The two choices are buttons next to the message: shared keys send_anyway and treat_as_sent.
pub fn error_sending_unclear() -> &'static str {
    error_sending_unclear_in(crate::language())
}

/// [`error_sending_unclear`] in a given language.
pub fn error_sending_unclear_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ob die Mail rausging, ist unklar — in „Gesendet“ nicht gefunden. Beim letzten Versuch brach das Senden ab. Bitte „Trotzdem senden“ oder „Als gesendet behandeln“ wählen.",
        Language::English => "Whether the mail went out is unclear — it is not in “Sent”. The last attempt to send broke off. Please choose “Send anyway” or “Treat as sent”.",
    }
}

/// Lokaler Speicher: {reason}
pub fn error_store(reason: impl std::fmt::Display) -> String {
    error_store_in(crate::language(), reason)
}

/// [`error_store`] in a given language.
pub fn error_store_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Lokaler Speicher: {reason}", reason = reason),
        Language::English => format!("Local storage: {reason}", reason = reason),
    }
}

/// Unerwartete Antwort vom Server: {reason}
pub fn error_unexpected(reason: impl std::fmt::Display) -> String {
    error_unexpected_in(crate::language(), reason)
}

/// [`error_unexpected`] in a given language.
pub fn error_unexpected_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Unerwartete Antwort vom Server: {reason}", reason = reason),
        Language::English => format!("Unexpected response from the server: {reason}", reason = reason),
    }
}

/// Postfach nicht erreichbar: {reason}
pub fn error_unreachable(reason: impl std::fmt::Display) -> String {
    error_unreachable_in(crate::language(), reason)
}

/// [`error_unreachable`] in a given language.
pub fn error_unreachable_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Postfach nicht erreichbar: {reason}", reason = reason),
        Language::English => format!("Mailbox unreachable: {reason}", reason = reason),
    }
}

/// Archiv
pub fn folder_archive() -> &'static str {
    folder_archive_in(crate::language())
}

/// [`folder_archive`] in a given language.
pub fn folder_archive_in(language: Language) -> &'static str {
    match language {
        Language::German => "Archiv",
        Language::English => "Archive",
    }
}

/// Entwürfe
pub fn folder_drafts() -> &'static str {
    folder_drafts_in(crate::language())
}

/// [`folder_drafts`] in a given language.
pub fn folder_drafts_in(language: Language) -> &'static str {
    match language {
        Language::German => "Entwürfe",
        Language::English => "Drafts",
    }
}

/// Posteingang
pub fn folder_inbox() -> &'static str {
    folder_inbox_in(crate::language())
}

/// [`folder_inbox`] in a given language.
pub fn folder_inbox_in(language: Language) -> &'static str {
    match language {
        Language::German => "Posteingang",
        Language::English => "Inbox",
    }
}

/// Der Ordner {path} wurde auf dem Server neu aufgebaut und deshalb vollständig neu geladen.
pub fn folder_rebuilt(path: impl std::fmt::Display) -> String {
    folder_rebuilt_in(crate::language(), path)
}

/// [`folder_rebuilt`] in a given language.
pub fn folder_rebuilt_in(language: Language, path: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Ordner {path} wurde auf dem Server neu aufgebaut und deshalb vollständig neu geladen.", path = path),
        Language::English => format!("The folder {path} was rebuilt on the server and has therefore been loaded again completely.", path = path),
    }
}

/// Gesendet
pub fn folder_sent() -> &'static str {
    folder_sent_in(crate::language())
}

/// [`folder_sent`] in a given language.
pub fn folder_sent_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gesendet",
        Language::English => "Sent",
    }
}

/// Schlummern
///
/// Only the displayed name. The folder on the server stays “Schlummern” in every language.
pub fn folder_snoozed() -> &'static str {
    folder_snoozed_in(crate::language())
}

/// [`folder_snoozed`] in a given language.
pub fn folder_snoozed_in(language: Language) -> &'static str {
    match language {
        Language::German => "Schlummern",
        Language::English => "Snoozed",
    }
}

/// Spam
pub fn folder_spam() -> &'static str {
    folder_spam_in(crate::language())
}

/// [`folder_spam`] in a given language.
pub fn folder_spam_in(language: Language) -> &'static str {
    match language {
        Language::German => "Spam",
        Language::English => "Spam",
    }
}

/// Papierkorb
pub fn folder_trash() -> &'static str {
    folder_trash_in(crate::language())
}

/// [`folder_trash`] in a given language.
pub fn folder_trash_in(language: Language) -> &'static str {
    match language {
        Language::German => "Papierkorb",
        Language::English => "Trash",
    }
}

/// Bild
///
/// Stands in brackets in the plain text of a mail where an image without alt text was.
pub fn image_placeholder() -> &'static str {
    image_placeholder_in(crate::language())
}

/// [`image_placeholder`] in a given language.
pub fn image_placeholder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bild",
        Language::English => "Image",
    }
}

/// „{file_name}“ hat keine Bildgröße.
pub fn image_without_size(file_name: impl std::fmt::Display) -> String {
    image_without_size_in(crate::language(), file_name)
}

/// [`image_without_size`] in a given language.
pub fn image_without_size_in(language: Language, file_name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{file_name}“ hat keine Bildgröße.", file_name = file_name),
        Language::English => format!("“{file_name}” has no image size.", file_name = file_name),
    }
}

/// „{file_name}“ ist {size} MB groß. Ein Bild im Text darf höchstens {max} MB haben — größere bitte als Anhang.
pub fn inline_image_too_big(file_name: impl std::fmt::Display, size: u64, max: u64) -> String {
    inline_image_too_big_in(crate::language(), file_name, size, max)
}

/// [`inline_image_too_big`] in a given language.
pub fn inline_image_too_big_in(language: Language, file_name: impl std::fmt::Display, size: u64, max: u64) -> String {
    match language {
        Language::German => format!("„{file_name}“ ist {size} MB groß. Ein Bild im Text darf höchstens {max} MB haben — größere bitte als Anhang.", file_name = file_name, size = size, max = max),
        Language::English => format!("“{file_name}” is {size} MB. An image in the text may be at most {max} MB — please attach larger ones.", file_name = file_name, size = size, max = max),
    }
}

/// „{file_name}“ ist kein PNG-, JPEG- oder GIF-Bild. Andere Formate zeigen viele Mailprogramme nicht.
pub fn inline_image_wrong_format(file_name: impl std::fmt::Display) -> String {
    inline_image_wrong_format_in(crate::language(), file_name)
}

/// [`inline_image_wrong_format`] in a given language.
pub fn inline_image_wrong_format_in(language: Language, file_name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{file_name}“ ist kein PNG-, JPEG- oder GIF-Bild. Andere Formate zeigen viele Mailprogramme nicht.", file_name = file_name),
        Language::English => format!("“{file_name}” is not a PNG, JPEG or GIF image. Many mail programs do not show other formats.", file_name = file_name),
    }
}

/// Die Anmeldung wurde abgebrochen.
pub fn login_cancelled() -> &'static str {
    login_cancelled_in(crate::language())
}

/// [`login_cancelled`] in a given language.
pub fn login_cancelled_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Anmeldung wurde abgebrochen.",
        Language::English => "The login was cancelled.",
    }
}

/// Aus dem Browser kam keine Antwort. Bitte noch einmal versuchen.
pub fn login_no_answer() -> &'static str {
    login_no_answer_in(crate::language())
}

/// [`login_no_answer`] in a given language.
pub fn login_no_answer_in(language: Language) -> &'static str {
    match language {
        Language::German => "Aus dem Browser kam keine Antwort. Bitte noch einmal versuchen.",
        Language::English => "No answer came from the browser. Please try again.",
    }
}

/// Kein freier Port für die Rückkehr aus dem Browser: {error}
pub fn login_no_free_port(error: impl std::fmt::Display) -> String {
    login_no_free_port_in(crate::language(), error)
}

/// [`login_no_free_port`] in a given language.
pub fn login_no_free_port_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Kein freier Port für die Rückkehr aus dem Browser: {error}", error = error),
        Language::English => format!("No free port for the return from the browser: {error}", error = error),
    }
}

/// {provider} hat keinen dauerhaften Zugriff erteilt. Bitte noch einmal anmelden.
pub fn login_no_offline_access(provider: impl std::fmt::Display) -> String {
    login_no_offline_access_in(crate::language(), provider)
}

/// [`login_no_offline_access`] in a given language.
pub fn login_no_offline_access_in(language: Language, provider: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{provider} hat keinen dauerhaften Zugriff erteilt. Bitte noch einmal anmelden.", provider = provider),
        Language::English => format!("{provider} did not grant lasting access. Please log in once more.", provider = provider),
    }
}

/// Im Browser wurde {signed_in} angemeldet, dieses Konto gehört aber zu {account}. Bitte mit {account} anmelden — oder für {signed_in} ein neues Konto hinzufügen.
pub fn login_other_account(signed_in: impl std::fmt::Display, account: impl std::fmt::Display) -> String {
    login_other_account_in(crate::language(), signed_in, account)
}

/// [`login_other_account`] in a given language.
pub fn login_other_account_in(language: Language, signed_in: impl std::fmt::Display, account: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Im Browser wurde {signed_in} angemeldet, dieses Konto gehört aber zu {account}. Bitte mit {account} anmelden — oder für {signed_in} ein neues Konto hinzufügen.", signed_in = signed_in, account = account),
        Language::English => format!("{signed_in} was logged in in the browser, but this account belongs to {account}. Please log in with {account} — or add a new account for {signed_in}.", signed_in = signed_in, account = account),
    }
}

/// Zurück zu RustyMail
///
/// Heading and link of the page the browser shows after a login.
pub fn login_page_back() -> &'static str {
    login_page_back_in(crate::language())
}

/// [`login_page_back`] in a given language.
pub fn login_page_back_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zurück zu RustyMail",
        Language::English => "Back to RustyMail",
    }
}

/// Dort geht es weiter. Dieses Fenster kannst du schließen.
pub fn login_page_continue() -> &'static str {
    login_page_continue_in(crate::language())
}

/// [`login_page_continue`] in a given language.
pub fn login_page_continue_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dort geht es weiter. Dieses Fenster kannst du schließen.",
        Language::English => "Continue there. You can close this window.",
    }
}

/// Angemeldet
pub fn login_page_signed_in() -> &'static str {
    login_page_signed_in_in(crate::language())
}

/// [`login_page_signed_in`] in a given language.
pub fn login_page_signed_in_in(language: Language) -> &'static str {
    match language {
        Language::German => "Angemeldet",
        Language::English => "Logged in",
    }
}

/// Die Anmeldung mit {provider} ist in dieser Fassung noch nicht eingerichtet: RustyMail ist bei {provider} noch nicht registriert.
pub fn login_provider_not_set_up(provider: impl std::fmt::Display) -> String {
    login_provider_not_set_up_in(crate::language(), provider)
}

/// [`login_provider_not_set_up`] in a given language.
pub fn login_provider_not_set_up_in(language: Language, provider: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Die Anmeldung mit {provider} ist in dieser Fassung noch nicht eingerichtet: RustyMail ist bei {provider} noch nicht registriert.", provider = provider),
        Language::English => format!("Login with {provider} is not set up in this version yet: RustyMail is not registered with {provider} yet.", provider = provider),
    }
}

/// Der Zugriff auf dieses Konto ist abgelaufen oder wurde widerrufen. Bitte neu anmelden.
pub fn login_required() -> &'static str {
    login_required_in(crate::language())
}

/// [`login_required`] in a given language.
pub fn login_required_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Zugriff auf dieses Konto ist abgelaufen oder wurde widerrufen. Bitte neu anmelden.",
        Language::English => "Access to this account has expired or was revoked. Please log in again.",
    }
}

/// Die Rückkehr aus dem Browser ist nicht zu hören: {error}
pub fn login_return_unheard(error: impl std::fmt::Display) -> String {
    login_return_unheard_in(crate::language(), error)
}

/// [`login_return_unheard`] in a given language.
pub fn login_return_unheard_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Die Rückkehr aus dem Browser ist nicht zu hören: {error}", error = error),
        Language::English => format!("The return from the browser cannot be received: {error}", error = error),
    }
}

/// Diese Rückkehr gehört zu keiner laufenden Anmeldung. Bitte neu beginnen.
pub fn login_return_unknown() -> &'static str {
    login_return_unknown_in(crate::language())
}

/// [`login_return_unknown`] in a given language.
pub fn login_return_unknown_in(language: Language) -> &'static str {
    match language {
        Language::German => "Diese Rückkehr gehört zu keiner laufenden Anmeldung. Bitte neu beginnen.",
        Language::English => "This return does not belong to a login in progress. Please start again.",
    }
}

/// Diese Mail wird gerade gesendet.
pub fn mail_being_sent() -> &'static str {
    mail_being_sent_in(crate::language())
}

/// [`mail_being_sent`] in a given language.
pub fn mail_being_sent_in(language: Language) -> &'static str {
    match language {
        Language::German => "Diese Mail wird gerade gesendet.",
        Language::English => "This mail is being sent right now.",
    }
}

/// Die Mail hat noch keinen Empfänger.
pub fn mail_no_recipient() -> &'static str {
    mail_no_recipient_in(crate::language())
}

/// [`mail_no_recipient`] in a given language.
pub fn mail_no_recipient_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Mail hat noch keinen Empfänger.",
        Language::English => "The mail has no recipient yet.",
    }
}

/// Zwischen zwei Konten lässt sich nichts verschieben.
pub fn move_between_accounts() -> &'static str {
    move_between_accounts_in(crate::language())
}

/// [`move_between_accounts`] in a given language.
pub fn move_between_accounts_in(language: Language) -> &'static str {
    match language {
        Language::German => "Zwischen zwei Konten lässt sich nichts verschieben.",
        Language::English => "Nothing can be moved between two accounts.",
    }
}

/// 1 Mail, die du nach „{target}“ verschoben hattest, ist wieder in „{folder}“, weil das Verschieben den Server nicht erreicht hat. Bitte erneut verschieben. / {count} Mails, die du nach „{target}“ verschoben hattest, sind wieder in „{folder}“, weil das Verschieben den Server nicht erreicht hat. Bitte erneut verschieben.
pub fn move_never_arrived(count: u64, target: impl std::fmt::Display, folder: impl std::fmt::Display) -> String {
    move_never_arrived_in(crate::language(), count, target, folder)
}

/// [`move_never_arrived`] in a given language.
pub fn move_never_arrived_in(language: Language, count: u64, target: impl std::fmt::Display, folder: impl std::fmt::Display) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("1 Mail, die du nach „{target}“ verschoben hattest, ist wieder in „{folder}“, weil das Verschieben den Server nicht erreicht hat. Bitte erneut verschieben.", target = target, folder = folder),
        (Language::German, false) => format!("{count} Mails, die du nach „{target}“ verschoben hattest, sind wieder in „{folder}“, weil das Verschieben den Server nicht erreicht hat. Bitte erneut verschieben.", count = count, target = target, folder = folder),
        (Language::English, true) => format!("1 mail you had moved to “{target}” is back in “{folder}” because the move did not reach the server. Please move it again.", target = target, folder = folder),
        (Language::English, false) => format!("{count} mails you had moved to “{target}” are back in “{folder}” because the move did not reach the server. Please move them again.", count = count, target = target, folder = folder),
    }
}

/// 1 Nachricht konnte nicht nach „{target}“ verschoben werden und bleibt in „{folder}“. {reason} / {count} Nachrichten konnten nicht nach „{target}“ verschoben werden und bleiben in „{folder}“. {reason}
pub fn move_refused(count: u64, target: impl std::fmt::Display, folder: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    move_refused_in(crate::language(), count, target, folder, reason)
}

/// [`move_refused`] in a given language.
pub fn move_refused_in(language: Language, count: u64, target: impl std::fmt::Display, folder: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    match (language, count == 1) {
        (Language::German, true) => format!("1 Nachricht konnte nicht nach „{target}“ verschoben werden und bleibt in „{folder}“. {reason}", target = target, folder = folder, reason = reason),
        (Language::German, false) => format!("{count} Nachrichten konnten nicht nach „{target}“ verschoben werden und bleiben in „{folder}“. {reason}", count = count, target = target, folder = folder, reason = reason),
        (Language::English, true) => format!("1 message could not be moved to “{target}” and stays in “{folder}”. {reason}", target = target, folder = folder, reason = reason),
        (Language::English, false) => format!("{count} messages could not be moved to “{target}” and stay in “{folder}”. {reason}", count = count, target = target, folder = folder, reason = reason),
    }
}

/// Das liegt schon in diesem Ordner.
pub fn move_same_folder() -> &'static str {
    move_same_folder_in(crate::language())
}

/// [`move_same_folder`] in a given language.
pub fn move_same_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das liegt schon in diesem Ordner.",
        Language::English => "That is already in this folder.",
    }
}

/// (ohne Empfänger)
pub fn no_recipient() -> &'static str {
    no_recipient_in(crate::language())
}

/// [`no_recipient`] in a given language.
pub fn no_recipient_in(language: Language) -> &'static str {
    match language {
        Language::German => "(ohne Empfänger)",
        Language::English => "(no recipient)",
    }
}

/// (ohne Betreff)
pub fn no_subject() -> &'static str {
    no_subject_in(crate::language())
}

/// [`no_subject`] in a given language.
pub fn no_subject_in(language: Language) -> &'static str {
    match language {
        Language::German => "(ohne Betreff)",
        Language::English => "(no subject)",
    }
}

/// „{sender}“ ist keine Absenderadresse.
pub fn not_a_sender_address(sender: impl std::fmt::Display) -> String {
    not_a_sender_address_in(crate::language(), sender)
}

/// [`not_a_sender_address`] in a given language.
pub fn not_a_sender_address_in(language: Language, sender: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{sender}“ ist keine Absenderadresse.", sender = sender),
        Language::English => format!("“{sender}” is not a sender address.", sender = sender),
    }
}

/// „{piece}“ ist keine E-Mail-Adresse.
pub fn not_an_address(piece: impl std::fmt::Display) -> String {
    not_an_address_in(crate::language(), piece)
}

/// [`not_an_address`] in a given language.
pub fn not_an_address_in(language: Language, piece: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{piece}“ ist keine E-Mail-Adresse.", piece = piece),
        Language::English => format!("“{piece}” is not an email address.", piece = piece),
    }
}

/// Nur der Papierkorb lässt sich leeren.
pub fn only_the_trash_can_be_emptied() -> &'static str {
    only_the_trash_can_be_emptied_in(crate::language())
}

/// [`only_the_trash_can_be_emptied`] in a given language.
pub fn only_the_trash_can_be_emptied_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nur der Papierkorb lässt sich leeren.",
        Language::English => "Only the trash can be emptied.",
    }
}

/// Wegräumen geht nur ins Archiv oder in den Papierkorb.
pub fn put_away_archive_or_trash() -> &'static str {
    put_away_archive_or_trash_in(crate::language())
}

/// [`put_away_archive_or_trash`] in a given language.
pub fn put_away_archive_or_trash_in(language: Language) -> &'static str {
    match language {
        Language::German => "Wegräumen geht nur ins Archiv oder in den Papierkorb.",
        Language::English => "Putting away only works into the archive or the trash.",
    }
}

/// Verbindungsdaten nicht schreibbar: {error}
pub fn reason_access_not_writable(error: impl std::fmt::Display) -> String {
    reason_access_not_writable_in(crate::language(), error)
}

/// [`reason_access_not_writable`] in a given language.
pub fn reason_access_not_writable_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Verbindungsdaten nicht schreibbar: {error}", error = error),
        Language::English => format!("Connection details cannot be written: {error}", error = error),
    }
}

/// Verbindungsdaten unlesbar: {error}
pub fn reason_access_unreadable(error: impl std::fmt::Display) -> String {
    reason_access_unreadable_in(crate::language(), error)
}

/// [`reason_access_unreadable`] in a given language.
pub fn reason_access_unreadable_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Verbindungsdaten unlesbar: {error}", error = error),
        Language::English => format!("Connection details unreadable: {error}", error = error),
    }
}

/// {path}: keine Kopfzeilen zu Mails, die der Server nennt
pub fn reason_backfill_no_headers(path: impl std::fmt::Display) -> String {
    reason_backfill_no_headers_in(crate::language(), path)
}

/// [`reason_backfill_no_headers`] in a given language.
pub fn reason_backfill_no_headers_in(language: Language, path: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{path}: keine Kopfzeilen zu Mails, die der Server nennt", path = path),
        Language::English => format!("{path}: no headers for mails the server names", path = path),
    }
}

/// der Kern ist beendet
pub fn reason_core_ended() -> &'static str {
    reason_core_ended_in(crate::language())
}

/// [`reason_core_ended`] in a given language.
pub fn reason_core_ended_in(language: Language) -> &'static str {
    match language {
        Language::German => "der Kern ist beendet",
        Language::English => "the core has ended",
    }
}

/// {dir} ist nicht anlegbar: {error}
pub fn reason_dir_not_creatable(dir: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    reason_dir_not_creatable_in(crate::language(), dir, error)
}

/// [`reason_dir_not_creatable`] in a given language.
pub fn reason_dir_not_creatable_in(language: Language, dir: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{dir} ist nicht anlegbar: {error}", dir = dir, error = error),
        Language::English => format!("{dir} cannot be created: {error}", dir = dir, error = error),
    }
}

/// Entwurf {id} ist nicht zerlegbar
pub fn reason_draft_unparsable(id: impl std::fmt::Display) -> String {
    reason_draft_unparsable_in(crate::language(), id)
}

/// [`reason_draft_unparsable`] in a given language.
pub fn reason_draft_unparsable_in(language: Language, id: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Entwurf {id} ist nicht zerlegbar", id = id),
        Language::English => format!("Draft {id} cannot be parsed", id = id),
    }
}

/// der Ordner steht nicht in der Liste
pub fn reason_folder_not_listed() -> &'static str {
    reason_folder_not_listed_in(crate::language())
}

/// [`reason_folder_not_listed`] in a given language.
pub fn reason_folder_not_listed_in(language: Language) -> &'static str {
    match language {
        Language::German => "der Ordner steht nicht in der Liste",
        Language::English => "the folder is not in the list",
    }
}

/// Auftrag nicht schreibbar: {error}
pub fn reason_job_not_writable(error: impl std::fmt::Display) -> String {
    reason_job_not_writable_in(crate::language(), error)
}

/// [`reason_job_not_writable`] in a given language.
pub fn reason_job_not_writable_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Auftrag nicht schreibbar: {error}", error = error),
        Language::English => format!("Job cannot be written: {error}", error = error),
    }
}

/// Auftrag unlesbar: {error}
pub fn reason_job_unreadable(error: impl std::fmt::Display) -> String {
    reason_job_unreadable_in(crate::language(), error)
}

/// [`reason_job_unreadable`] in a given language.
pub fn reason_job_unreadable_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Auftrag unlesbar: {error}", error = error),
        Language::English => format!("Job unreadable: {error}", error = error),
    }
}

/// Sperre vergiftet — ein voriger Zugriff ist abgebrochen
pub fn reason_lock_poisoned() -> &'static str {
    reason_lock_poisoned_in(crate::language())
}

/// [`reason_lock_poisoned`] in a given language.
pub fn reason_lock_poisoned_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sperre vergiftet — ein voriger Zugriff ist abgebrochen",
        Language::English => "lock poisoned — an earlier access broke off",
    }
}

/// Sperre der Verbindungen vergiftet
pub fn reason_lock_poisoned_connections() -> &'static str {
    reason_lock_poisoned_connections_in(crate::language())
}

/// [`reason_lock_poisoned_connections`] in a given language.
pub fn reason_lock_poisoned_connections_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sperre der Verbindungen vergiftet",
        Language::English => "lock of the connections poisoned",
    }
}

/// Sperre der Anmeldungen vergiftet
pub fn reason_lock_poisoned_logins() -> &'static str {
    reason_lock_poisoned_logins_in(crate::language())
}

/// [`reason_lock_poisoned_logins`] in a given language.
pub fn reason_lock_poisoned_logins_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sperre der Anmeldungen vergiftet",
        Language::English => "lock of the logins poisoned",
    }
}

/// Sperre des Rückwegs vergiftet
pub fn reason_lock_poisoned_return() -> &'static str {
    reason_lock_poisoned_return_in(crate::language())
}

/// [`reason_lock_poisoned_return`] in a given language.
pub fn reason_lock_poisoned_return_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sperre des Rückwegs vergiftet",
        Language::English => "lock of the return path poisoned",
    }
}

/// Sperre der Abgleiche vergiftet
pub fn reason_lock_poisoned_syncs() -> &'static str {
    reason_lock_poisoned_syncs_in(crate::language())
}

/// [`reason_lock_poisoned_syncs`] in a given language.
pub fn reason_lock_poisoned_syncs_in(language: Language) -> &'static str {
    match language {
        Language::German => "Sperre der Abgleiche vergiftet",
        Language::English => "lock of the syncs poisoned",
    }
}

/// Nachricht {id} ist nicht zerlegbar
pub fn reason_message_unparsable(id: impl std::fmt::Display) -> String {
    reason_message_unparsable_in(crate::language(), id)
}

/// [`reason_message_unparsable`] in a given language.
pub fn reason_message_unparsable_in(language: Language, id: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Nachricht {id} ist nicht zerlegbar", id = id),
        Language::English => format!("Message {id} cannot be parsed", id = id),
    }
}

/// für Ollama ist kein Modell gewählt
pub fn reason_no_ollama_model() -> &'static str {
    reason_no_ollama_model_in(crate::language())
}

/// [`reason_no_ollama_model`] in a given language.
pub fn reason_no_ollama_model_in(language: Language) -> &'static str {
    match language {
        Language::German => "für Ollama ist kein Modell gewählt",
        Language::English => "no model is chosen for Ollama",
    }
}

/// kein Geheimnis im Tresor — Konto neu anmelden
pub fn reason_no_secret() -> &'static str {
    reason_no_secret_in(crate::language())
}

/// [`reason_no_secret`] in a given language.
pub fn reason_no_secret_in(language: Language) -> &'static str {
    match language {
        Language::German => "kein Geheimnis im Tresor — Konto neu anmelden",
        Language::English => "no secret in the keyring — log the account in again",
    }
}

/// kein Token im Tresor
pub fn reason_no_token() -> &'static str {
    reason_no_token_in(crate::language())
}

/// [`reason_no_token`] in a given language.
pub fn reason_no_token_in(language: Language) -> &'static str {
    match language {
        Language::German => "kein Token im Tresor",
        Language::English => "no token in the keyring",
    }
}

/// die Nachricht, auf die geantwortet werden soll, ist nicht mehr im Gespräch
pub fn reason_reply_target_gone() -> &'static str {
    reason_reply_target_gone_in(crate::language())
}

/// [`reason_reply_target_gone`] in a given language.
pub fn reason_reply_target_gone_in(language: Language) -> &'static str {
    match language {
        Language::German => "die Nachricht, auf die geantwortet werden soll, ist nicht mehr im Gespräch",
        Language::English => "the message to reply to is no longer in the conversation",
    }
}

/// Claude per Abo gibt es nur am Rechner
pub fn reason_subscription_desktop_only() -> &'static str {
    reason_subscription_desktop_only_in(crate::language())
}

/// [`reason_subscription_desktop_only`] in a given language.
pub fn reason_subscription_desktop_only_in(language: Language) -> &'static str {
    match language {
        Language::German => "Claude per Abo gibt es nur am Rechner",
        Language::English => "Claude by subscription is only available on a computer",
    }
}

/// {count} Bild(er) von fremden Servern nicht übernommen — bitte als Datei einfügen.
pub fn remote_images_not_taken(count: u64) -> String {
    remote_images_not_taken_in(crate::language(), count)
}

/// [`remote_images_not_taken`] in a given language.
pub fn remote_images_not_taken_in(language: Language, count: u64) -> String {
    match language {
        Language::German => format!("{count} Bild(er) von fremden Servern nicht übernommen — bitte als Datei einfügen.", count = count),
        Language::English => format!("{count} image(s) from remote servers not taken over — please insert them as files.", count = count),
    }
}

/// Vielleicht schon gesendet — beim Senden abgebrochen
pub fn sending_unclear_preview() -> &'static str {
    sending_unclear_preview_in(crate::language())
}

/// [`sending_unclear_preview`] in a given language.
pub fn sending_unclear_preview_in(language: Language) -> &'static str {
    match language {
        Language::German => "Vielleicht schon gesendet — beim Senden abgebrochen",
        Language::English => "Maybe already sent — sending broke off",
    }
}

/// Die Mail ist unterwegs, aber die Kopie in „Gesendet“ konnte nicht abgelegt werden: {error}
pub fn sent_copy_failed(error: impl std::fmt::Display) -> String {
    sent_copy_failed_in(crate::language(), error)
}

/// [`sent_copy_failed`] in a given language.
pub fn sent_copy_failed_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Die Mail ist unterwegs, aber die Kopie in „Gesendet“ konnte nicht abgelegt werden: {error}", error = error),
        Language::English => format!("The mail is on its way, but its copy could not be put in “Sent”: {error}", error = error),
    }
}

/// Die Mail ist gesendet, ihr Entwurf ließ sich aber nicht entfernen. Bitte nicht noch einmal senden.
pub fn sent_draft_not_removed() -> &'static str {
    sent_draft_not_removed_in(crate::language())
}

/// [`sent_draft_not_removed`] in a given language.
pub fn sent_draft_not_removed_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Mail ist gesendet, ihr Entwurf ließ sich aber nicht entfernen. Bitte nicht noch einmal senden.",
        Language::English => "The mail has been sent, but its draft could not be removed. Please do not send it again.",
    }
}

/// Beim Bereinigen entfernt: {removed}. Empfänger blockieren so etwas ohnehin.
pub fn signature_cleaned(removed: impl std::fmt::Display) -> String {
    signature_cleaned_in(crate::language(), removed)
}

/// [`signature_cleaned`] in a given language.
pub fn signature_cleaned_in(language: Language, removed: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Beim Bereinigen entfernt: {removed}. Empfänger blockieren so etwas ohnehin.", removed = removed),
        Language::English => format!("Removed while cleaning: {removed}. Recipients block such things anyway.", removed = removed),
    }
}

/// Das HTML ist zu groß für eine Signatur.
pub fn signature_html_too_big() -> &'static str {
    signature_html_too_big_in(crate::language())
}

/// [`signature_html_too_big`] in a given language.
pub fn signature_html_too_big_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das HTML ist zu groß für eine Signatur.",
        Language::English => "The HTML is too big for a signature.",
    }
}

/// {address}: nicht geladen ({error})
pub fn signature_image_not_loaded(address: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    signature_image_not_loaded_in(crate::language(), address, error)
}

/// [`signature_image_not_loaded`] in a given language.
pub fn signature_image_not_loaded_in(language: Language, address: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{address}: nicht geladen ({error})", address = address, error = error),
        Language::English => format!("{address}: not loaded ({error})", address = address, error = error),
    }
}

/// Ein eingebettetes Bild wurde entfernt: {error}
pub fn signature_image_removed(error: impl std::fmt::Display) -> String {
    signature_image_removed_in(crate::language(), error)
}

/// [`signature_image_removed`] in a given language.
pub fn signature_image_removed_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Ein eingebettetes Bild wurde entfernt: {error}", error = error),
        Language::English => format!("An embedded image was removed: {error}", error = error),
    }
}

/// „{file_name}“ ist {size} KB groß. Ein Bild in der Signatur darf höchstens {max} KB haben — sie geht mit jeder Mail mit. Bitte verkleinern.
pub fn signature_image_too_big(file_name: impl std::fmt::Display, size: u64, max: u64) -> String {
    signature_image_too_big_in(crate::language(), file_name, size, max)
}

/// [`signature_image_too_big`] in a given language.
pub fn signature_image_too_big_in(language: Language, file_name: impl std::fmt::Display, size: u64, max: u64) -> String {
    match language {
        Language::German => format!("„{file_name}“ ist {size} KB groß. Ein Bild in der Signatur darf höchstens {max} KB haben — sie geht mit jeder Mail mit. Bitte verkleinern.", file_name = file_name, size = size, max = max),
        Language::English => format!("“{file_name}” is {size} KB. An image in the signature may be at most {max} KB — it goes along with every mail. Please make it smaller.", file_name = file_name, size = size, max = max),
    }
}

/// „{file_name}“ ist {width} × {height} Pixel groß. Für eine Signatur genügen wenige hundert; höchstens {max} Pixel je Seite. Bitte verkleinern.
pub fn signature_image_too_many_pixels(file_name: impl std::fmt::Display, width: u64, height: u64, max: u64) -> String {
    signature_image_too_many_pixels_in(crate::language(), file_name, width, height, max)
}

/// [`signature_image_too_many_pixels`] in a given language.
pub fn signature_image_too_many_pixels_in(language: Language, file_name: impl std::fmt::Display, width: u64, height: u64, max: u64) -> String {
    match language {
        Language::German => format!("„{file_name}“ ist {width} × {height} Pixel groß. Für eine Signatur genügen wenige hundert; höchstens {max} Pixel je Seite. Bitte verkleinern.", file_name = file_name, width = width, height = height, max = max),
        Language::English => format!("“{file_name}” is {width} × {height} pixels. A few hundred are enough for a signature; at most {max} pixels per side. Please make it smaller.", file_name = file_name, width = width, height = height, max = max),
    }
}

/// Ein eingebettetes Bild war unlesbar und wurde entfernt.
pub fn signature_image_unreadable() -> &'static str {
    signature_image_unreadable_in(crate::language())
}

/// [`signature_image_unreadable`] in a given language.
pub fn signature_image_unreadable_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ein eingebettetes Bild war unlesbar und wurde entfernt.",
        Language::English => "An embedded image was unreadable and has been removed.",
    }
}

/// „{file_name}“ ist kein PNG-, JPEG- oder GIF-Bild. Andere Formate (SVG, WebP, HEIC) zeigen viele Mailprogramme nicht an.
pub fn signature_image_wrong_format(file_name: impl std::fmt::Display) -> String {
    signature_image_wrong_format_in(crate::language(), file_name)
}

/// [`signature_image_wrong_format`] in a given language.
pub fn signature_image_wrong_format_in(language: Language, file_name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{file_name}“ ist kein PNG-, JPEG- oder GIF-Bild. Andere Formate (SVG, WebP, HEIC) zeigen viele Mailprogramme nicht an.", file_name = file_name),
        Language::English => format!("“{file_name}” is not a PNG, JPEG or GIF image. Many mail programs do not show other formats (SVG, WebP, HEIC).", file_name = file_name),
    }
}

/// 1 Bild eingebettet. / {count} Bilder eingebettet.
pub fn signature_images_embedded(count: u64) -> String {
    signature_images_embedded_in(crate::language(), count)
}

/// [`signature_images_embedded`] in a given language.
pub fn signature_images_embedded_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => "1 Bild eingebettet.".to_owned(),
        (Language::German, false) => format!("{count} Bilder eingebettet.", count = count),
        (Language::English, true) => "1 image embedded.".to_owned(),
        (Language::English, false) => format!("{count} images embedded.", count = count),
    }
}

/// {count} Bild(er) mit einer Quelle, die beim Empfänger nicht funktioniert (Datei auf diesem Rechner, relativer Pfad), entfernt. Bitte über „Bild einfügen“ neu einfügen.
///
/// “Insert image” is the button insert_image (shared).
pub fn signature_images_unusable_source(count: u64) -> String {
    signature_images_unusable_source_in(crate::language(), count)
}

/// [`signature_images_unusable_source`] in a given language.
pub fn signature_images_unusable_source_in(language: Language, count: u64) -> String {
    match language {
        Language::German => format!("{count} Bild(er) mit einer Quelle, die beim Empfänger nicht funktioniert (Datei auf diesem Rechner, relativer Pfad), entfernt. Bitte über „Bild einfügen“ neu einfügen.", count = count),
        Language::English => format!("{count} image(s) with a source that does not work for the recipient (file on this computer, relative path) removed. Please insert them again with “Insert image”.", count = count),
    }
}

/// CSS-Ausdrücke und festgesetzte Positionen
pub fn signature_removed_dangerous_css() -> &'static str {
    signature_removed_dangerous_css_in(crate::language())
}

/// [`signature_removed_dangerous_css`] in a given language.
pub fn signature_removed_dangerous_css_in(language: Language) -> &'static str {
    match language {
        Language::German => "CSS-Ausdrücke und festgesetzte Positionen",
        Language::English => "CSS expressions and fixed positions",
    }
}

/// Verweise auf fremdes CSS oder Hintergrundbilder
pub fn signature_removed_remote_css() -> &'static str {
    signature_removed_remote_css_in(crate::language())
}

/// [`signature_removed_remote_css`] in a given language.
pub fn signature_removed_remote_css_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verweise auf fremdes CSS oder Hintergrundbilder",
        Language::English => "links to remote CSS or background images",
    }
}

/// Skripte, Formulare, Rahmen oder Ereignis-Attribute
pub fn signature_removed_scripts() -> &'static str {
    signature_removed_scripts_in(crate::language())
}

/// [`signature_removed_scripts`] in a given language.
pub fn signature_removed_scripts_in(language: Language) -> &'static str {
    match language {
        Language::German => "Skripte, Formulare, Rahmen oder Ereignis-Attribute",
        Language::English => "scripts, forms, frames or event attributes",
    }
}

/// Stilblöcke (<style>)
pub fn signature_removed_style() -> &'static str {
    signature_removed_style_in(crate::language())
}

/// [`signature_removed_style`] in a given language.
pub fn signature_removed_style_in(language: Language) -> &'static str {
    match language {
        Language::German => "Stilblöcke (<style>)",
        Language::English => "style blocks (<style>)",
    }
}

/// Die Signatur ist {size} KB groß. Mehr als {max} KB braucht keine Signatur.
pub fn signature_too_big(size: u64, max: u64) -> String {
    signature_too_big_in(crate::language(), size, max)
}

/// [`signature_too_big`] in a given language.
pub fn signature_too_big_in(language: Language, size: u64, max: u64) -> String {
    match language {
        Language::German => format!("Die Signatur ist {size} KB groß. Mehr als {max} KB braucht keine Signatur.", size = size, max = max),
        Language::English => format!("The signature is {size} KB. No signature needs more than {max} KB.", size = size, max = max),
    }
}

/// Das HTML ist nach dem Bereinigen {size} KB groß. Mehr als {max} KB braucht keine Signatur.
pub fn signature_too_big_after_cleaning(size: u64, max: u64) -> String {
    signature_too_big_after_cleaning_in(crate::language(), size, max)
}

/// [`signature_too_big_after_cleaning`] in a given language.
pub fn signature_too_big_after_cleaning_in(language: Language, size: u64, max: u64) -> String {
    match language {
        Language::German => format!("Das HTML ist nach dem Bereinigen {size} KB groß. Mehr als {max} KB braucht keine Signatur.", size = size, max = max),
        Language::English => format!("After cleaning, the HTML is {size} KB. No signature needs more than {max} KB.", size = size, max = max),
    }
}

/// Der Ordner „{folder}“ ließ sich nicht anlegen: {error}
pub fn snooze_folder_not_created(folder: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    snooze_folder_not_created_in(crate::language(), folder, error)
}

/// [`snooze_folder_not_created`] in a given language.
pub fn snooze_folder_not_created_in(language: Language, folder: impl std::fmt::Display, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Ordner „{folder}“ ließ sich nicht anlegen: {error}", folder = folder, error = error),
        Language::English => format!("The folder “{folder}” could not be created: {error}", folder = folder, error = error),
    }
}

/// In diesem Gespräch ist eine Nachricht ohne Message-ID — sie fände nach dem Schlummern niemand wieder.
pub fn snooze_message_without_id() -> &'static str {
    snooze_message_without_id_in(crate::language())
}

/// [`snooze_message_without_id`] in a given language.
pub fn snooze_message_without_id_in(language: Language) -> &'static str {
    match language {
        Language::German => "In diesem Gespräch ist eine Nachricht ohne Message-ID — sie fände nach dem Schlummern niemand wieder.",
        Language::English => "This conversation has a message without a Message-ID — nobody would find it again after snoozing.",
    }
}

/// Dieser Zeitpunkt ist schon vorbei.
pub fn snooze_time_past() -> &'static str {
    snooze_time_past_in(crate::language())
}

/// [`snooze_time_past`] in a given language.
pub fn snooze_time_past_in(language: Language) -> &'static str {
    match language {
        Language::German => "Dieser Zeitpunkt ist schon vorbei.",
        Language::English => "That time has already passed.",
    }
}

/// An: mich
pub fn to_me() -> &'static str {
    to_me_in(crate::language())
}

/// [`to_me`] in a given language.
pub fn to_me_in(language: Language) -> &'static str {
    match language {
        Language::German => "An: mich",
        Language::English => "To: me",
    }
}

/// An: 
///
/// Before the recipients of a sent mail in the mail list.
pub fn to_prefix() -> &'static str {
    to_prefix_in(crate::language())
}

/// [`to_prefix`] in a given language.
pub fn to_prefix_in(language: Language) -> &'static str {
    match language {
        Language::German => "An: ",
        Language::English => "To: ",
    }
}

/// Eine gerade zurückgeholte Mail ist noch auf dem Weg aus dem Papierkorb. Bitte gleich noch einmal versuchen.
pub fn trash_undo_is_waiting() -> &'static str {
    trash_undo_is_waiting_in(crate::language())
}

/// [`trash_undo_is_waiting`] in a given language.
pub fn trash_undo_is_waiting_in(language: Language) -> &'static str {
    match language {
        Language::German => "Eine gerade zurückgeholte Mail ist noch auf dem Weg aus dem Papierkorb. Bitte gleich noch einmal versuchen.",
        Language::English => "A mail you have just brought back is still on its way out of the trash. Please try again in a moment.",
    }
}

/// Verbindungsdaten für {account}
pub fn what_access(account: impl std::fmt::Display) -> String {
    what_access_in(crate::language(), account)
}

/// [`what_access`] in a given language.
pub fn what_access_in(language: Language, account: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Verbindungsdaten für {account}", account = account),
        Language::English => format!("Connection details for {account}", account = account),
    }
}

/// Konto {account}
pub fn what_account(account: impl std::fmt::Display) -> String {
    what_account_in(crate::language(), account)
}

/// [`what_account`] in a given language.
pub fn what_account_in(language: Language, account: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Konto {account}", account = account),
        Language::English => format!("Account {account}", account = account),
    }
}

/// eine Adresse
pub fn what_an_address() -> &'static str {
    what_an_address_in(crate::language())
}

/// [`what_an_address`] in a given language.
pub fn what_an_address_in(language: Language) -> &'static str {
    match language {
        Language::German => "eine Adresse",
        Language::English => "an address",
    }
}

/// Anhang {attachment}
pub fn what_attachment(attachment: impl std::fmt::Display) -> String {
    what_attachment_in(crate::language(), attachment)
}

/// [`what_attachment`] in a given language.
pub fn what_attachment_in(language: Language, attachment: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Anhang {attachment}", attachment = attachment),
        Language::English => format!("Attachment {attachment}", attachment = attachment),
    }
}

/// Inhalt von {message}
pub fn what_content(message: impl std::fmt::Display) -> String {
    what_content_in(crate::language(), message)
}

/// [`what_content`] in a given language.
pub fn what_content_in(language: Language, message: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Inhalt von {message}", message = message),
        Language::English => format!("Content of {message}", message = message),
    }
}

/// Kern
pub fn what_core() -> &'static str {
    what_core_in(crate::language())
}

/// [`what_core`] in a given language.
pub fn what_core_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kern",
        Language::English => "Core",
    }
}

/// Entwurf {draft}
pub fn what_draft(draft: impl std::fmt::Display) -> String {
    what_draft_in(crate::language(), draft)
}

/// [`what_draft`] in a given language.
pub fn what_draft_in(language: Language, draft: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Entwurf {draft}", draft = draft),
        Language::English => format!("Draft {draft}", draft = draft),
    }
}

/// Flagge {flag}
pub fn what_flag(flag: impl std::fmt::Display) -> String {
    what_flag_in(crate::language(), flag)
}

/// [`what_flag`] in a given language.
pub fn what_flag_in(language: Language, flag: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Flagge {flag}", flag = flag),
        Language::English => format!("Flag {flag}", flag = flag),
    }
}

/// Ordnerkennung „{folder}“ ohne Konto
pub fn what_folder_id_without_account(folder: impl std::fmt::Display) -> String {
    what_folder_id_without_account_in(crate::language(), folder)
}

/// [`what_folder_id_without_account`] in a given language.
pub fn what_folder_id_without_account_in(language: Language, folder: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Ordnerkennung „{folder}“ ohne Konto", folder = folder),
        Language::English => format!("Folder id “{folder}” without an account", folder = folder),
    }
}

/// Ordner mit der Rolle „{role}“
pub fn what_folder_with_role(role: impl std::fmt::Display) -> String {
    what_folder_with_role_in(crate::language(), role)
}

/// [`what_folder_with_role`] in a given language.
pub fn what_folder_with_role_in(language: Language, role: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Ordner mit der Rolle „{role}“", role = role),
        Language::English => format!("Folder with the role “{role}”", role = role),
    }
}

/// Bild {image}
pub fn what_image(image: impl std::fmt::Display) -> String {
    what_image_in(crate::language(), image)
}

/// [`what_image`] in a given language.
pub fn what_image_in(language: Language, image: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Bild {image}", image = image),
        Language::English => format!("Image {image}", image = image),
    }
}

/// Eingang
pub fn what_inbox() -> &'static str {
    what_inbox_in(crate::language())
}

/// [`what_inbox`] in a given language.
pub fn what_inbox_in(language: Language) -> &'static str {
    match language {
        Language::German => "Eingang",
        Language::English => "Inbox",
    }
}

/// Auftragsart {kind}
pub fn what_job_kind(kind: impl std::fmt::Display) -> String {
    what_job_kind_in(crate::language(), kind)
}

/// [`what_job_kind`] in a given language.
pub fn what_job_kind_in(language: Language, kind: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Auftragsart {kind}", kind = kind),
        Language::English => format!("Job kind {kind}", kind = kind),
    }
}

/// Nachricht {message}
pub fn what_message(message: impl std::fmt::Display) -> String {
    what_message_in(crate::language(), message)
}

/// [`what_message`] in a given language.
pub fn what_message_in(language: Language, message: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Nachricht {message}", message = message),
        Language::English => format!("Message {message}", message = message),
    }
}

/// Nachrichtenkennung „{message}“
pub fn what_message_id(message: impl std::fmt::Display) -> String {
    what_message_id_in(crate::language(), message)
}

/// [`what_message_id`] in a given language.
pub fn what_message_id_in(language: Language, message: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Nachrichtenkennung „{message}“", message = message),
        Language::English => format!("Message id “{message}”", message = message),
    }
}

/// Nachricht in einem Ordner, der auf dem Server neu aufgebaut wurde
pub fn what_message_in_rebuilt_folder() -> &'static str {
    what_message_in_rebuilt_folder_in(crate::language())
}

/// [`what_message_in_rebuilt_folder`] in a given language.
pub fn what_message_in_rebuilt_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Nachricht in einem Ordner, der auf dem Server neu aufgebaut wurde",
        Language::English => "Message in a folder that was rebuilt on the server",
    }
}

/// Blättermarke „{marker}“
pub fn what_page_marker(marker: impl std::fmt::Display) -> String {
    what_page_marker_in(crate::language(), marker)
}

/// [`what_page_marker`] in a given language.
pub fn what_page_marker_in(language: Language, marker: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Blättermarke „{marker}“", marker = marker),
        Language::English => format!("Page marker “{marker}”", marker = marker),
    }
}

/// Gesendet-Ordner in Konto {account}
pub fn what_sent_folder(account: impl std::fmt::Display) -> String {
    what_sent_folder_in(crate::language(), account)
}

/// [`what_sent_folder`] in a given language.
pub fn what_sent_folder_in(language: Language, account: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Gesendet-Ordner in Konto {account}", account = account),
        Language::English => format!("Sent folder in account {account}", account = account),
    }
}

/// Einzelne Nachricht — die Oberfläche holt das Gespräch
pub fn what_single_message() -> &'static str {
    what_single_message_in(crate::language())
}

/// [`what_single_message`] in a given language.
pub fn what_single_message_in(language: Language) -> &'static str {
    match language {
        Language::German => "Einzelne Nachricht — die Oberfläche holt das Gespräch",
        Language::English => "Single message — the UI fetches the conversation",
    }
}

/// Gespräch {thread}
pub fn what_thread(thread: impl std::fmt::Display) -> String {
    what_thread_in(crate::language(), thread)
}

/// [`what_thread`] in a given language.
pub fn what_thread_in(language: Language, thread: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Gespräch {thread}", thread = thread),
        Language::English => format!("Conversation {thread}", thread = thread),
    }
}

/// Gespräche zum Verschieben
pub fn what_threads_to_move() -> &'static str {
    what_threads_to_move_in(crate::language())
}

/// [`what_threads_to_move`] in a given language.
pub fn what_threads_to_move_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gespräche zum Verschieben",
        Language::English => "Conversations to move",
    }
}

/// Gespräche zum Schlummern
pub fn what_threads_to_snooze() -> &'static str {
    what_threads_to_snooze_in(crate::language())
}

/// [`what_threads_to_snooze`] in a given language.
pub fn what_threads_to_snooze_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gespräche zum Schlummern",
        Language::English => "Conversations to snooze",
    }
}
