// Generated from crates/mail-texts/texts/*.toml by `TEXTS_WRITE=1 cargo test -p mail-texts`. Do not edit.
// Source: texts/desktop.toml

use crate::Language;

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

/// Archiviert / {count} archiviert
pub fn archived(count: u64) -> String {
    archived_in(crate::language(), count)
}

/// [`archived`] in a given language.
pub fn archived_in(language: Language, count: u64) -> String {
    match (language, count == 1) {
        (Language::German, true) => "Archiviert".to_owned(),
        (Language::German, false) => format!("{count} archiviert", count = count),
        (Language::English, true) => "Archived".to_owned(),
        (Language::English, false) => format!("{count} archived", count = count),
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

/// „{name}“ ließ sich nicht lesen: {reason}
pub fn file_unreadable(name: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    file_unreadable_in(crate::language(), name, reason)
}

/// [`file_unreadable`] in a given language.
pub fn file_unreadable_in(language: Language, name: impl std::fmt::Display, reason: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("„{name}“ ließ sich nicht lesen: {reason}", name = name, reason = reason),
        Language::English => format!("“{name}” could not be read: {reason}", name = name, reason = reason),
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
pub fn keyring_unreadable(reason: impl std::fmt::Display) -> String {
    keyring_unreadable_in(crate::language(), reason)
}

/// [`keyring_unreadable`] in a given language.
pub fn keyring_unreadable_in(language: Language, reason: impl std::fmt::Display) -> String {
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
pub fn searched_on_server_except(folders: impl std::fmt::Display) -> String {
    searched_on_server_except_in(crate::language(), folders)
}

/// [`searched_on_server_except`] in a given language.
pub fn searched_on_server_except_in(language: Language, folders: impl std::fmt::Display) -> String {
    match language {
        Language::German => format!("Auch auf dem Server gesucht — nicht in {folders}.", folders = folders),
        Language::English => format!("Searched on the server too — not in {folders}.", folders = folders),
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

/// An
pub fn to_label() -> &'static str {
    to_label_in(crate::language())
}

/// [`to_label`] in a given language.
pub fn to_label_in(language: Language) -> &'static str {
    match language {
        Language::German => "An",
        Language::English => "To",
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
