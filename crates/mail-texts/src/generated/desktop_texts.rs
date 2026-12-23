// Generated from crates/mail-texts/texts/*.toml by `TEXTS_WRITE=1 cargo test -p mail-texts`. Do not edit.
// Source: texts/desktop.toml

use crate::Language;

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
