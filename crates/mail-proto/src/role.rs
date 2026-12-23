//! Which folder has a role, even if the server does not name it.

use crate::Folder;

/// The other names under which a folder with this role shows up.
///
/// Only the fallback. The role (SPECIAL-USE, RFC 6154) is the reliable
/// answer — but far from every server hands it out. The list is fixed on
/// purpose and not a "contains sent": a folder "Rechnungen gesendet
/// 2024" is not the sent folder.
fn names_for(role: &str) -> &'static [&'static str] {
    // i18n: keep-start — folder names on foreign servers, recognised in every language
    match role {
        "sent" => &[
            "sent",
            "gesendet",
            "sent items",
            "sent messages",
            "gesendete elemente",
            "gesendete objekte",
        ],
        "trash" => &[
            "trash",
            "papierkorb",
            "deleted items",
            "deleted messages",
            "geloeschte elemente",
            "gelöschte elemente",
        ],
        "archive" => &["archive", "archiv", "archives"],
        "drafts" => &["drafts", "entwürfe", "entwuerfe"],
        "junk" => &["junk", "spam", "junk mail", "junk e-mail"],
        _ => &[],
    }
    // i18n: keep-end
}

/// Looks for a folder with this role — first by the role, then by the
/// name.
pub fn folder_with_role(folders: &[Folder], role: &str) -> Option<String> {
    if let Some(by_role) = folders
        .iter()
        .find(|entry| entry.role.as_deref() == Some(role))
    {
        return Some(by_role.path.clone());
    }

    let names = names_for(role);
    folders
        .iter()
        .find(|entry| {
            let full = entry.path.to_lowercase();
            // Check the last path segment too: "INBOX.Gesendet" is called
            // that in the list, but the folder is "Gesendet".
            let last_segment = full.rsplit(['/', '.']).next().unwrap_or(&full).to_owned();
            names.contains(&full.as_str())
                || names.contains(&last_segment.as_str())
                || names.contains(&entry.name.to_lowercase().as_str())
        })
        // Gmail has no archive: archiving there means the mail only remains
        // under "All Mail" (\All).
        .or_else(|| {
            folders
                .iter()
                .find(|entry| role == "archive" && entry.role.as_deref() == Some("all"))
        })
        .map(|entry| entry.path.clone())
}
