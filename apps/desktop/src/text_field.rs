//! Linux' second clipboard, the primary selection, for the one-line fields.
//!
//! What is selected in a field can be inserted elsewhere with the middle mouse
//! button, and the middle button inserts here what is selected elsewhere — as
//! in the editor (`editor/pointer.rs`). The fields of gpui-component know only
//! Ctrl+C and Ctrl+V, so every field of the app is built with [`text_field`].

use std::ops::Range;

use gpui_kit::component::input::{Input, InputState, Paste, SelectAll};
use gpui_kit::*;

/// What the wrapper remembers between two frames.
#[derive(Default)]
struct Selecting {
    /// The left button went down in this field and is not up yet.
    pressed: bool,
    /// What was offered last. Any key released while it still stands selected
    /// (Ctrl of Ctrl+C) must not take the primary selection back from another
    /// program.
    offered: Option<Range<usize>>,
}

impl Selecting {
    /// Whether `range` was not offered yet, and remembers it.
    fn is_new(&mut self, range: Option<Range<usize>>) -> bool {
        let new = self.offered != range;
        self.offered = range;
        new
    }
}

/// The keys that paste into any input field. As a list without `App`, so that
/// a test can ask them (see `editor::keys`).
///
/// gpui-base binds only Ctrl+V. Shift+Insert is what dictation (voxtype) and
/// Omarchy's clipboard manager send, because it also works in terminals; in
/// the fields it did nothing (bug #2048). The editor has had it all along.
///
/// Ctrl+V stands here once more, and last: the context menu shows the latest
/// binding of an action next to "Einfügen".
pub(crate) fn field_keys() -> Vec<KeyBinding> {
    let field = Some("Input");
    vec![
        KeyBinding::new("shift-insert", Paste, field),
        KeyBinding::new(ctrl!("v"), Paste, field),
    ]
}

/// `input`, which shows `state`, with the primary selection. Takes the width
/// it gets, like the input itself.
pub(crate) fn text_field(state: &Entity<InputState>, input: Input) -> TextField {
    TextField {
        state: state.clone(),
        input,
    }
}

#[derive(IntoElement)]
pub(crate) struct TextField {
    state: Entity<InputState>,
    input: Input,
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // The right button belongs to the field. If it went on, the menu of the
        // area around it would open instead: in the reading view one with only
        // "Kopieren", which also takes the keyboard, so that Ctrl+V and typed
        // text went nowhere (bug #2048). The field has seen the press by now.
        let field = div()
            .w_full()
            .min_w_0()
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(self.input);
        if !cfg!(any(target_os = "linux", target_os = "freebsd")) {
            return field;
        }
        let state = self.state;
        let selecting = window.use_keyed_state(
            ("text-field", state.entity_id()), // i18n: keep — element id
            cx,
            |_, _| Selecting::default(),
        );
        let released = {
            let (state, selecting) = (state.clone(), selecting.clone());
            move |_: &MouseUpEvent, _: &mut Window, cx: &mut App| {
                // Only once the selection stands: after a drag, not during it.
                if selecting.update(cx, |this, _| std::mem::take(&mut this.pressed)) {
                    offer(&state, &selecting, cx);
                }
            }
        };
        field
            .capture_any_mouse_down({
                let selecting = selecting.clone();
                move |event, _, cx| {
                    if event.button == MouseButton::Left {
                        selecting.update(cx, |this, _| {
                            this.pressed = true;
                            this.offered = None;
                        });
                    }
                }
            })
            .on_mouse_up(MouseButton::Left, released.clone())
            .on_mouse_up_out(MouseButton::Left, released)
            .on_mouse_down(MouseButton::Middle, {
                let state = state.clone();
                move |event, window, cx| insert_primary(&state, event.position, window, cx)
            })
            // The keyboard, and "Alles auswählen" in the context menu.
            .on_key_up({
                let (state, selecting) = (state.clone(), selecting.clone());
                move |_, _, cx| offer(&state, &selecting, cx)
            })
            .capture_action(move |_: &SelectAll, _, cx| {
                // The field itself selects after this.
                let (state, selecting) = (state.clone(), selecting.clone());
                cx.defer(move |cx| offer(&state, &selecting, cx));
            })
    }
}

/// Puts what is selected in the field into the primary selection. A hidden
/// password never goes there.
fn offer(state: &Entity<InputState>, selecting: &Entity<Selecting>, cx: &mut App) {
    let field = state.read(cx);
    let text = field.is_copyable().then(|| field.selected_value());
    let range = text.is_some().then(|| field.selected_range());
    let new = selecting.update(cx, |this, _| this.is_new(range));
    if let Some(text) = text.filter(|_| new) {
        crate::text_selection::write_to_primary(&text, cx);
    }
}

/// The middle button: inserts what is selected elsewhere where one clicked.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn insert_primary(
    state: &Entity<InputState>,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    if !state.read(cx).is_editable() {
        return;
    }
    let text = cx.read_from_primary().and_then(|entry| entry.text());
    state.update(cx, |field, cx| {
        field.focus(window, cx);
        let (offset, _) = field.index_for_mouse_position(position);
        field.set_selected_range(offset..offset, cx);
        // One line, as with Ctrl+V.
        let text = text.unwrap_or_default().replace(['\r', '\n'], "");
        if !text.is_empty() {
            field.insert(text, window, cx);
        }
    });
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn insert_primary(_: &Entity<InputState>, _: Point<Pixels>, _: &mut Window, _: &mut App) {}

#[cfg(test)]
mod tests {
    // Not `*`: GPUI has a `test` of its own.
    use super::{Paste, Selecting, field_keys};
    use gpui_kit::{KeyContext, Keymap, Keystroke};

    /// Whether `keys` pastes while an input field of the mailbox has the focus.
    fn pastes(keys: &'static str) -> bool {
        let focus = ["Mailbox", "Input"].map(|name| KeyContext::parse(name).expect("context"));
        let (bindings, _) = Keymap::new(field_keys())
            .bindings_for_input(&[Keystroke::parse(keys).expect("keys")], &focus);
        bindings
            .first()
            .is_some_and(|binding| binding.action().partial_eq(&Paste))
    }

    /// Super+V of Omarchy sends this to every window but a terminal.
    #[test]
    fn ctrl_v_pastes_into_a_field() {
        assert!(pastes(ctrl!("v")));
    }

    /// Dictation with voxtype and Omarchy's clipboard manager send this.
    #[test]
    fn shift_insert_pastes_into_a_field() {
        assert!(pastes("shift-insert"));
    }

    #[test]
    fn the_context_menu_names_ctrl_v() {
        let keys = Keymap::new(field_keys());
        let shown = keys.bindings_for_action(&Paste).next_back();
        let shown = shown.expect("a binding").keystrokes();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].inner().key, "v");
    }

    /// Releasing Ctrl after Ctrl+C is a key too. By then another program may
    /// own the primary selection.
    #[test]
    fn a_standing_selection_is_offered_once() {
        let mut selecting = Selecting::default();
        assert!(selecting.is_new(Some(0..4)));
        assert!(!selecting.is_new(Some(0..4)));
        assert!(selecting.is_new(Some(0..5)));
        // Gone, then the same again: the human selected it anew.
        assert!(selecting.is_new(None));
        assert!(selecting.is_new(Some(0..5)));
    }

    /// The right button must not reach the menu of the area around the field
    /// (bug #2048), on any system. The tests have no window; this reads the
    /// source, and `every_input_of_the_app_is_a_text_field` covers the rest.
    #[test]
    fn the_right_button_stays_in_the_field() {
        let source = include_str!("text_field.rs");
        let render = source
            .split_once("fn render(")
            .and_then(|(_, rest)| rest.split_once("return field;"))
            .map(|(before, _)| before.split_whitespace().collect::<String>())
            .expect("the part of `render` for every system");
        assert!(
            render.contains(
                ".on_mouse_down(MouseButton::Right,|_,_,cx|cx.stop_propagation()).child(self.input)"
            ),
            "{render}"
        );
    }

    /// A field built without [`text_field`] looks the same and has no middle
    /// mouse button; nobody would notice.
    #[test]
    fn every_input_of_the_app_is_a_text_field() {
        let mut folders = vec![std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src"
        ))];
        let (mut found, mut bare) = (0, Vec::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).expect("folder") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                if path.ends_with("text_field.rs") {
                    continue;
                }
                let source = std::fs::read_to_string(&path).expect("source");
                for (at, _) in source.match_indices(" Input::new(") {
                    found += 1;
                    // The call stands right before its second argument.
                    let before = source[..at].trim_end();
                    let call = before.rfind("text_field(").map(|start| &before[start..]);
                    if !call.is_some_and(|call| call.ends_with(',') && !call.contains(';')) {
                        bare.push(path.clone());
                    }
                }
            }
        }
        assert!(found >= 8, "the search finds the fields: {found}");
        assert!(bare.is_empty(), "without text_field: {bare:?}");
    }
}
