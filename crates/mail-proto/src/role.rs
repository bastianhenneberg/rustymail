//! Welcher Ordner eine Rolle hat, auch wenn der Server sie nicht nennt.

use crate::Folder;

/// Die Namen, unter denen ein Ordner mit dieser Rolle sonst noch auftaucht.
///
/// Nur der Rückfall. Die Rolle (SPECIAL-USE, RFC 6154) ist die verlässliche
/// Antwort — aber längst nicht jeder Server gibt sie heraus. Die Liste ist
/// bewusst fest und kein „enthält sent": Ein Ordner „Rechnungen gesendet
/// 2024" ist nicht der Postausgang.
fn names_for(role: &str) -> &'static [&'static str] {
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
}

/// Sucht einen Ordner mit dieser Rolle — erst über die Rolle, dann über den
/// Namen.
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
            // Auch den letzten Pfadteil prüfen: „INBOX.Gesendet" heisst in
            // der Liste so, der Ordner aber „Gesendet".
            let last_segment = full.rsplit(['/', '.']).next().unwrap_or(&full).to_owned();
            names.contains(&full.as_str())
                || names.contains(&last_segment.as_str())
                || names.contains(&entry.name.to_lowercase().as_str())
        })
        // Gmail hat kein Archiv: Archivieren heisst dort, dass die Mail nur
        // noch unter „Alle Nachrichten" (\All) steht.
        .or_else(|| {
            folders
                .iter()
                .find(|entry| role == "archive" && entry.role.as_deref() == Some("all"))
        })
        .map(|entry| entry.path.clone())
}
