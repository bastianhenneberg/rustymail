// Generated from crates/mail-texts/texts/*.toml by `TEXTS_WRITE=1 cargo test -p mail-texts`. Do not edit.
// Source: texts/details.toml

use crate::Language;

/// Anthropic ist nicht erreichbar
pub fn ai_anthropic_unreachable() -> &'static str {
    ai_anthropic_unreachable_in(crate::language())
}

/// [`ai_anthropic_unreachable`] in a given language.
pub fn ai_anthropic_unreachable_in(language: Language) -> &'static str {
    match language {
        Language::German => "Anthropic ist nicht erreichbar",
        Language::English => "Anthropic is unreachable",
    }
}

/// die Antwort von Anthropic ist nicht lesbar
pub fn ai_anthropic_unreadable() -> &'static str {
    ai_anthropic_unreadable_in(crate::language())
}

/// [`ai_anthropic_unreadable`] in a given language.
pub fn ai_anthropic_unreadable_in(language: Language) -> &'static str {
    match language {
        Language::German => "die Antwort von Anthropic ist nicht lesbar",
        Language::English => "the response from Anthropic is unreadable",
    }
}

/// die Adresse der API ist ungültig
pub fn ai_api_address_invalid() -> &'static str {
    ai_api_address_invalid_in(crate::language())
}

/// [`ai_api_address_invalid`] in a given language.
pub fn ai_api_address_invalid_in(language: Language) -> &'static str {
    match language {
        Language::German => "die Adresse der API ist ungültig",
        Language::English => "the address of the API is invalid",
    }
}

/// Unverschlüsselt: Der Mailtext geht lesbar durchs Netz. Im VPN (z. B. NetBird/WireGuard) verschlüsselt das VPN.
///
/// Hint under an http:// address for Ollama.
pub fn ai_hint_unencrypted() -> &'static str {
    ai_hint_unencrypted_in(crate::language())
}

/// [`ai_hint_unencrypted`] in a given language.
pub fn ai_hint_unencrypted_in(language: Language) -> &'static str {
    match language {
        Language::German => "Unverschlüsselt: Der Mailtext geht lesbar durchs Netz. Im VPN (z. B. NetBird/WireGuard) verschlüsselt das VPN.",
        Language::English => "Unencrypted: the mail text crosses the network readably. Inside a VPN (e.g. NetBird/WireGuard) the VPN encrypts it.",
    }
}

/// Unverschlüsselt, aber vermutlich über VPN (Adresse aus 100.64.0.0/10): Das VPN verschlüsselt den Weg.
///
/// Hint under an http:// address for Ollama.
pub fn ai_hint_unencrypted_probably_vpn() -> &'static str {
    ai_hint_unencrypted_probably_vpn_in(crate::language())
}

/// [`ai_hint_unencrypted_probably_vpn`] in a given language.
pub fn ai_hint_unencrypted_probably_vpn_in(language: Language) -> &'static str {
    match language {
        Language::German => "Unverschlüsselt, aber vermutlich über VPN (Adresse aus 100.64.0.0/10): Das VPN verschlüsselt den Weg.",
        Language::English => "Unencrypted, but probably over a VPN (address from 100.64.0.0/10): the VPN encrypts the way.",
    }
}

/// der API-Schlüssel enthält Zeichen, die in keine Kopfzeile passen
pub fn ai_key_bad_characters() -> &'static str {
    ai_key_bad_characters_in(crate::language())
}

/// [`ai_key_bad_characters`] in a given language.
pub fn ai_key_bad_characters_in(language: Language) -> &'static str {
    match language {
        Language::German => "der API-Schlüssel enthält Zeichen, die in keine Kopfzeile passen",
        Language::English => "the API key contains characters that fit in no header",
    }
}

/// das Modell hat unerwartet aufgehört
pub fn ai_model_stopped() -> &'static str {
    ai_model_stopped_in(crate::language())
}

/// [`ai_model_stopped`] in a given language.
pub fn ai_model_stopped_in(language: Language) -> &'static str {
    match language {
        Language::German => "das Modell hat unerwartet aufgehört",
        Language::English => "the model stopped unexpectedly",
    }
}

/// claude hat keine Antwort in der verlangten Form geliefert
pub fn ai_no_answer_in_form() -> &'static str {
    ai_no_answer_in_form_in(crate::language())
}

/// [`ai_no_answer_in_form`] in a given language.
pub fn ai_no_answer_in_form_in(language: Language) -> &'static str {
    match language {
        Language::German => "claude hat keine Antwort in der verlangten Form geliefert",
        Language::English => "claude did not deliver an answer in the required form",
    }
}

/// Ollama unter {address}
pub fn ai_ollama_at(address: impl std::fmt::Display) -> String {
    ai_ollama_at_in(crate::language(), address)
}

/// [`ai_ollama_at`] in a given language.
pub fn ai_ollama_at_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Ollama unter {address}", address = address),
        Language::English => format!("Ollama at {address}", address = address),
    }
}

/// die Modellliste von Ollama ist nicht lesbar
pub fn ai_ollama_models_unreadable() -> &'static str {
    ai_ollama_models_unreadable_in(crate::language())
}

/// [`ai_ollama_models_unreadable`] in a given language.
pub fn ai_ollama_models_unreadable_in(language: Language) -> &'static str {
    match language {
        Language::German => "die Modellliste von Ollama ist nicht lesbar",
        Language::English => "Ollama's list of models is unreadable",
    }
}

/// die Antwort von Ollama ist nicht lesbar
pub fn ai_ollama_unreadable() -> &'static str {
    ai_ollama_unreadable_in(crate::language())
}

/// [`ai_ollama_unreadable`] in a given language.
pub fn ai_ollama_unreadable_in(language: Language) -> &'static str {
    match language {
        Language::German => "die Antwort von Ollama ist nicht lesbar",
        Language::English => "the response from Ollama is unreadable",
    }
}

/// {program} ließ sich nicht abwarten
pub fn ai_program_not_awaited(program: impl std::fmt::Display) -> String {
    ai_program_not_awaited_in(crate::language(), program)
}

/// [`ai_program_not_awaited`] in a given language.
pub fn ai_program_not_awaited_in(language: Language, program: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{program} ließ sich nicht abwarten", program = program),
        Language::English => format!("{program} could not be waited for", program = program),
    }
}

/// {program} ließ sich nicht starten
pub fn ai_program_not_started(program: impl std::fmt::Display) -> String {
    ai_program_not_started_in(crate::language(), program)
}

/// [`ai_program_not_started`] in a given language.
pub fn ai_program_not_started_in(language: Language, program: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{program} ließ sich nicht starten", program = program),
        Language::English => format!("{program} could not be started", program = program),
    }
}

/// die Anfrage ließ sich nicht schreiben
pub fn ai_request_not_written() -> &'static str {
    ai_request_not_written_in(crate::language())
}

/// [`ai_request_not_written`] in a given language.
pub fn ai_request_not_written_in(language: Language) -> &'static str {
    match language {
        Language::German => "die Anfrage ließ sich nicht schreiben",
        Language::English => "the request could not be written",
    }
}

/// unverschlüsselt nur zu diesem Rechner
pub fn ai_unencrypted_only_to_this_computer() -> &'static str {
    ai_unencrypted_only_to_this_computer_in(crate::language())
}

/// [`ai_unencrypted_only_to_this_computer`] in a given language.
pub fn ai_unencrypted_only_to_this_computer_in(language: Language) -> &'static str {
    match language {
        Language::German => "unverschlüsselt nur zu diesem Rechner",
        Language::English => "unencrypted only to this computer",
    }
}

/// der Arbeitsordner für claude ist nicht anlegbar
pub fn ai_working_dir_not_creatable() -> &'static str {
    ai_working_dir_not_creatable_in(crate::language())
}

/// [`ai_working_dir_not_creatable`] in a given language.
pub fn ai_working_dir_not_creatable_in(language: Language) -> &'static str {
    match language {
        Language::German => "der Arbeitsordner für claude ist nicht anlegbar",
        Language::English => "the working folder for claude cannot be created",
    }
}

/// der Arbeitsordner {dir} ist nicht leer
pub fn ai_working_dir_not_empty(dir: impl std::fmt::Display) -> String {
    ai_working_dir_not_empty_in(crate::language(), dir)
}

/// [`ai_working_dir_not_empty`] in a given language.
pub fn ai_working_dir_not_empty_in(language: Language, dir: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("der Arbeitsordner {dir} ist nicht leer", dir = dir),
        Language::English => format!("the working folder {dir} is not empty", dir = dir),
    }
}

/// Der Server nimmt den Zugang vom Anbieter nicht an.
///
/// Like proto_credentials_refused, but for a browser login (Google, Microsoft): there is no password.
pub fn proto_access_refused() -> &'static str {
    proto_access_refused_in(crate::language())
}

/// [`proto_access_refused`] in a given language.
pub fn proto_access_refused_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Server nimmt den Zugang vom Anbieter nicht an.",
        Language::English => "The server does not accept the access from the provider.",
    }
}

/// Der Server nimmt den Zugang vom Anbieter nicht an. Seine Antwort: „{answer}“
pub fn proto_access_refused_answer(answer: impl std::fmt::Display) -> String {
    proto_access_refused_answer_in(crate::language(), answer)
}

/// [`proto_access_refused_answer`] in a given language.
pub fn proto_access_refused_answer_in(language: Language, answer: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Server nimmt den Zugang vom Anbieter nicht an. Seine Antwort: „{answer}“", answer = answer),
        Language::English => format!("The server does not accept the access from the provider. Its answer: “{answer}”", answer = answer),
    }
}

/// die Angaben zum Konto sind unlesbar
pub fn proto_account_details_unreadable() -> &'static str {
    proto_account_details_unreadable_in(crate::language())
}

/// [`proto_account_details_unreadable`] in a given language.
pub fn proto_account_details_unreadable_in(language: Language) -> &'static str {
    match language {
        Language::German => "die Angaben zum Konto sind unlesbar",
        Language::English => "the account details are unreadable",
    }
}

/// Antwort ohne `{field}`
pub fn proto_answer_without_field(field: impl std::fmt::Display) -> String {
    proto_answer_without_field_in(crate::language(), field)
}

/// [`proto_answer_without_field`] in a given language.
pub fn proto_answer_without_field_in(language: Language, field: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Antwort ohne `{field}`", field = field),
        Language::English => format!("answer without `{field}`", field = field),
    }
}

/// die Klingel wurde unterbrochen
///
/// The bell: an IMAP IDLE connection that rings when mail arrives.
pub fn proto_bell_interrupted() -> &'static str {
    proto_bell_interrupted_in(crate::language())
}

/// [`proto_bell_interrupted`] in a given language.
pub fn proto_bell_interrupted_in(language: Language) -> &'static str {
    match language {
        Language::German => "die Klingel wurde unterbrochen",
        Language::English => "waiting for new mail was interrupted",
    }
}

/// BODYSTRUCTURE nicht lesbar
pub fn proto_bodystructure_unreadable() -> &'static str {
    proto_bodystructure_unreadable_in(crate::language())
}

/// [`proto_bodystructure_unreadable`] in a given language.
pub fn proto_bodystructure_unreadable_in(language: Language) -> &'static str {
    match language {
        Language::German => "BODYSTRUCTURE nicht lesbar",
        Language::English => "BODYSTRUCTURE unreadable",
    }
}

/// Email/changes ohne newState
pub fn proto_changes_without_state() -> &'static str {
    proto_changes_without_state_in(crate::language())
}

/// [`proto_changes_without_state`] in a given language.
pub fn proto_changes_without_state_in(language: Language) -> &'static str {
    match language {
        Language::German => "Email/changes ohne newState",
        Language::English => "Email/changes without newState",
    }
}

/// {host}:{port} antwortet nicht
pub fn proto_connect_timeout(host: impl std::fmt::Display, port: impl std::fmt::Display) -> String {
    proto_connect_timeout_in(crate::language(), host, port)
}

/// [`proto_connect_timeout`] in a given language.
pub fn proto_connect_timeout_in(language: Language, host: impl std::fmt::Display, port: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{host}:{port} antwortet nicht", host = host, port = port),
        Language::English => format!("{host}:{port} does not answer", host = host, port = port),
    }
}

/// der Server hat die Verbindung geschlossen
pub fn proto_connection_closed() -> &'static str {
    proto_connection_closed_in(crate::language())
}

/// [`proto_connection_closed`] in a given language.
pub fn proto_connection_closed_in(language: Language) -> &'static str {
    match language {
        Language::German => "der Server hat die Verbindung geschlossen",
        Language::English => "the server closed the connection",
    }
}

/// Verbindung abgebrochen
pub fn proto_connection_lost() -> &'static str {
    proto_connection_lost_in(crate::language())
}

/// [`proto_connection_lost`] in a given language.
pub fn proto_connection_lost_in(language: Language) -> &'static str {
    match language {
        Language::German => "Verbindung abgebrochen",
        Language::English => "Connection lost",
    }
}

/// Der Server nimmt Benutzername oder Passwort nicht an.
///
/// Follows “Login rejected: ” (error_login_rejected). For password logins over IMAP, SMTP and JMAP.
pub fn proto_credentials_refused() -> &'static str {
    proto_credentials_refused_in(crate::language())
}

/// [`proto_credentials_refused`] in a given language.
pub fn proto_credentials_refused_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Server nimmt Benutzername oder Passwort nicht an.",
        Language::English => "The server does not accept the username or password.",
    }
}

/// Der Server nimmt Benutzername oder Passwort nicht an. Seine Antwort: „{answer}“
///
/// {answer} is what the server wrote, usually English, without password or token.
pub fn proto_credentials_refused_answer(answer: impl std::fmt::Display) -> String {
    proto_credentials_refused_answer_in(crate::language(), answer)
}

/// [`proto_credentials_refused_answer`] in a given language.
pub fn proto_credentials_refused_answer_in(language: Language, answer: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Server nimmt Benutzername oder Passwort nicht an. Seine Antwort: „{answer}“", answer = answer),
        Language::English => format!("The server does not accept the username or password. Its answer: “{answer}”", answer = answer),
    }
}

/// Herunterladen: {status}
pub fn proto_download_status(status: impl std::fmt::Display) -> String {
    proto_download_status_in(crate::language(), status)
}

/// [`proto_download_status`] in a given language.
pub fn proto_download_status_in(language: Language, status: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Herunterladen: {status}", status = status),
        Language::English => format!("Download: {status}", status = status),
    }
}

/// Der Entwürfe-Ordner ließ sich nicht anlegen
pub fn proto_drafts_folder_not_created() -> &'static str {
    proto_drafts_folder_not_created_in(crate::language())
}

/// [`proto_drafts_folder_not_created`] in a given language.
pub fn proto_drafts_folder_not_created_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Entwürfe-Ordner ließ sich nicht anlegen",
        Language::English => "The Drafts folder could not be created",
    }
}

/// leere Antwort auf {method}
pub fn proto_empty_answer_to(method: impl std::fmt::Display) -> String {
    proto_empty_answer_to_in(crate::language(), method)
}

/// [`proto_empty_answer_to`] in a given language.
pub fn proto_empty_answer_to_in(language: Language, method: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("leere Antwort auf {method}", method = method),
        Language::English => format!("empty answer to {method}", method = method),
    }
}

/// Der Ordner ändert sich zu schnell zum Durchblättern
pub fn proto_folder_changes_too_fast() -> &'static str {
    proto_folder_changes_too_fast_in(crate::language())
}

/// [`proto_folder_changes_too_fast`] in a given language.
pub fn proto_folder_changes_too_fast_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Ordner ändert sich zu schnell zum Durchblättern",
        Language::English => "The folder changes too fast to page through",
    }
}

/// Ordnername „{name}“ nicht erlaubt
pub fn proto_folder_name_not_allowed(name: impl std::fmt::Display) -> String {
    proto_folder_name_not_allowed_in(crate::language(), name)
}

/// [`proto_folder_name_not_allowed`] in a given language.
pub fn proto_folder_name_not_allowed_in(language: Language, name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Ordnername „{name}“ nicht erlaubt", name = name),
        Language::English => format!("Folder name “{name}” not allowed", name = name),
    }
}

/// Der Ordner „{name}“ ließ sich nicht anlegen
pub fn proto_folder_not_created(name: impl std::fmt::Display) -> String {
    proto_folder_not_created_in(crate::language(), name)
}

/// [`proto_folder_not_created`] in a given language.
pub fn proto_folder_not_created_in(language: Language, name: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Der Ordner „{name}“ ließ sich nicht anlegen", name = name),
        Language::English => format!("The folder “{name}” could not be created", name = name),
    }
}

/// Der Server gibt die Ordnerliste nicht heraus
pub fn proto_folders_withheld() -> &'static str {
    proto_folders_withheld_in(crate::language())
}

/// [`proto_folders_withheld`] in a given language.
pub fn proto_folders_withheld_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Server gibt die Ordnerliste nicht heraus",
        Language::English => "The server does not hand out the folder list",
    }
}

/// Begrüssung vor STARTTLS: {greeting}
pub fn proto_greeting_before_starttls(greeting: impl std::fmt::Display) -> String {
    proto_greeting_before_starttls_in(crate::language(), greeting)
}

/// [`proto_greeting_before_starttls`] in a given language.
pub fn proto_greeting_before_starttls_in(language: Language, greeting: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Begrüssung vor STARTTLS: {greeting}", greeting = greeting),
        Language::English => format!("greeting before STARTTLS: {greeting}", greeting = greeting),
    }
}

/// Der Server gibt die Kopfzeilen nicht heraus
pub fn proto_headers_withheld() -> &'static str {
    proto_headers_withheld_in(crate::language())
}

/// [`proto_headers_withheld`] in a given language.
pub fn proto_headers_withheld_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Server gibt die Kopfzeilen nicht heraus",
        Language::English => "The server does not hand out the headers",
    }
}

/// IDLE endet nicht — Verbindung tot
pub fn proto_idle_stuck() -> &'static str {
    proto_idle_stuck_in(crate::language())
}

/// [`proto_idle_stuck`] in a given language.
pub fn proto_idle_stuck_in(language: Language) -> &'static str {
    match language {
        Language::German => "IDLE endet nicht — Verbindung tot",
        Language::English => "IDLE does not end — connection dead",
    }
}

/// kein Bild, sondern „{content_type}“
pub fn proto_image_not_an_image(content_type: impl std::fmt::Display) -> String {
    proto_image_not_an_image_in(crate::language(), content_type)
}

/// [`proto_image_not_an_image`] in a given language.
pub fn proto_image_not_an_image_in(language: Language, content_type: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("kein Bild, sondern „{content_type}“", content_type = content_type),
        Language::English => format!("not an image but “{content_type}”", content_type = content_type),
    }
}

/// nur http und https werden geladen, nicht {address}
pub fn proto_image_only_http(address: impl std::fmt::Display) -> String {
    proto_image_only_http_in(crate::language(), address)
}

/// [`proto_image_only_http`] in a given language.
pub fn proto_image_only_http_in(language: Language, address: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("nur http und https werden geladen, nicht {address}", address = address),
        Language::English => format!("only http and https are loaded, not {address}", address = address),
    }
}

/// Bild zu gross
pub fn proto_image_too_big() -> &'static str {
    proto_image_too_big_in(crate::language())
}

/// [`proto_image_too_big`] in a given language.
pub fn proto_image_too_big_in(language: Language) -> &'static str {
    match language {
        Language::German => "Bild zu gross",
        Language::English => "image too big",
    }
}

/// Email/import abgelehnt: {kind}
pub fn proto_import_rejected(kind: impl std::fmt::Display) -> String {
    proto_import_rejected_in(crate::language(), kind)
}

/// [`proto_import_rejected`] in a given language.
pub fn proto_import_rejected_in(language: Language, kind: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Email/import abgelehnt: {kind}", kind = kind),
        Language::English => format!("Email/import rejected: {kind}", kind = kind),
    }
}

/// Email/import ohne Kennung
pub fn proto_import_without_id() -> &'static str {
    proto_import_without_id_in(crate::language())
}

/// [`proto_import_without_id`] in a given language.
pub fn proto_import_without_id_in(language: Language) -> &'static str {
    match language {
        Language::German => "Email/import ohne Kennung",
        Language::English => "Email/import without an id",
    }
}

/// Literal nicht angenommen
pub fn proto_literal_not_accepted() -> &'static str {
    proto_literal_not_accepted_in(crate::language())
}

/// [`proto_literal_not_accepted`] in a given language.
pub fn proto_literal_not_accepted_in(language: Language) -> &'static str {
    match language {
        Language::German => "Literal nicht angenommen",
        Language::English => "Literal not accepted",
    }
}

/// Anmelde-Adresse: {error}
pub fn proto_login_address(error: impl std::fmt::Display) -> String {
    proto_login_address_in(crate::language(), error)
}

/// [`proto_login_address`] in a given language.
pub fn proto_login_address_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Anmelde-Adresse: {error}", error = error),
        Language::English => format!("Login address: {error}", error = error),
    }
}

/// die Anmeldung gilt einem anderen Programm
pub fn proto_login_for_other_program() -> &'static str {
    proto_login_for_other_program_in(crate::language())
}

/// [`proto_login_for_other_program`] in a given language.
pub fn proto_login_for_other_program_in(language: Language) -> &'static str {
    match language {
        Language::German => "die Anmeldung gilt einem anderen Programm",
        Language::English => "the login is meant for another program",
    }
}

/// Anmeldedienst: {reason}
pub fn proto_login_service(reason: impl std::fmt::Display) -> String {
    proto_login_service_in(crate::language(), reason)
}

/// [`proto_login_service`] in a given language.
pub fn proto_login_service_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Anmeldedienst: {reason}", reason = reason),
        Language::English => format!("Login service: {reason}", reason = reason),
    }
}

/// der Anmeldedienst liefert kein Token
pub fn proto_login_service_no_token() -> &'static str {
    proto_login_service_no_token_in(crate::language())
}

/// [`proto_login_service_no_token`] in a given language.
pub fn proto_login_service_no_token_in(language: Language) -> &'static str {
    match language {
        Language::German => "der Anmeldedienst liefert kein Token",
        Language::English => "the login service delivers no token",
    }
}

/// der Anmeldedienst antwortet nicht mit JSON
pub fn proto_login_service_not_json() -> &'static str {
    proto_login_service_not_json_in(crate::language())
}

/// [`proto_login_service_not_json`] in a given language.
pub fn proto_login_service_not_json_in(language: Language) -> &'static str {
    match language {
        Language::German => "der Anmeldedienst antwortet nicht mit JSON",
        Language::English => "the login service does not answer with JSON",
    }
}

/// Der Zugriff auf die E-Mails wurde nicht erlaubt. Bitte noch einmal anmelden und den Haken für E-Mails setzen.
pub fn proto_mail_access_not_granted() -> &'static str {
    proto_mail_access_not_granted_in(crate::language())
}

/// [`proto_mail_access_not_granted`] in a given language.
pub fn proto_mail_access_not_granted_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Zugriff auf die E-Mails wurde nicht erlaubt. Bitte noch einmal anmelden und den Haken für E-Mails setzen.",
        Language::English => "Access to the emails was not allowed. Please sign in again and tick the box for emails.",
    }
}

/// Nachricht {id} in {path} liefert keinen Inhalt
pub fn proto_message_without_content(id: impl std::fmt::Display, path: impl std::fmt::Display) -> String {
    proto_message_without_content_in(crate::language(), id, path)
}

/// [`proto_message_without_content`] in a given language.
pub fn proto_message_without_content_in(language: Language, id: impl std::fmt::Display, path: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Nachricht {id} in {path} liefert keinen Inhalt", id = id, path = path),
        Language::English => format!("Message {id} in {path} has no content", id = id, path = path),
    }
}

/// Der Server gibt vorhandene Nachrichten nicht heraus
pub fn proto_messages_withheld() -> &'static str {
    proto_messages_withheld_in(crate::language())
}

/// [`proto_messages_withheld`] in a given language.
pub fn proto_messages_withheld_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Server gibt vorhandene Nachrichten nicht heraus",
        Language::English => "The server does not hand out existing messages",
    }
}

/// unzulässige Zeichen in einem METADATA-Wert
pub fn proto_metadata_bad_characters() -> &'static str {
    proto_metadata_bad_characters_in(crate::language())
}

/// [`proto_metadata_bad_characters`] in a given language.
pub fn proto_metadata_bad_characters_in(language: Language) -> &'static str {
    match language {
        Language::German => "unzulässige Zeichen in einem METADATA-Wert",
        Language::English => "characters not allowed in a METADATA value",
    }
}

/// METADATA abgelehnt: {reason}
pub fn proto_metadata_rejected(reason: impl std::fmt::Display) -> String {
    proto_metadata_rejected_in(crate::language(), reason)
}

/// [`proto_metadata_rejected`] in a given language.
pub fn proto_metadata_rejected_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("METADATA abgelehnt: {reason}", reason = reason),
        Language::English => format!("METADATA rejected: {reason}", reason = reason),
    }
}

/// keine Antwort auf {method}
pub fn proto_no_answer_to(method: impl std::fmt::Display) -> String {
    proto_no_answer_to_in(crate::language(), method)
}

/// [`proto_no_answer_to`] in a given language.
pub fn proto_no_answer_to_in(language: Language, method: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("keine Antwort auf {method}", method = method),
        Language::English => format!("no answer to {method}", method = method),
    }
}

/// kein Blob zu {id}
pub fn proto_no_blob_for(id: impl std::fmt::Display) -> String {
    proto_no_blob_for_in(crate::language(), id)
}

/// [`proto_no_blob_for`] in a given language.
pub fn proto_no_blob_for_in(language: Language, id: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("kein Blob zu {id}", id = id),
        Language::English => format!("no blob for {id}", id = id),
    }
}

/// weder Entwürfe- noch Gesendet-Ordner zum Einliefern
pub fn proto_no_folder_to_submit() -> &'static str {
    proto_no_folder_to_submit_in(crate::language())
}

/// [`proto_no_folder_to_submit`] in a given language.
pub fn proto_no_folder_to_submit_in(language: Language) -> &'static str {
    match language {
        Language::German => "weder Entwürfe- noch Gesendet-Ordner zum Einliefern",
        Language::English => "neither a Drafts nor a Sent folder to submit from",
    }
}

/// dieser Server bietet Senden über JMAP nicht an
pub fn proto_no_jmap_sending() -> &'static str {
    proto_no_jmap_sending_in(crate::language())
}

/// [`proto_no_jmap_sending`] in a given language.
pub fn proto_no_jmap_sending_in(language: Language) -> &'static str {
    match language {
        Language::German => "dieser Server bietet Senden über JMAP nicht an",
        Language::English => "this server does not offer sending over JMAP",
    }
}

/// kein Mail-Konto im Sitzungsdokument
pub fn proto_no_mail_account() -> &'static str {
    proto_no_mail_account_in(crate::language())
}

/// [`proto_no_mail_account`] in a given language.
pub fn proto_no_mail_account_in(language: Language) -> &'static str {
    match language {
        Language::German => "kein Mail-Konto im Sitzungsdokument",
        Language::English => "no mail account in the session document",
    }
}

/// für dieses Konto ist kein Postausgang eingerichtet
pub fn proto_no_outbox() -> &'static str {
    proto_no_outbox_in(crate::language())
}

/// [`proto_no_outbox`] in a given language.
pub fn proto_no_outbox_in(language: Language) -> &'static str {
    match language {
        Language::German => "für dieses Konto ist kein Postausgang eingerichtet",
        Language::English => "no outgoing server is set up for this account",
    }
}

/// das System liefert keinen Zufall
pub fn proto_no_randomness() -> &'static str {
    proto_no_randomness_in(crate::language())
}

/// [`proto_no_randomness`] in a given language.
pub fn proto_no_randomness_in(language: Language) -> &'static str {
    match language {
        Language::German => "das System liefert keinen Zufall",
        Language::English => "the system provides no randomness",
    }
}

/// Der Server antwortet nicht
pub fn proto_no_response() -> &'static str {
    proto_no_response_in(crate::language())
}

/// [`proto_no_response`] in a given language.
pub fn proto_no_response_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Server antwortet nicht",
        Language::English => "The server does not respond",
    }
}

/// Der Server antwortet nicht auf BODYSTRUCTURE
pub fn proto_no_response_bodystructure() -> &'static str {
    proto_no_response_bodystructure_in(crate::language())
}

/// [`proto_no_response_bodystructure`] in a given language.
pub fn proto_no_response_bodystructure_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Server antwortet nicht auf BODYSTRUCTURE",
        Language::English => "The server does not respond to BODYSTRUCTURE",
    }
}

/// der Server kennt keine Absender-Identität
pub fn proto_no_sender_identity() -> &'static str {
    proto_no_sender_identity_in(crate::language())
}

/// [`proto_no_sender_identity`] in a given language.
pub fn proto_no_sender_identity_in(language: Language) -> &'static str {
    match language {
        Language::German => "der Server kennt keine Absender-Identität",
        Language::English => "the server knows no sender identity",
    }
}

/// {host}:{port} bietet kein STARTTLS an. Ohne Verschlüsselung meldet sich RustyMail nicht an — vielleicht geht Port 993 (TLS).
pub fn proto_no_starttls(host: impl std::fmt::Display, port: impl std::fmt::Display) -> String {
    proto_no_starttls_in(crate::language(), host, port)
}

/// [`proto_no_starttls`] in a given language.
pub fn proto_no_starttls_in(language: Language, host: impl std::fmt::Display, port: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{host}:{port} bietet kein STARTTLS an. Ohne Verschlüsselung meldet sich RustyMail nicht an — vielleicht geht Port 993 (TLS).", host = host, port = port),
        Language::English => format!("{host}:{port} does not offer STARTTLS. RustyMail does not log in without encryption — perhaps port 993 (TLS) works.", host = host, port = port),
    }
}

/// Server nennt keine Adresse zum Hochladen
pub fn proto_no_upload_address() -> &'static str {
    proto_no_upload_address_in(crate::language())
}

/// [`proto_no_upload_address`] in a given language.
pub fn proto_no_upload_address_in(language: Language) -> &'static str {
    match language {
        Language::German => "Server nennt keine Adresse zum Hochladen",
        Language::English => "The server names no upload address",
    }
}

/// „{host}“ ist kein Hostname
pub fn proto_not_a_host_name(host: impl std::fmt::Display) -> String {
    proto_not_a_host_name_in(crate::language(), host)
}

/// [`proto_not_a_host_name`] in a given language.
pub fn proto_not_a_host_name_in(language: Language, host: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{host}“ ist kein Hostname", host = host),
        Language::English => format!("“{host}” is not a host name", host = host),
    }
}

/// {id} ist keine UID
pub fn proto_not_a_uid(id: impl std::fmt::Display) -> String {
    proto_not_a_uid_in(crate::language(), id)
}

/// [`proto_not_a_uid`] in a given language.
pub fn proto_not_a_uid_in(language: Language, id: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{id} ist keine UID", id = id),
        Language::English => format!("{id} is not a UID", id = id),
    }
}

/// {id} nicht geändert: {kind}
pub fn proto_not_changed(id: impl std::fmt::Display, kind: impl std::fmt::Display) -> String {
    proto_not_changed_in(crate::language(), id, kind)
}

/// [`proto_not_changed`] in a given language.
pub fn proto_not_changed_in(language: Language, id: impl std::fmt::Display, kind: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{id} nicht geändert: {kind}", id = id, kind = kind),
        Language::English => format!("{id} not changed: {kind}", id = id, kind = kind),
    }
}

/// {id} nicht gelöscht: {kind}
pub fn proto_not_deleted(id: impl std::fmt::Display, kind: impl std::fmt::Display) -> String {
    proto_not_deleted_in(crate::language(), id, kind)
}

/// [`proto_not_deleted`] in a given language.
pub fn proto_not_deleted_in(language: Language, id: impl std::fmt::Display, kind: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{id} nicht gelöscht: {kind}", id = id, kind = kind),
        Language::English => format!("{id} not deleted: {kind}", id = id, kind = kind),
    }
}

/// noch nicht gebaut: {what}
pub fn proto_not_yet_built(what: impl std::fmt::Display) -> String {
    proto_not_yet_built_in(crate::language(), what)
}

/// [`proto_not_yet_built`] in a given language.
pub fn proto_not_yet_built_in(language: Language, what: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("noch nicht gebaut: {what}", what = what),
        Language::English => format!("not built yet: {what}", what = what),
    }
}

/// Postausgang: {reason}
pub fn proto_outbox(reason: impl std::fmt::Display) -> String {
    proto_outbox_in(crate::language(), reason)
}

/// [`proto_outbox`] in a given language.
pub fn proto_outbox_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Postausgang: {reason}", reason = reason),
        Language::English => format!("Outgoing server: {reason}", reason = reason),
    }
}

/// überlange Zeile vor STARTTLS
pub fn proto_overlong_line_before_starttls() -> &'static str {
    proto_overlong_line_before_starttls_in(crate::language())
}

/// [`proto_overlong_line_before_starttls`] in a given language.
pub fn proto_overlong_line_before_starttls_in(language: Language) -> &'static str {
    match language {
        Language::German => "überlange Zeile vor STARTTLS",
        Language::English => "overlong line before STARTTLS",
    }
}

/// Der Server blättert nicht weiter
pub fn proto_paging_stuck() -> &'static str {
    proto_paging_stuck_in(crate::language())
}

/// [`proto_paging_stuck`] in a given language.
pub fn proto_paging_stuck_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Server blättert nicht weiter",
        Language::English => "The server does not page any further",
    }
}

/// der Anbieter nennt kein Konto
pub fn proto_provider_names_no_account() -> &'static str {
    proto_provider_names_no_account_in(crate::language())
}

/// [`proto_provider_names_no_account`] in a given language.
pub fn proto_provider_names_no_account_in(language: Language) -> &'static str {
    match language {
        Language::German => "der Anbieter nennt kein Konto",
        Language::English => "the provider names no account",
    }
}

/// der Anbieter nennt keine E-Mail-Adresse
pub fn proto_provider_names_no_address() -> &'static str {
    proto_provider_names_no_address_in(crate::language())
}

/// [`proto_provider_names_no_address`] in a given language.
pub fn proto_provider_names_no_address_in(language: Language) -> &'static str {
    match language {
        Language::German => "der Anbieter nennt keine E-Mail-Adresse",
        Language::English => "the provider names no email address",
    }
}

/// der Server hat den Push-Strom beendet
pub fn proto_push_stream_ended() -> &'static str {
    proto_push_stream_ended_in(crate::language())
}

/// [`proto_push_stream_ended`] in a given language.
pub fn proto_push_stream_ended_in(language: Language) -> &'static str {
    match language {
        Language::German => "der Server hat den Push-Strom beendet",
        Language::English => "the server ended the push stream",
    }
}

/// Push-Strom ohne Lebenszeichen
pub fn proto_push_stream_silent() -> &'static str {
    proto_push_stream_silent_in(crate::language())
}

/// [`proto_push_stream_silent`] in a given language.
pub fn proto_push_stream_silent_in(language: Language) -> &'static str {
    match language {
        Language::German => "Push-Strom ohne Lebenszeichen",
        Language::English => "push stream without a sign of life",
    }
}

/// Suche abgelehnt: {reason}
pub fn proto_search_rejected(reason: impl std::fmt::Display) -> String {
    proto_search_rejected_in(crate::language(), reason)
}

/// [`proto_search_rejected`] in a given language.
pub fn proto_search_rejected_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Suche abgelehnt: {reason}", reason = reason),
        Language::English => format!("Search rejected: {reason}", reason = reason),
    }
}

/// Sitzungsdokument: {error}
pub fn proto_session_document(error: impl std::fmt::Display) -> String {
    proto_session_document_in(crate::language(), error)
}

/// [`proto_session_document`] in a given language.
pub fn proto_session_document_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Sitzungsdokument: {error}", error = error),
        Language::English => format!("Session document: {error}", error = error),
    }
}

/// {host}:{port} lehnt STARTTLS ab: {completion}
pub fn proto_starttls_refused(host: impl std::fmt::Display, port: impl std::fmt::Display, completion: impl std::fmt::Display) -> String {
    proto_starttls_refused_in(crate::language(), host, port, completion)
}

/// [`proto_starttls_refused`] in a given language.
pub fn proto_starttls_refused_in(language: Language, host: impl std::fmt::Display, port: impl std::fmt::Display, completion: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{host}:{port} lehnt STARTTLS ab: {completion}", host = host, port = port, completion = completion),
        Language::English => format!("{host}:{port} refuses STARTTLS: {completion}", host = host, port = port, completion = completion),
    }
}

/// Einlieferung abgelehnt: {kind} {description}
pub fn proto_submission_rejected(kind: impl std::fmt::Display, description: impl std::fmt::Display) -> String {
    proto_submission_rejected_in(crate::language(), kind, description)
}

/// [`proto_submission_rejected`] in a given language.
pub fn proto_submission_rejected_in(language: Language, kind: impl std::fmt::Display, description: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Einlieferung abgelehnt: {kind} {description}", kind = kind, description = description),
        Language::English => format!("Submission rejected: {kind} {description}", kind = kind, description = description),
    }
}

/// TLS nicht einrichtbar: {error}
pub fn proto_tls_not_set_up(error: impl std::fmt::Display) -> String {
    proto_tls_not_set_up_in(crate::language(), error)
}

/// [`proto_tls_not_set_up`] in a given language.
pub fn proto_tls_not_set_up_in(language: Language, error: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("TLS nicht einrichtbar: {error}", error = error),
        Language::English => format!("TLS cannot be set up: {error}", error = error),
    }
}

/// Der Server hat Mails im Papierkorb behalten, ohne einen Grund zu nennen.
pub fn proto_trash_kept_by_server() -> &'static str {
    proto_trash_kept_by_server_in(crate::language())
}

/// [`proto_trash_kept_by_server`] in a given language.
pub fn proto_trash_kept_by_server_in(language: Language) -> &'static str {
    match language {
        Language::German => "Der Server hat Mails im Papierkorb behalten, ohne einen Grund zu nennen.",
        Language::English => "The server kept mails in the trash without giving a reason.",
    }
}

/// Server antwortet unerwartet: {reason}
pub fn proto_unexpected(reason: impl std::fmt::Display) -> String {
    proto_unexpected_in(crate::language(), reason)
}

/// [`proto_unexpected`] in a given language.
pub fn proto_unexpected_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Server antwortet unerwartet: {reason}", reason = reason),
        Language::English => format!("Unexpected server response: {reason}", reason = reason),
    }
}

/// unbekannt
///
/// Stands for an error type the server did not name.
pub fn proto_unknown() -> &'static str {
    proto_unknown_in(crate::language())
}

/// [`proto_unknown`] in a given language.
pub fn proto_unknown_in(language: Language) -> &'static str {
    match language {
        Language::German => "unbekannt",
        Language::English => "unknown",
    }
}

/// nicht erreichbar: {reason}
pub fn proto_unreachable(reason: impl std::fmt::Display) -> String {
    proto_unreachable_in(crate::language(), reason)
}

/// [`proto_unreachable`] in a given language.
pub fn proto_unreachable_in(language: Language, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("nicht erreichbar: {reason}", reason = reason),
        Language::English => format!("unreachable: {reason}", reason = reason),
    }
}

/// Hochladen abgelehnt: {status}
pub fn proto_upload_rejected(status: impl std::fmt::Display) -> String {
    proto_upload_rejected_in(crate::language(), status)
}

/// [`proto_upload_rejected`] in a given language.
pub fn proto_upload_rejected_in(language: Language, status: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Hochladen abgelehnt: {status}", status = status),
        Language::English => format!("Upload rejected: {status}", status = status),
    }
}

/// Hochladen ohne blobId
pub fn proto_upload_without_blob() -> &'static str {
    proto_upload_without_blob_in(crate::language())
}

/// [`proto_upload_without_blob`] in a given language.
pub fn proto_upload_without_blob_in(language: Language) -> &'static str {
    match language {
        Language::German => "Hochladen ohne blobId",
        Language::English => "Upload without blobId",
    }
}

/// Alle Kennungen
pub fn proto_what_all_ids() -> &'static str {
    proto_what_all_ids_in(crate::language())
}

/// [`proto_what_all_ids`] in a given language.
pub fn proto_what_all_ids_in(language: Language) -> &'static str {
    match language {
        Language::German => "Alle Kennungen",
        Language::English => "All ids",
    }
}

/// Ordner anlegen
pub fn proto_what_create_folder() -> &'static str {
    proto_what_create_folder_in(crate::language())
}

/// [`proto_what_create_folder`] in a given language.
pub fn proto_what_create_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ordner anlegen",
        Language::English => "Creating a folder",
    }
}

/// Gesendet-Ordner anlegen
pub fn proto_what_create_sent_folder() -> &'static str {
    proto_what_create_sent_folder_in(crate::language())
}

/// [`proto_what_create_sent_folder`] in a given language.
pub fn proto_what_create_sent_folder_in(language: Language) -> &'static str {
    match language {
        Language::German => "Gesendet-Ordner anlegen",
        Language::English => "Creating the Sent folder",
    }
}

/// Papierkorb leeren
pub fn proto_what_empty_trash() -> &'static str {
    proto_what_empty_trash_in(crate::language())
}

/// [`proto_what_empty_trash`] in a given language.
pub fn proto_what_empty_trash_in(language: Language) -> &'static str {
    match language {
        Language::German => "Papierkorb leeren",
        Language::English => "Emptying the trash",
    }
}

/// Kopfzeilen nach Kennung
pub fn proto_what_headers_by_id() -> &'static str {
    proto_what_headers_by_id_in(crate::language())
}

/// [`proto_what_headers_by_id`] in a given language.
pub fn proto_what_headers_by_id_in(language: Language) -> &'static str {
    match language {
        Language::German => "Kopfzeilen nach Kennung",
        Language::English => "Headers by id",
    }
}

/// Ältere Mails nachholen
pub fn proto_what_older_mails() -> &'static str {
    proto_what_older_mails_in(crate::language())
}

/// [`proto_what_older_mails`] in a given language.
pub fn proto_what_older_mails_in(language: Language) -> &'static str {
    match language {
        Language::German => "Ältere Mails nachholen",
        Language::English => "Fetching older mails",
    }
}

/// Rohfassung am Fundort
pub fn proto_what_raw_at_location() -> &'static str {
    proto_what_raw_at_location_in(crate::language())
}

/// [`proto_what_raw_at_location`] in a given language.
pub fn proto_what_raw_at_location_in(language: Language) -> &'static str {
    match language {
        Language::German => "Rohfassung am Fundort",
        Language::English => "The raw message where it was found",
    }
}

/// Suche auf dem Server
pub fn proto_what_server_search() -> &'static str {
    proto_what_server_search_in(crate::language())
}

/// [`proto_what_server_search`] in a given language.
pub fn proto_what_server_search_in(language: Language) -> &'static str {
    match language {
        Language::German => "Suche auf dem Server",
        Language::English => "Search on the server",
    }
}

/// Das Gespräch hat keine Nachricht.
pub fn shape_empty() -> &'static str {
    shape_empty_in(crate::language())
}

/// [`shape_empty`] in a given language.
pub fn shape_empty_in(language: Language) -> &'static str {
    match language {
        Language::German => "Das Gespräch hat keine Nachricht.",
        Language::English => "The conversation has no message.",
    }
}

/// „{field}“ ist leer
pub fn shape_field_empty(field: impl std::fmt::Display) -> String {
    shape_field_empty_in(crate::language(), field)
}

/// [`shape_field_empty`] in a given language.
pub fn shape_field_empty_in(language: Language, field: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{field}“ ist leer", field = field),
        Language::English => format!("“{field}” is empty", field = field),
    }
}

/// das Feld „{field}“ fehlt
pub fn shape_field_missing(field: impl std::fmt::Display) -> String {
    shape_field_missing_in(crate::language(), field)
}

/// [`shape_field_missing`] in a given language.
pub fn shape_field_missing_in(language: Language, field: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("das Feld „{field}“ fehlt", field = field),
        Language::English => format!("the field “{field}” is missing", field = field),
    }
}

/// „{field}“ ist kein Text
pub fn shape_field_not_text(field: impl std::fmt::Display) -> String {
    shape_field_not_text_in(crate::language(), field)
}

/// [`shape_field_not_text`] in a given language.
pub fn shape_field_not_text_in(language: Language, field: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{field}“ ist kein Text", field = field),
        Language::English => format!("“{field}” is no text", field = field),
    }
}

/// Die Kennung der Anfrage taugt nicht.
pub fn shape_invalid_id() -> &'static str {
    shape_invalid_id_in(crate::language())
}

/// [`shape_invalid_id`] in a given language.
pub fn shape_invalid_id_in(language: Language) -> &'static str {
    match language {
        Language::German => "Die Kennung der Anfrage taugt nicht.",
        Language::English => "The id of the request is unusable.",
    }
}

/// die Antwort hat {lines} Zeilen statt {expected}
pub fn shape_line_count(lines: u64, expected: u64) -> String {
    shape_line_count_in(crate::language(), lines, expected)
}

/// [`shape_line_count`] in a given language.
pub fn shape_line_count_in(language: Language, lines: u64, expected: u64) -> String {
    match language {
        Language::German => format!("die Antwort hat {lines} Zeilen statt {expected}", lines = lines, expected = expected),
        Language::English => format!("the answer has {lines} lines instead of {expected}", lines = lines, expected = expected),
    }
}

/// eine Zeile der Antwort ist leer
pub fn shape_line_empty() -> &'static str {
    shape_line_empty_in(crate::language())
}

/// [`shape_line_empty`] in a given language.
pub fn shape_line_empty_in(language: Language) -> &'static str {
    match language {
        Language::German => "eine Zeile der Antwort ist leer",
        Language::English => "a line of the answer is empty",
    }
}

/// ein Bild fehlt in der Antwort oder steht an anderer Stelle
pub fn shape_marker_lost() -> &'static str {
    shape_marker_lost_in(crate::language())
}

/// [`shape_marker_lost`] in a given language.
pub fn shape_marker_lost_in(language: Language) -> &'static str {
    match language {
        Language::German => "ein Bild fehlt in der Antwort oder steht an anderer Stelle",
        Language::English => "an image is missing from the answer or is in another place",
    }
}

/// kein gültiges JSON
pub fn shape_no_json() -> &'static str {
    shape_no_json_in(crate::language())
}

/// [`shape_no_json`] in a given language.
pub fn shape_no_json_in(language: Language) -> &'static str {
    match language {
        Language::German => "kein gültiges JSON",
        Language::English => "no valid JSON",
    }
}

/// kein JSON-Objekt
pub fn shape_no_json_object() -> &'static str {
    shape_no_json_object_in(crate::language())
}

/// [`shape_no_json_object`] in a given language.
pub fn shape_no_json_object_in(language: Language) -> &'static str {
    match language {
        Language::German => "kein JSON-Objekt",
        Language::English => "no JSON object",
    }
}

/// der neue Text hat {chars} Zeichen, höchstens {limit}
pub fn shape_own_text_too_long(chars: u64, limit: u64) -> String {
    shape_own_text_too_long_in(crate::language(), chars, limit)
}

/// [`shape_own_text_too_long`] in a given language.
pub fn shape_own_text_too_long_in(language: Language, chars: u64, limit: u64) -> String {
    match language {
        Language::German => format!("der neue Text hat {chars} Zeichen, höchstens {limit}", chars = chars, limit = limit),
        Language::English => format!("the new text has {chars} characters, at most {limit}", chars = chars, limit = limit),
    }
}

/// die Antwort kündigt den Text nur an
pub fn shape_preamble() -> &'static str {
    shape_preamble_in(crate::language())
}

/// [`shape_preamble`] in a given language.
pub fn shape_preamble_in(language: Language) -> &'static str {
    match language {
        Language::German => "die Antwort kündigt den Text nur an",
        Language::English => "the answer only announces the text",
    }
}

/// die Antwort hat {bytes} Bytes, höchstens {limit}
pub fn shape_reply_too_long(bytes: u64, limit: u64) -> String {
    shape_reply_too_long_in(crate::language(), bytes, limit)
}

/// [`shape_reply_too_long`] in a given language.
pub fn shape_reply_too_long_in(language: Language, bytes: u64, limit: u64) -> String {
    match language {
        Language::German => format!("die Antwort hat {bytes} Bytes, höchstens {limit}", bytes = bytes, limit = limit),
        Language::English => format!("the reply has {bytes} bytes, at most {limit}", bytes = bytes, limit = limit),
    }
}

/// die Zusammenfassung hat {chars} Zeichen, höchstens {limit}
pub fn shape_summary_too_long(chars: u64, limit: u64) -> String {
    shape_summary_too_long_in(crate::language(), chars, limit)
}

/// [`shape_summary_too_long`] in a given language.
pub fn shape_summary_too_long_in(language: Language, chars: u64, limit: u64) -> String {
    match language {
        Language::German => format!("die Zusammenfassung hat {chars} Zeichen, höchstens {limit}", chars = chars, limit = limit),
        Language::English => format!("the summary has {chars} characters, at most {limit}", chars = chars, limit = limit),
    }
}

/// Die Sicherung vor Fassung {name} ließ sich nicht schreiben, nichts geändert: {reason}
pub fn store_backup_failed(name: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    store_backup_failed_in(crate::language(), name, reason)
}

/// [`store_backup_failed`] in a given language.
pub fn store_backup_failed_in(language: Language, name: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Die Sicherung vor Fassung {name} ließ sich nicht schreiben, nichts geändert: {reason}", name = name, reason = reason),
        Language::English => format!("The backup before version {name} could not be written, nothing changed: {reason}", name = name, reason = reason),
    }
}

/// Die Datenbank ließ sich nicht auf Fassung {name} bringen und ist unverändert: {source}
pub fn store_migration_failed(name: impl std::fmt::Display, source: impl std::fmt::Display) -> String {
    store_migration_failed_in(crate::language(), name, source)
}

/// [`store_migration_failed`] in a given language.
pub fn store_migration_failed_in(language: Language, name: impl std::fmt::Display, source: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Die Datenbank ließ sich nicht auf Fassung {name} bringen und ist unverändert: {source}", name = name, source = source),
        Language::English => format!("The database could not be brought to version {name} and is unchanged: {source}", name = name, source = source),
    }
}

/// {path} ist kein UTF-8
pub fn store_not_utf8(path: impl std::fmt::Display) -> String {
    store_not_utf8_in(crate::language(), path)
}

/// [`store_not_utf8`] in a given language.
pub fn store_not_utf8_in(language: Language, path: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("{path} ist kein UTF-8", path = path),
        Language::English => format!("{path} is not UTF-8", path = path),
    }
}
