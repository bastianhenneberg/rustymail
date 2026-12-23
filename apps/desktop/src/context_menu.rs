//! Das Kontextmenü an einem Gespräch der Liste (Rechtsklick, Umschalt+F10).
//!
//! **Wofür es gilt.** Für das angeklickte Gespräch — nicht für das, das
//! gerade offen ist. Gehört das angeklickte zur Auswahl, gilt es für die
//! ganze Auswahl (wie in Thunderbird und Outlook). Dieselbe Regel nimmt das
//! Ziehen (`dragged_for`): Was man greift, ist, was man bewegt.
//!
//! **Was es anbietet.** Nur, was das Konto kann. Archiv, Spam und Papierkorb
//! werden nach derselben Regel gesucht wie beim Wegräumen im Kern
//! (`mail_core::ordner_fuer_rolle`): Fehlt der Ordner, ist der Eintrag aus.
//! Antworten und Weiterleiten gibt es nur für ein einzelnes Gespräch.
//!
//! Tastenkürzel stehen keine daneben: Für diese Aktionen gibt es (noch)
//! keine.

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{ComposeKind, FolderInfo, FolderRole};

use crate::{Mailbox, Symbol};

/// Die Gespräche, auf die eine Aktion wirkt — alle aus einem Ordner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub folder_id: String,
    pub thread_ids: Vec<String>,
}

impl Target {
    pub(crate) fn single(folder_id: String, thread_id: String) -> Self {
        Self {
            folder_id,
            thread_ids: vec![thread_id],
        }
    }

    /// Ob das Gespräch `thread_id` aus `folder_id` dazugehört.
    pub(crate) fn contains(&self, folder_id: &str, thread_id: &str) -> bool {
        self.folder_id == folder_id && self.thread_ids.iter().any(|id| id == thread_id)
    }
}

/// Worauf ein Rechtsklick (oder ein Griff zum Ziehen) wirkt: die Auswahl,
/// wenn das Angeklickte dazugehört, sonst nur das Angeklickte. Welches
/// Gespräch gerade offen ist, spielt keine Rolle.
///
/// `selection` in Listenreihenfolge, wie `selection_in_list` sie liefert.
pub(crate) fn choose_target(clicked: &str, selection: Vec<String>) -> Vec<String> {
    if selection.iter().any(|choice| choice == clicked) {
        selection
    } else {
        vec![clicked.to_owned()]
    }
}

/// Was das Menü über sein Ziel wissen muss, gelesen beim Öffnen.
/// Also read by the selection bar (`multi_select.rs`).
#[derive(Debug, Default)]
pub(crate) struct State {
    /// Eines der Gespräche ist ungelesen → „Als gelesen markieren".
    pub(crate) unread: bool,
    /// Alle sind markiert → „Markierung entfernen".
    pub(crate) flagged: bool,
    pub(crate) archive: Option<String>,
    /// Kennung und Anzeigename — der Name steht in der Quittung.
    pub(crate) spam: Option<(String, String)>,
    pub(crate) trash: Option<String>,
    /// Wohin „Verschieben nach" führen kann: (Kennung, Anzeigename).
    pub(crate) filing_places: Vec<(String, String)>,
}

/// Der Ordner zur Rolle — außer es ist der, aus dem das Ziel kommt.
fn elsewhere(folder: &[FolderInfo], role: FolderRole, from: &str) -> Option<String> {
    mail_core::folder_info_for_role(folder, role)
        .map(|found| found.id.clone())
        .filter(|id| id != from)
}

/// Die Ordner eines Kontos, in die ein Gespräch aus `from` verschoben werden
/// kann: derselbe Konto, nicht `from` selbst und nicht „Schlummern" (dorthin
/// gehört eine Zeit).
fn filing_places(folder: &[FolderInfo], from: &str) -> Vec<(String, String)> {
    folder
        .iter()
        .filter(|folder| folder.role != FolderRole::Snoozed)
        .filter(|folder| crate::drag::may_file(from, &folder.id))
        .map(|folder| (folder.id.clone(), crate::folder_display_name(folder)))
        .collect()
}

impl Mailbox {
    /// Das Ziel eines Rechtsklicks auf die Zeile `position` der Liste.
    pub(crate) fn target_row(&self, position: usize) -> Option<Target> {
        let folder_id = self.selected_folder.clone()?;
        let row = self.threads.get(position)?;
        Some(Target {
            folder_id,
            thread_ids: choose_target(&row.thread_id, self.selection_in_list()),
        })
    }

    /// Das offene Gespräch — für die Werkzeugleiste darüber.
    pub(crate) fn target_open(&self) -> Option<Target> {
        let (_, folder_id, thread_id) = self.thread_reference()?;
        Some(Target::single(folder_id, thread_id))
    }

    /// Ist das offene Gespräch Teil des Ziels?
    pub(crate) fn open_in_target(&self, target: &Target) -> bool {
        self.thread_reference()
            .is_some_and(|(_, folder, thread)| target.contains(&folder, &thread))
    }

    pub(crate) fn menu_state(&self, target: &Target) -> State {
        let in_list = self.selected_folder.as_deref() == Some(target.folder_id.as_str());
        let rows: Vec<_> = self
            .threads
            .iter()
            .filter(|_| in_list)
            .chain(
                self.search_result
                    .iter()
                    .flat_map(|result| &result.hits)
                    .filter(|hits| hits.folder_id == target.folder_id)
                    .map(|hits| &hits.row),
            )
            .filter(|row| target.thread_ids.contains(&row.thread_id))
            .collect();
        // Die Ordner des gewählten Kontos — ein Ziel aus einem anderen
        // findet hier nichts, dann bleiben die Einträge aus.
        let folder: &[FolderInfo] = if target_in_account(&self.folder, &target.folder_id) {
            &self.folder
        } else {
            &[]
        };
        State {
            unread: rows.iter().any(|row| row.unread),
            flagged: !rows.is_empty() && rows.iter().all(|row| row.flagged),
            archive: elsewhere(folder, FolderRole::Archive, &target.folder_id),
            spam: elsewhere(folder, FolderRole::Spam, &target.folder_id).and_then(|id| {
                let name = folder
                    .iter()
                    .find(|folder| folder.id == id)
                    .map(crate::folder_display_name)?;
                Some((id, name))
            }),
            trash: elsewhere(folder, FolderRole::Trash, &target.folder_id),
            filing_places: filing_places(folder, &target.folder_id),
        }
    }

    /// Antworten oder Weiterleiten auf ein Gespräch, das nicht offen sein
    /// muss. Ist es offen, gilt dieselbe Nachricht wie in der Leiste; sonst
    /// die jüngste.
    pub(crate) fn reply_to(
        &mut self,
        kind: ComposeKind,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let [thread_id] = target.thread_ids.as_slice() else {
            return;
        };
        if self.open_in_target(&target) {
            let reference = crate::reply_target(&self.messages, &self.expanded)
                .map(|message| message.id.clone());
            self.open_compose(kind, reference, None, window, cx);
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let (folder_id, thread_id) = (target.folder_id.clone(), thread_id.clone());
        self.in_core(
            window,
            cx,
            async move { core.thread(folder_id, thread_id).await },
            move |this, result, window, cx| match result {
                Ok(messages) => {
                    let reference = messages.last().map(|message| message.id.clone());
                    this.open_compose(kind, reference, None, window, cx);
                }
                Err(error) => {
                    this.hint = Some(error.to_string());
                    cx.notify();
                }
            },
        );
    }

    /// Das Menü für `target`. Der Zustand (gelesen, markiert, Ordner) wird
    /// beim Öffnen gelesen, nicht beim Zeichnen der Zeile.
    pub(crate) fn build_context_menu(
        mailbox: WeakEntity<Mailbox>,
        target: Target,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |menu, window, cx| {
            let Some(state) = mailbox
                .upgrade()
                .map(|this| this.read(cx).menu_state(&target))
            else {
                return menu;
            };
            build_menu(menu, mailbox.clone(), target.clone(), state, window, cx)
        }
    }
}

/// Ob `folder_id` zum Konto gehört, dessen Ordner `folder` sind.
fn target_in_account(folder: &[FolderInfo], folder_id: &str) -> bool {
    folder.first().is_some_and(|first_one| {
        crate::drag::may_file(&first_one.id, folder_id) || first_one.id == folder_id
    })
}

/// Ein Eintrag, der auf `mailbox` etwas tut.
fn entry(
    label: impl Into<SharedString>,
    symbol: Symbol,
    mailbox: &WeakEntity<Mailbox>,
    act: impl Fn(&mut Mailbox, &mut Window, &mut Context<Mailbox>) + 'static,
) -> PopupMenuItem {
    let mailbox = mailbox.clone();
    PopupMenuItem::new(label)
        .icon(symbol)
        .on_click(move |_, window, cx| {
            mailbox.update(cx, |this, cx| act(this, window, cx)).ok();
        })
}

/// One entry per folder `target` can be moved to — for the context menu and
/// the selection bar.
pub(crate) fn move_entries(
    mut menu: PopupMenu,
    mailbox: &WeakEntity<Mailbox>,
    target: &Target,
    places: &[(String, String)],
) -> PopupMenu {
    for (id, name) in places {
        let (target, id, name) = (target.clone(), id.clone(), name.clone());
        menu = menu.item(entry(
            name.clone(),
            Symbol::Folder,
            mailbox,
            move |this, window, cx| this.file(target.clone(), id.clone(), name.clone(), window, cx),
        ));
    }
    menu.scrollable(true).max_h(px(420.0))
}

fn build_menu(
    menu: PopupMenu,
    mailbox: WeakEntity<Mailbox>,
    target: Target,
    state: State,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let single = target.thread_ids.len() == 1;
    let reply = |label: &'static str, symbol: Symbol, kind: ComposeKind| {
        let target = target.clone();
        entry(label, symbol, &mailbox, move |this, window, cx| {
            this.reply_to(kind, target.clone(), window, cx)
        })
        .disabled(!single)
    };
    let menu = menu
        .min_w(px(220.0))
        .item(reply("Antworten", Symbol::Reply, ComposeKind::Reply))
        .item(reply(
            "Allen antworten",
            Symbol::ReplyAll,
            ComposeKind::ReplyAll,
        ))
        .item(reply("Weiterleiten", Symbol::Forward, ComposeKind::Forward))
        .separator();

    let seen = state.unread;
    let flagged = !state.flagged;
    let menu = menu
        .item({
            let target = target.clone();
            entry(
                if seen {
                    "Als gelesen markieren"
                } else {
                    "Als ungelesen markieren"
                },
                if seen { Symbol::MailOpen } else { Symbol::Mail },
                &mailbox,
                move |this, window, cx| this.set_seen(seen, target.clone(), window, cx),
            )
        })
        .item({
            let target = target.clone();
            entry(
                if flagged {
                    "Markieren"
                } else {
                    "Markierung entfernen"
                },
                if flagged {
                    Symbol::Star
                } else {
                    Symbol::StarFill
                },
                &mailbox,
                move |this, window, cx| this.text_selection(flagged, target.clone(), window, cx),
            )
        });
    let snooze = {
        let (mailbox, target) = (mailbox.clone(), target.clone());
        move |menu, _window: &mut Window, _cx: &mut Context<PopupMenu>| {
            crate::drag::snooze_entries(menu, mailbox.clone(), Some(target.clone()))
        }
    };
    let menu = menu
        .submenu_with_icon(
            Some(Symbol::AlarmClock.into()),
            "Schlummern",
            window,
            cx,
            snooze,
        )
        .separator();

    let clear_away = |label: &'static str, symbol: Symbol, role: FolderRole, existing: bool| {
        let target = target.clone();
        entry(label, symbol, &mailbox, move |this, window, cx| {
            this.clear_away(role.clone(), target.clone(), window, cx)
        })
        .disabled(!existing)
    };
    let menu = menu.item(clear_away(
        "Archivieren",
        Symbol::Archive,
        FolderRole::Archive,
        state.archive.is_some(),
    ));

    let menu = if state.filing_places.is_empty() {
        menu.item(
            PopupMenuItem::new("Verschieben nach")
                .icon(Symbol::Folder)
                .disabled(true),
        )
    } else {
        let (mailbox, target, places) =
            (mailbox.clone(), target.clone(), state.filing_places.clone());
        menu.submenu_with_icon(
            Some(Symbol::Folder.into()),
            "Verschieben nach",
            window,
            cx,
            move |menu, _window, _cx| move_entries(menu, &mailbox, &target, &places),
        )
    };

    let menu = menu.item({
        let target = target.clone();
        let spam = state.spam.clone();
        entry(
            "Als Spam verschieben",
            Symbol::OctagonAlert,
            &mailbox,
            move |this, window, cx| {
                if let Some((after, name)) = spam.clone() {
                    this.file(target.clone(), after, name, window, cx)
                }
            },
        )
        .disabled(state.spam.is_none())
    });

    menu.item(
        clear_away(
            "Löschen",
            Symbol::Trash,
            FolderRole::Trash,
            state.trash.is_some(),
        )
        .when(state.trash.is_some(), PopupMenuItem::danger),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
    use core::prelude::v1::test;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    /// Ohne Auswahl wirkt der Rechtsklick nur auf das Angeklickte.
    #[test]
    fn without_selection_only_the_clicked_one() {
        assert_eq!(choose_target("b", Vec::new()), ids(&["b"]));
    }

    /// Gehört das Angeklickte zur Auswahl, gilt die ganze Auswahl.
    #[test]
    fn clicked_inside_the_selection_takes_the_selection() {
        assert_eq!(
            choose_target("b", ids(&["a", "b", "c"])),
            ids(&["a", "b", "c"])
        );
    }

    /// Außerhalb der Auswahl angeklickt: nur dieses — die Auswahl wird
    /// nicht mitgerissen.
    #[test]
    fn clicked_outside_the_selection_only_the_clicked_one() {
        assert_eq!(choose_target("d", ids(&["a", "b"])), ids(&["d"]));
    }

    /// Das geöffnete Gespräch ist nicht das Ziel, wenn ein anderes
    /// angeklickt wurde.
    #[test]
    fn the_opened_one_is_not_the_target() {
        let target = Target {
            folder_id: "k/INBOX".into(),
            thread_ids: choose_target("angeklickt", Vec::new()),
        };
        assert!(!target.contains("k/INBOX", "offen"));
        assert!(target.contains("k/INBOX", "angeklickt"));
        // Derselbe Thread in einem anderen Ordner ist ein anderes Gespräch.
        assert!(!target.contains("k/Archive", "angeklickt"));
    }

    fn folder(id: &str, role: FolderRole) -> FolderInfo {
        let path = id.split_once('/').map_or(id, |(_, path)| path);
        FolderInfo {
            id: id.into(),
            path: path.into(),
            label: path.into(),
            role,
            total: 0,
            unread: 0,
            server_role: None,
            parent_id: None,
        }
    }

    /// Gmail hat kein Archiv, nur „Alle Nachrichten" (`\All`). Die Leiste
    /// archiviert dorthin, also ist „Archivieren" im Menü auch an — nur
    /// nicht in „Alle Nachrichten" selbst.
    #[test]
    fn archive_at_gmail_covers_all_messages() {
        let gmail = [
            folder("g/INBOX", FolderRole::Inbox),
            FolderInfo {
                server_role: Some("all".into()),
                ..folder("g/[Gmail]/All Mail", FolderRole::Other)
            },
        ];
        assert_eq!(
            elsewhere(&gmail, FolderRole::Archive, "g/INBOX").as_deref(),
            Some("g/[Gmail]/All Mail")
        );
        assert_eq!(
            elsewhere(&gmail, FolderRole::Archive, "g/[Gmail]/All Mail"),
            None
        );
    }

    /// Kein Archiv-Ordner → Archivieren aus; im Archiv selbst auch.
    #[test]
    fn archive_only_when_the_account_has_one() {
        let without = [folder("k/INBOX", FolderRole::Inbox)];
        assert_eq!(elsewhere(&without, FolderRole::Archive, "k/INBOX"), None);
        let with = [
            folder("k/INBOX", FolderRole::Inbox),
            folder("k/Archive", FolderRole::Other),
        ];
        assert_eq!(
            elsewhere(&with, FolderRole::Archive, "k/INBOX").as_deref(),
            Some("k/Archive")
        );
        assert_eq!(elsewhere(&with, FolderRole::Archive, "k/Archive"), None);
    }

    /// „Verschieben nach" bietet weder den eigenen Ordner noch „Schlummern"
    /// noch Ordner eines anderen Kontos an.
    #[test]
    fn filing_places_without_own_and_snooze() {
        let list = [
            folder("k/INBOX", FolderRole::Inbox),
            folder("k/Projekte", FolderRole::Other),
            folder("k/Schlummern", FolderRole::Snoozed),
            folder("j/INBOX", FolderRole::Inbox),
        ];
        let places: Vec<_> = filing_places(&list, "k/INBOX")
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(places, ids(&["k/Projekte"]));
    }
}
