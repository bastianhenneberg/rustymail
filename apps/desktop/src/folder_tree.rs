//! Folders under an account as a tree (#11775): every folder sits one small
//! step to the right of its account, and a subfolder one more step to the
//! right of its parent, directly below it.
//!
//! The core does not hand the delimiter or a parent to the interface
//! (`OrdnerAnsicht` has only `pfad` and `beschriftung`). For IMAP both are
//! still there: the label is the last segment of the path, so the character
//! in front of it is the delimiter (`Archiv/2025`, `2025` → `/`). JMAP
//! addresses a mailbox by its id, the label is no suffix of it, and every
//! folder stays on the first level — a parent for JMAP needs the core.

use std::collections::HashMap;

use mail_core::OrdnerAnsicht;

/// One step of indentation in the sidebar, in pixels: the step under the
/// account and again per level below. The sidebar is laid out on a 4 px
/// grid (row padding 8, gaps 6 and 10), and 12 is three of those — enough
/// to read as "belongs to", small enough to leave long names their room.
pub(crate) const INDENT_STEP: f32 = 12.0;

/// The delimiter of an IMAP path, read from where the label starts, or
/// `None` if the folder sits on the top level or is no IMAP path at all.
fn delimiter(folder: &OrdnerAnsicht) -> Option<char> {
    let parent_part = folder.pfad.strip_suffix(folder.beschriftung.as_str())?;
    if folder.beschriftung.is_empty() {
        return None;
    }
    let delimiter = parent_part.chars().next_back()?;
    // A label that merely ends like the path ("Sent" in "MySent") is no
    // segment: a delimiter is never a letter or a digit.
    (!delimiter.is_alphanumeric()).then_some(delimiter)
}

/// The paths of all ancestors, nearest first: `a/b/c` → `a/b`, `a`.
fn ancestors(folder: &OrdnerAnsicht) -> Vec<&str> {
    let Some(delimiter) = delimiter(folder) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    let mut rest = folder.pfad.as_str();
    while let Some((parent, _)) = rest.rsplit_once(delimiter) {
        if parent.is_empty() {
            break;
        }
        paths.push(parent);
        rest = parent;
    }
    paths
}

/// The folders in the order they are shown, each with its level (0 is
/// directly under the account). `sorted` comes in the order the sidebar
/// wants among siblings; a folder moves directly below its nearest parent
/// that is in the list, and its own subfolders follow it. A folder whose
/// parents are all missing (not subscribed, say) stays on its own level 0.
pub(crate) fn tree<'a>(sorted: &[&'a OrdnerAnsicht]) -> Vec<(&'a OrdnerAnsicht, usize)> {
    let position: HashMap<&str, usize> = sorted
        .iter()
        .enumerate()
        .map(|(index, folder)| (folder.pfad.as_str(), index))
        .collect();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); sorted.len()];
    let mut roots = Vec::new();
    for (index, folder) in sorted.iter().enumerate() {
        let parent = ancestors(folder)
            .into_iter()
            .find_map(|path| position.get(path).copied())
            .filter(|parent| *parent != index);
        match parent {
            Some(parent) => children[parent].push(index),
            None => roots.push(index),
        }
    }

    let mut shown = Vec::with_capacity(sorted.len());
    let mut stack: Vec<(usize, usize)> = roots.into_iter().rev().map(|root| (root, 0)).collect();
    while let Some((index, level)) = stack.pop() {
        shown.push((sorted[index], level));
        stack.extend(
            children[index]
                .iter()
                .rev()
                .map(|child| (*child, level + 1)),
        );
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_core::Ordnerrolle;

    fn folder(path: &str, label: &str) -> OrdnerAnsicht {
        OrdnerAnsicht {
            id: format!("k/{path}"),
            pfad: path.into(),
            beschriftung: label.into(),
            rolle: Ordnerrolle::Sonstiger,
            gesamt: 0,
            ungelesen: 0,
            serverrolle: None,
        }
    }

    fn shown(folders: &[OrdnerAnsicht]) -> Vec<(String, usize)> {
        let sorted: Vec<&OrdnerAnsicht> = folders.iter().collect();
        tree(&sorted)
            .into_iter()
            .map(|(folder, level)| (folder.pfad.clone(), level))
            .collect()
    }

    fn expected(rows: &[(&str, usize)]) -> Vec<(String, usize)> {
        rows.iter()
            .map(|(path, level)| ((*path).to_owned(), *level))
            .collect()
    }

    #[test]
    fn subfolders_move_below_their_parent_one_level_deeper() {
        let folders = [
            folder("INBOX", "INBOX"),
            folder("2025", "2025"),
            folder("Archiv", "Archiv"),
            folder("Archiv/2025", "2025"),
            folder("Archiv/2025/Q1", "Q1"),
            folder("Archiv/2024", "2024"),
            folder("Projekte", "Projekte"),
        ];
        assert_eq!(
            shown(&folders),
            expected(&[
                ("INBOX", 0),
                ("2025", 0),
                ("Archiv", 0),
                ("Archiv/2025", 1),
                ("Archiv/2025/Q1", 2),
                ("Archiv/2024", 1),
                ("Projekte", 0),
            ])
        );
    }

    /// Dovecot and Courier separate with a dot.
    #[test]
    fn a_dot_is_a_delimiter_too() {
        let folders = [
            folder("INBOX", "INBOX"),
            folder("INBOX.Rechnungen", "Rechnungen"),
        ];
        assert_eq!(
            shown(&folders),
            expected(&[("INBOX", 0), ("INBOX.Rechnungen", 1)])
        );
    }

    /// A missing parent does not hide the child; a missing middle level
    /// hangs it on the nearest ancestor that is there.
    #[test]
    fn missing_parents_are_skipped() {
        let folders = [
            folder("Kunden", "Kunden"),
            folder("Kunden/Alt/Meier", "Meier"),
            folder("Weg/Einzeln", "Einzeln"),
        ];
        assert_eq!(
            shown(&folders),
            expected(&[("Kunden", 0), ("Kunden/Alt/Meier", 1), ("Weg/Einzeln", 0)])
        );
    }

    /// JMAP: the path is an id, the label no segment of it.
    #[test]
    fn without_a_path_every_folder_stays_on_the_first_level() {
        let folders = [
            folder("a1", "Posteingang"),
            folder("b7", "Archiv"),
            folder("c3", "MySent"),
            folder("MySent", "Sent"),
        ];
        assert_eq!(
            shown(&folders),
            expected(&[("a1", 0), ("b7", 0), ("c3", 0), ("MySent", 0)])
        );
    }
}
