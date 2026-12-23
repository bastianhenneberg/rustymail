//! Markieren, Kopieren und der Mauszeiger in der Originalansicht (Ideen
//! #733 und #734).
//!
//! Die Originalansicht ist ein Bild in Kacheln; was dort Text ist, weiss nur
//! der Zeichner-Faden (Blitz). Maustaste, Ziehen und Überfahren gehen deshalb
//! als Punkte in Dokument-Koordinaten an ihn, er setzt die Auswahl und
//! rastert die betroffenen Kacheln neu. Die schlichte Ansicht markiert über
//! die fensterweite Auswahl von gpui-base (`lesetext.rs`); beide schliessen
//! sich aus — wer in der einen beginnt, hebt die andere auf.

use gpui_kit::base::TextSelection;
use gpui_kit::*;

use crate::{Postfach, kachelbild};

/// Ein Druck auf die Maustaste in einer Originalansicht, solange er hält.
pub(crate) struct Ziehen {
    pub nachricht_id: String,
    pub beginn: Point<Pixels>,
    pub klicks: usize,
    pub bewegt: bool,
}

/// Ab so viel Bewegung ist ein Druck kein Klick mehr, sondern ein Ziehen.
const ZIEHSCHWELLE: f32 = 3.0;

impl Postfach {
    /// Eine Fensterstelle in Punkten relativ zur Darstellung der Nachricht,
    /// auf die Fläche begrenzt — beim Ziehen über den Rand hinaus zählt die
    /// nächste Stelle am Rand.
    fn stelle_im_original(&self, nachricht_id: &str, stelle: Point<Pixels>) -> Option<(f32, f32)> {
        let original = self.originale.get(nachricht_id)?;
        let flaeche = original.flaeche.get();
        // Rollt die Mail waagerecht, ist sie breiter als die Fläche, und der
        // gerollte Teil liegt links ausserhalb.
        let breite = original
            .gezeichnet
            .as_ref()
            .map_or(0.0, |gezeichnet| gezeichnet.breite)
            .max(f32::from(flaeche.size.width));
        let hoehe = f32::from(flaeche.size.height);
        if breite < 1.0 || hoehe < 1.0 {
            return None;
        }
        let x =
            (f32::from(stelle.x - flaeche.origin.x) + original.gerollt()).clamp(0.0, breite - 1.0);
        let y = f32::from(stelle.y - flaeche.origin.y).clamp(0.0, hoehe - 1.0);
        Some((x, y))
    }

    /// Liegt eine Fensterstelle in irgendeiner Originalansicht?
    pub(crate) fn in_einem_original(&self, stelle: Point<Pixels>) -> bool {
        self.originale
            .values()
            .any(|original| original.flaeche.get().contains(&stelle))
    }

    pub(crate) fn original_maus_runter(
        &mut self,
        nachricht_id: String,
        ereignis: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((x, y)) = self.stelle_im_original(&nachricht_id, ereignis.position) else {
            return;
        };
        // Tastatur zu uns: Strg+C soll hier ankommen.
        window.focus(&self.fokus, cx);
        TextSelection::clear(window, cx);
        self.originalauswahl_aufheben(Some(&nachricht_id), window, cx);
        let klicks = ereignis.click_count.clamp(1, 3) as u8;
        self.ziehen = Some(Ziehen {
            nachricht_id: nachricht_id.clone(),
            beginn: ereignis.position,
            klicks: ereignis.click_count,
            bewegt: false,
        });
        let empfang = self.zeichner.select(
            nachricht_id.clone(),
            mail_html::SelectionStep::Start {
                x,
                y,
                clicks: klicks,
            },
        );
        self.auswahl_auffrischen(nachricht_id, empfang, window, cx);
    }

    /// Die Maus bewegt sich irgendwo im Fenster. Mit gedrückter Taste aus
    /// dieser Nachricht heraus: Auswahl erweitern. Sonst, über der Fläche:
    /// fragen, was darunter liegt (Zeiger und Linkziel).
    pub(crate) fn original_maus_bewegt(
        &mut self,
        nachricht_id: String,
        ereignis: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ziehe_hier = self
            .ziehen
            .as_ref()
            .is_some_and(|ziehen| ziehen.nachricht_id == nachricht_id);
        if ziehe_hier && ereignis.pressed_button == Some(MouseButton::Left) {
            let Some(ziehen) = self.ziehen.as_mut() else {
                return;
            };
            let weg = ereignis.position - ziehen.beginn;
            if !ziehen.bewegt && f32::from(weg.x.abs().max(weg.y.abs())) < ZIEHSCHWELLE {
                return;
            }
            ziehen.bewegt = true;
            let Some((x, y)) = self.stelle_im_original(&nachricht_id, ereignis.position) else {
                return;
            };
            let empfang = self.zeichner.select(
                nachricht_id.clone(),
                mail_html::SelectionStep::Extend { x, y },
            );
            self.auswahl_auffrischen(nachricht_id, empfang, window, cx);
            return;
        }

        let Some(original) = self.originale.get(&nachricht_id) else {
            return;
        };
        if !original.flaeche.get().contains(&ereignis.position) {
            // Hinaus: Was hier galt, gilt nicht mehr.
            if original.zeiger != mail_html::HitTarget::default() {
                self.zeiger_setzen(&nachricht_id, mail_html::HitTarget::default(), cx);
            }
            return;
        }
        let Some((x, y)) = self.stelle_im_original(&nachricht_id, ereignis.position) else {
            return;
        };
        let empfang = self.zeichner.hit_target(nachricht_id.clone(), x, y);
        cx.spawn_in(window, async move |dies, cx| {
            // Abgebrochen: eine neuere Frage hat diese überholt.
            let Ok(ort) = empfang.await else {
                return;
            };
            dies.update(cx, |dies, cx| dies.zeiger_setzen(&nachricht_id, ort, cx))
                .ok();
        })
        .detach();
    }

    fn zeiger_setzen(
        &mut self,
        nachricht_id: &str,
        ort: mail_html::HitTarget,
        cx: &mut Context<Self>,
    ) {
        let Some(original) = self.originale.get_mut(nachricht_id) else {
            return;
        };
        if original.zeiger == ort {
            return;
        }
        let ziel_vorher = original
            .zeiger
            .link
            .as_ref()
            .map(|verweis| verweis.target.clone());
        let ziel = ort.link.as_ref().map(|verweis| verweis.target.clone());
        original.zeiger = ort;
        if ziel != ziel_vorher {
            self.zeiger_ziel = ziel;
        }
        cx.notify();
    }

    /// Maustaste los. Ohne Ziehen und als einfacher Klick: ein Verweis an
    /// der Stelle geht wie in der schlichten Ansicht über die Rückfrage.
    pub(crate) fn original_maus_hoch(
        &mut self,
        nachricht_id: String,
        ereignis: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ziehen) = self
            .ziehen
            .take_if(|ziehen| ziehen.nachricht_id == nachricht_id)
        else {
            return;
        };
        if ziehen.bewegt || ziehen.klicks != 1 {
            return;
        }
        let Some(original) = self.originale.get(&nachricht_id) else {
            return;
        };
        let flaeche = original.flaeche.get();
        if !flaeche.contains(&ereignis.position) {
            return;
        }
        let x = f32::from(ereignis.position.x - flaeche.origin.x) + original.gerollt();
        let y = f32::from(ereignis.position.y - flaeche.origin.y);
        let empfang = self.zeichner.link_at(nachricht_id, x, y);
        cx.spawn_in(window, async move |dies, cx| {
            if let Ok(Some(verweis)) = empfang.await {
                dies.update_in(cx, |dies, window, cx| {
                    dies.verweis_geklickt(verweis.target, Some(verweis.text), window, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    /// Die neu gerasterten Kacheln einsetzen, sobald sie da sind.
    fn auswahl_auffrischen(
        &mut self,
        nachricht_id: String,
        empfang: mail_html::Pending<Option<mail_html::Refresh>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |dies, cx| {
            let Ok(Some(auffrischung)) = empfang.await else {
                return;
            };
            let skala = auffrischung.scale;
            let auswahl = auffrischung.selection;
            let kacheln = cx
                .background_spawn(async move {
                    auffrischung
                        .tiles
                        .iter()
                        .map(|kachel| (kachel.top as f32 / skala, kachelbild(kachel)))
                        .collect::<Vec<_>>()
                })
                .await;
            dies.update_in(cx, |dies, window, cx| {
                if auswahl {
                    dies.auswahl_original = Some(nachricht_id.clone());
                } else if dies.auswahl_original.as_deref() == Some(nachricht_id.as_str()) {
                    dies.auswahl_original = None;
                }
                let Some(gezeichnet) = dies
                    .originale
                    .get_mut(&nachricht_id)
                    .and_then(|original| original.gezeichnet.as_mut())
                else {
                    for (_, bild) in kacheln {
                        cx.drop_image(bild, Some(window));
                    }
                    return;
                };
                for (oben, bild) in kacheln {
                    // Nur eine Kachel mit derselben Oberkante ersetzen: Ist
                    // inzwischen in anderer Breite neu gezeichnet worden,
                    // passt die Auffrischung nicht mehr.
                    match gezeichnet.kacheln.iter_mut().find(|kachel| {
                        (kachel.0 - oben).abs() < 0.5 && kachel.3.size(0) == bild.size(0)
                    }) {
                        Some(kachel) => {
                            let alt = std::mem::replace(&mut kachel.3, bild);
                            cx.drop_image(alt, Some(window));
                        }
                        None => cx.drop_image(bild, Some(window)),
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Markierungen in Originalansichten aufheben, ausser in einer.
    pub(crate) fn originalauswahl_aufheben(
        &mut self,
        ausser: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(nachricht_id) = self
            .auswahl_original
            .take_if(|nachricht_id| Some(nachricht_id.as_str()) != ausser)
        else {
            return;
        };
        let empfang = self
            .zeichner
            .select(nachricht_id.clone(), mail_html::SelectionStep::Clear);
        self.auswahl_auffrischen(nachricht_id, empfang, window, cx);
    }

    /// Strg+C oder „Kopieren“ im Kontextmenü: der markierte Text der
    /// schlichten Ansicht, sonst der einer Originalansicht.
    pub(crate) fn kopieren(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = TextSelection::selected_text(window, cx);
        if !text.trim().is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.trim().to_owned()));
            return;
        }
        let Some(nachricht_id) = self.auswahl_original.clone() else {
            return;
        };
        let empfang = self.zeichner.selection_text(nachricht_id);
        cx.spawn(async move |_, cx| {
            if let Ok(Some(text)) = empfang.await {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            }
        })
        .detach();
    }

    /// Die Kopier-Aktion: Liegt die Auswahl in einer Originalansicht, ist
    /// sie unsere. Sonst geht sie weiter an die Wurzel, die die
    /// fensterweite Auswahl kopiert.
    pub(crate) fn kopieren_aktion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.auswahl_original.is_some() && !TextSelection::has_selection(window, cx) {
            self.kopieren(window, cx);
        } else {
            cx.propagate();
        }
    }
}
