//! Selecting, copying and the mouse pointer in the original view (ideas
//! #733 and #734).
//!
//! The original view is an image in tiles; only the renderer thread (Blitz)
//! knows what is text there. Mouse button, dragging and hovering therefore go
//! to it as points in document coordinates; it sets the selection and
//! rasterizes the affected tiles again. The plain view selects through the
//! window-wide selection of gpui-base (`selectable_text.rs`); the two exclude
//! each other: starting in one clears the other.

use gpui_kit::base::TextSelection;
use gpui_kit::*;

use crate::{Mailbox, tile_image};

/// A press of the mouse button in an original view, while it lasts.
pub(crate) struct Drag {
    pub message_id: String,
    pub begin: Point<Pixels>,
    pub clicks: usize,
    pub moved: bool,
}

/// From this much movement on, a press is no longer a click but a drag.
const DRAG_THRESHOLD: f32 = 3.0;

impl Mailbox {
    /// A window position in points relative to the rendered message, clamped
    /// to the surface: when dragging past the edge, the nearest position on
    /// the edge counts.
    fn position_in_original(
        &self,
        message_id: &str,
        position: Point<Pixels>,
    ) -> Option<(f32, f32)> {
        let original = self.originals.get(message_id)?;
        let surface = original.surface.get();
        // If the mail scrolls horizontally, it is wider than the surface, and
        // the scrolled part lies outside on the left.
        let width = original
            .drawn
            .as_ref()
            .map_or(0.0, |drawn| drawn.width)
            .max(f32::from(surface.size.width));
        let height = f32::from(surface.size.height);
        if width < 1.0 || height < 1.0 {
            return None;
        }
        let x = (f32::from(position.x - surface.origin.x) + original.scrolled())
            .clamp(0.0, width - 1.0);
        let y = f32::from(position.y - surface.origin.y).clamp(0.0, height - 1.0);
        Some((x, y))
    }

    /// Is a window position inside any original view?
    pub(crate) fn in_an_original(&self, position: Point<Pixels>) -> bool {
        self.originals
            .values()
            .any(|original| original.surface.get().contains(&position))
    }

    pub(crate) fn original_mouse_down(
        &mut self,
        message_id: String,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((x, y)) = self.position_in_original(&message_id, event.position) else {
            return;
        };
        // Keyboard to us: Ctrl+C should arrive here.
        window.focus(&self.focus_handle, cx);
        TextSelection::clear(window, cx);
        self.clear_original_selection(Some(&message_id), window, cx);
        let clicks = event.click_count.clamp(1, 3) as u8;
        self.drag = Some(Drag {
            message_id: message_id.clone(),
            begin: event.position,
            clicks: event.click_count,
            moved: false,
        });
        let receiving = self.painter.select(
            message_id.clone(),
            mail_html::SelectionStep::Start { x, y, clicks },
        );
        self.refresh_selection(message_id, receiving, window, cx);
    }

    /// The mouse moves somewhere in the window. With the button held, started
    /// in this message: extend the selection. Otherwise, over the surface:
    /// ask what lies below (pointer and link target).
    pub(crate) fn original_mouse_moved(
        &mut self,
        message_id: String,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let drag_here = self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.message_id == message_id);
        if drag_here && event.pressed_button == Some(MouseButton::Left) {
            let Some(drag) = self.drag.as_mut() else {
                return;
            };
            let gone = event.position - drag.begin;
            if !drag.moved && f32::from(gone.x.abs().max(gone.y.abs())) < DRAG_THRESHOLD {
                return;
            }
            drag.moved = true;
            let Some((x, y)) = self.position_in_original(&message_id, event.position) else {
                return;
            };
            let receiving = self.painter.select(
                message_id.clone(),
                mail_html::SelectionStep::Extend { x, y },
            );
            self.refresh_selection(message_id, receiving, window, cx);
            return;
        }

        let Some(original) = self.originals.get(&message_id) else {
            return;
        };
        if !original.surface.get().contains(&event.position) {
            // Out: what applied here no longer applies.
            if original.pointer != mail_html::HitTarget::default() {
                self.set_pointer(&message_id, mail_html::HitTarget::default(), cx);
            }
            return;
        }
        let Some((x, y)) = self.position_in_original(&message_id, event.position) else {
            return;
        };
        let receiving = self.painter.hit_target(message_id.clone(), x, y);
        cx.spawn_in(window, async move |this, cx| {
            // Cancelled: a newer question has overtaken this one.
            let Ok(place) = receiving.await else {
                return;
            };
            this.update(cx, |this, cx| this.set_pointer(&message_id, place, cx))
                .ok();
        })
        .detach();
    }

    fn set_pointer(
        &mut self,
        message_id: &str,
        place: mail_html::HitTarget,
        cx: &mut Context<Self>,
    ) {
        let Some(original) = self.originals.get_mut(message_id) else {
            return;
        };
        if original.pointer == place {
            return;
        }
        let target_before = original
            .pointer
            .link
            .as_ref()
            .map(|link| link.target.clone());
        let target = place.link.as_ref().map(|link| link.target.clone());
        original.pointer = place;
        if target != target_before {
            self.pointer_target = target;
        }
        cx.notify();
    }

    /// Mouse button released. Without dragging and as a single click: a link
    /// at the position goes through the prompt, as in the plain view.
    pub(crate) fn original_mouse_up(
        &mut self,
        message_id: String,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.drag.take_if(|drag| drag.message_id == message_id) else {
            return;
        };
        if drag.moved || drag.clicks != 1 {
            return;
        }
        let Some(original) = self.originals.get(&message_id) else {
            return;
        };
        let surface = original.surface.get();
        if !surface.contains(&event.position) {
            return;
        }
        let x = f32::from(event.position.x - surface.origin.x) + original.scrolled();
        let y = f32::from(event.position.y - surface.origin.y);
        let receiving = self.painter.link_at(message_id, x, y);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Some(link)) = receiving.await {
                this.update_in(cx, |this, window, cx| {
                    this.link_clicked(link.target, Some(link.text), window, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    /// Put in the newly rasterized tiles as soon as they are there.
    fn refresh_selection(
        &mut self,
        message_id: String,
        receiving: mail_html::Pending<Option<mail_html::Refresh>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(refresh)) = receiving.await else {
                return;
            };
            let scale = refresh.scale;
            let selection = refresh.selection;
            let tiles = cx
                .background_spawn(async move {
                    refresh
                        .tiles
                        .iter()
                        .map(|tile| (tile.top as f32 / scale, tile_image(tile)))
                        .collect::<Vec<_>>()
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                if selection {
                    this.selection_original = Some(message_id.clone());
                } else if this.selection_original.as_deref() == Some(message_id.as_str()) {
                    this.selection_original = None;
                }
                let Some(drawn) = this
                    .originals
                    .get_mut(&message_id)
                    .and_then(|original| original.drawn.as_mut())
                else {
                    for (_, image) in tiles {
                        cx.drop_image(image, Some(window));
                    }
                    return;
                };
                for (top, image) in tiles {
                    // Only replace a tile with the same top edge: if it has
                    // been redrawn at another width in the meantime, the
                    // refresh no longer fits.
                    match drawn
                        .tiles
                        .iter_mut()
                        .find(|tile| (tile.0 - top).abs() < 0.5 && tile.3.size(0) == image.size(0))
                    {
                        Some(tile) => {
                            let alt = std::mem::replace(&mut tile.3, image);
                            cx.drop_image(alt, Some(window));
                        }
                        None => cx.drop_image(image, Some(window)),
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Clear selections in original views, except in one.
    pub(crate) fn clear_original_selection(
        &mut self,
        except: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(message_id) = self
            .selection_original
            .take_if(|message_id| Some(message_id.as_str()) != except)
        else {
            return;
        };
        let receiving = self
            .painter
            .select(message_id.clone(), mail_html::SelectionStep::Clear);
        self.refresh_selection(message_id, receiving, window, cx);
    }

    /// Ctrl+C or "Kopieren" in the context menu: the selected text of the
    /// plain view, otherwise that of an original view.
    pub(crate) fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = TextSelection::selected_text(window, cx);
        if !text.trim().is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.trim().to_owned()));
            return;
        }
        let Some(message_id) = self.selection_original.clone() else {
            return;
        };
        let receiving = self.painter.selection_text(message_id);
        cx.spawn(async move |_, cx| {
            if let Ok(Some(text)) = receiving.await {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            }
        })
        .detach();
    }

    /// The copy action: if the selection is in an original view, it is ours.
    /// Otherwise it goes on to the root, which copies the window-wide
    /// selection.
    pub(crate) fn copy_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection_original.is_some() && !TextSelection::has_selection(window, cx) {
            self.copy(window, cx);
        } else {
            cx.propagate();
        }
    }
}
