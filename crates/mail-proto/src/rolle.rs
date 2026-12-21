//! Welcher Ordner eine Rolle hat, auch wenn der Server sie nicht nennt.

use crate::Ordner;

/// Die Namen, unter denen ein Ordner mit dieser Rolle sonst noch auftaucht.
///
/// Nur der Rückfall. Die Rolle (SPECIAL-USE, RFC 6154) ist die verlässliche
/// Antwort — aber längst nicht jeder Server gibt sie heraus. Die Liste ist
/// bewusst fest und kein „enthält sent": Ein Ordner „Rechnungen gesendet
/// 2024" ist nicht der Postausgang.
fn namen_fuer(rolle: &str) -> &'static [&'static str] {
    match rolle {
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
pub fn ordner_mit_rolle(ordner: &[Ordner], rolle: &str) -> Option<String> {
    if let Some(ueber_rolle) = ordner
        .iter()
        .find(|eintrag| eintrag.rolle.as_deref() == Some(rolle))
    {
        return Some(ueber_rolle.pfad.clone());
    }

    let namen = namen_fuer(rolle);
    ordner
        .iter()
        .find(|eintrag| {
            let voll = eintrag.pfad.to_lowercase();
            // Auch den letzten Pfadteil prüfen: „INBOX.Gesendet" heisst in
            // der Liste so, der Ordner aber „Gesendet".
            let letzter = voll.rsplit(['/', '.']).next().unwrap_or(&voll).to_owned();
            namen.contains(&voll.as_str())
                || namen.contains(&letzter.as_str())
                || namen.contains(&eintrag.name.to_lowercase().as_str())
        })
        // Gmail hat kein Archiv: Archivieren heisst dort, dass die Mail nur
        // noch unter „Alle Nachrichten" (\All) steht.
        .or_else(|| {
            ordner
                .iter()
                .find(|eintrag| rolle == "archive" && eintrag.rolle.as_deref() == Some("all"))
        })
        .map(|eintrag| eintrag.pfad.clone())
}
