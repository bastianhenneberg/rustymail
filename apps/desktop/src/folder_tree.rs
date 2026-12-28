//! Folders under an account as a tree (#11775): every folder sits one small
//! step to the right of its account, and a subfolder one more step to the
//! right of its parent, directly below it.
//!
//! The parent comes from the core (`FolderInfo::parent_id`): from JMAP
//! `parentId`, for IMAP from path and delimiter, always a folder of the same
//! list. Nothing is guessed here.

use std::collections::HashMap;

use mail_core::FolderInfo;

/// One step of indentation in the sidebar, in pixels: the step under the
/// account and again per level below. The sidebar is laid out on a 4 px
/// grid (row padding 8, gaps 6 and 10), and 12 is three of those — enough
/// to read as "belongs to", small enough to leave long names their room.
pub(crate) const INDENT_STEP: f32 = 12.0;

/// System folders in a fixed order, then the own ones by name — the order
/// among siblings, in the sidebar and in "Verschieben nach".
pub(crate) fn sorted<'a>(folders: impl IntoIterator<Item = &'a FolderInfo>) -> Vec<&'a FolderInfo> {
    let mut sorted: Vec<&FolderInfo> = folders.into_iter().collect();
    sorted.sort_by(|a, b| {
        crate::folder_rank(&a.role)
            .cmp(&crate::folder_rank(&b.role))
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
    });
    sorted
}

/// The folders in the order they are shown, each with its level (0 is
/// directly under the account). `sorted` comes in the order the sidebar
/// wants among siblings; a folder moves directly below its parent, and its
/// own subfolders follow it. A folder whose parent is not in the list stays
/// on level 0 rather than disappear.
pub(crate) fn tree<'a>(sorted: &[&'a FolderInfo]) -> Vec<(&'a FolderInfo, usize)> {
    let position: HashMap<&str, usize> = sorted
        .iter()
        .enumerate()
        .map(|(index, folder)| (folder.id.as_str(), index))
        .collect();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); sorted.len()];
    let mut roots = Vec::new();
    for (index, folder) in sorted.iter().enumerate() {
        let parent = folder
            .parent_id
            .as_deref()
            .and_then(|parent| position.get(parent).copied())
            .filter(|parent| *parent != index);
        match parent {
            Some(parent) => children[parent].push(index),
            None => roots.push(index),
        }
    }

    // A walk from the roots: a cycle (which no server should send) is never
    // reached from a root and cannot loop here, but its folders would be
    // lost — they are added at the end on level 0.
    let mut shown = Vec::with_capacity(sorted.len());
    let mut seen = vec![false; sorted.len()];
    let mut stack: Vec<(usize, usize)> = roots.into_iter().rev().map(|root| (root, 0)).collect();
    while let Some((index, level)) = stack.pop() {
        if std::mem::replace(&mut seen[index], true) {
            continue;
        }
        shown.push((sorted[index], level));
        stack.extend(
            children[index]
                .iter()
                .rev()
                .map(|child| (*child, level + 1)),
        );
    }
    shown.extend(
        sorted
            .iter()
            .enumerate()
            .filter(|(index, _)| !seen[*index])
            .map(|(_, folder)| (*folder, 0)),
    );
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_core::FolderRole;

    fn folder(id: &str, parent: Option<&str>) -> FolderInfo {
        FolderInfo {
            id: id.into(),
            path: id.into(),
            label: id.into(),
            role: FolderRole::Other,
            total: 0,
            unread: 0,
            server_role: None,
            parent_id: parent.map(str::to_owned),
        }
    }

    fn shown(folders: &[FolderInfo]) -> Vec<(String, usize)> {
        let sorted: Vec<&FolderInfo> = folders.iter().collect();
        tree(&sorted)
            .into_iter()
            .map(|(folder, level)| (folder.id.clone(), level))
            .collect()
    }

    fn expected(rows: &[(&str, usize)]) -> Vec<(String, usize)> {
        rows.iter()
            .map(|(id, level)| ((*id).to_owned(), *level))
            .collect()
    }

    #[test]
    fn subfolders_move_below_their_parent_one_level_deeper() {
        let folders = [
            folder("INBOX", None),
            folder("2025", None),
            folder("Archiv", None),
            folder("Archiv/2025", Some("Archiv")),
            folder("Archiv/2025/Q1", Some("Archiv/2025")),
            folder("Archiv/2024", Some("Archiv")),
            folder("Projekte", None),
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

    /// JMAP ids say nothing about the tree: only `parent_id` does, and a
    /// child sorted before its parent still lands below it.
    #[test]
    fn jmap_ids_follow_parent_id_even_when_sorted_before_the_parent() {
        let folders = [
            folder("m1", None),
            folder("m9", Some("m7")),
            folder("m7", None),
        ];
        assert_eq!(
            shown(&folders),
            expected(&[("m1", 0), ("m7", 0), ("m9", 1)])
        );
    }

    /// A parent that is not in the list does not hide the child.
    #[test]
    fn a_missing_parent_leaves_the_folder_on_the_first_level() {
        let folders = [folder("Kunden", None), folder("Weg/Einzeln", Some("Weg"))];
        assert_eq!(
            shown(&folders),
            expected(&[("Kunden", 0), ("Weg/Einzeln", 0)])
        );
    }

    /// No server should send a cycle; if one does, nothing gets lost.
    #[test]
    fn a_cycle_loses_no_folder() {
        let folders = [
            folder("a", Some("b")),
            folder("b", Some("a")),
            folder("c", None),
        ];
        assert_eq!(shown(&folders), expected(&[("c", 0), ("a", 0), ("b", 0)]));
    }
}
