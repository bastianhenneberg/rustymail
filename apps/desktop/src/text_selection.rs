//! Markieren, Kopieren und der Mauszeiger in der Originalansicht (Ideen
//! #733 und #734).
//!
//! Die Originalansicht ist ein Bild in Kacheln; was dort Text ist, weiss nur
//! der Zeichner-Faden (Blitz). Maustaste, Ziehen und Überfahren gehen deshalb
//! als Punkte in Dokument-Koordinaten an ihn, er setzt die Auswahl und
//! rastert die betroffenen Kacheln neu. Die schlichte Ansicht markiert über
//! die fensterweite Auswahl von gpui-base (`selectable_text.rs`); beide schliessen
//! sich aus — wer in der einen beginnt, hebt die andere auf.

use gpui_kit::base::TextSelection;
use gpui_kit::*;

use crate::{Mailbox, tile_image};

/// Ein Druck auf die Maustaste in einer Originalansicht, solange er hält.
pub(crate) struct Drag {
    pub message_id: String,
    pub begin: Point<Pixels>,
    pub clicks: usize,
    pub moved: bool,
}

/// Ab so viel Bewegung ist ein Druck kein Klick mehr, sondern ein Ziehen.
const DRAG_THRESHOLD: f32 = 3.0;

impl Mailbox {
    /// Eine Fensterstelle in Punkten relativ zur Darstellung der Nachricht,
    /// auf die Fläche begrenzt — beim Ziehen über den Rand hinaus zählt die
    /// nächste Stelle am Rand.
    fn position_in_original(
        &self,
        message_id: &str,
        position: Point<Pixels>,
    ) -> Option<(f32, f32)> {
        let original = self.originals.get(message_id)?;
        let surface = original.surface.get();
        // Rollt die Mail waagerecht, ist sie breiter als die Fläche, und der
        // gerollte Teil liegt links ausserhalb.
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

    /// Liegt eine Fensterstelle in irgendeiner Originalansicht?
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
        // Tastatur zu uns: Strg+C soll hier ankommen.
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

    /// Die Maus bewegt sich irgendwo im Fenster. Mit gedrückter Taste aus
    /// dieser Nachricht heraus: Auswahl erweitern. Sonst, über der Fläche:
    /// fragen, was darunter liegt (Zeiger und Linkziel).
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
            // Hinaus: Was hier galt, gilt nicht mehr.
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
            // Abgebrochen: eine neuere Frage hat diese überholt.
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

    /// Maustaste los. Ohne Ziehen und als einfacher Klick: ein Verweis an
    /// der Stelle geht wie in der schlichten Ansicht über die Rückfrage.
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

    /// Die neu gerasterten Kacheln einsetzen, sobald sie da sind.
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
                    // Nur eine Kachel mit derselben Oberkante ersetzen: Ist
                    // inzwischen in anderer Breite neu gezeichnet worden,
                    // passt die Auffrischung nicht mehr.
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

    /// Markierungen in Originalansichten aufheben, ausser in einer.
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

    /// Strg+C oder „Kopieren“ im Kontextmenü: der markierte Text der
    /// schlichten Ansicht, sonst der einer Originalansicht.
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

    /// Die Kopier-Aktion: Liegt die Auswahl in einer Originalansicht, ist
    /// sie unsere. Sonst geht sie weiter an die Wurzel, die die
    /// fensterweite Auswahl kopiert.
    pub(crate) fn copy_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection_original.is_some() && !TextSelection::has_selection(window, cx) {
            self.copy(window, cx);
        } else {
            cx.propagate();
        }
    }
}
