//! Die Werkzeugleiste über dem Text und was sie aufklappt: Verweis,
//! Textfarbe, Größe, Absatzart.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::schreibdokument::{self as sd, Absatzform, Merkmal};
use mail_core::{Ausrichtung, Datei, Schriftgroesse};

use super::{Schreibereignis, Schreibfeld};

type Symbol = gpui_kit::assets::IconName;

/// Was unter der Leiste aufgeklappt ist.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ausklapp {
    Verweis,
    Farbe,
    Groesse,
    Absatz,
}

/// Eine kleine Palette, die in jedem Mailprogramm gleich aussieht.
const FARBEN: [(&str, &str); 8] = [
    ("Schwarz", "#000000"),
    ("Grau", "#666666"),
    ("Rot", "#c0392b"),
    ("Orange", "#d35400"),
    ("Grün", "#27ae60"),
    ("Blau", "#2563eb"),
    ("Lila", "#8e44ad"),
    ("Braun", "#8b5a2b"),
];

pub(super) fn verweisfeld_ereignis(
    feld: &mut Schreibfeld,
    _: &Entity<InputState>,
    ereignis: &InputEvent,
    window: &mut Window,
    cx: &mut Context<Schreibfeld>,
) {
    if let InputEvent::PressEnter { .. } = ereignis {
        feld.verweis_uebernehmen(window, cx);
    }
}

impl Schreibfeld {
    pub(crate) fn verweis_oeffnen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.nur_text {
            return;
        }
        let ziel = self.verweis_hier().unwrap_or_default();
        self.verweisfeld.update(cx, |feld, cx| {
            feld.set_value(ziel, window, cx);
            feld.focus(window, cx);
        });
        self.ausklapp = Some(Ausklapp::Verweis);
        cx.notify();
    }

    fn verweis_uebernehmen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.verweisfeld.read(cx).value().trim().to_owned();
        let ziel = (!ziel.is_empty()).then_some(ziel);
        if !self.verweis_setzen(ziel, cx) {
            cx.emit(Schreibereignis::Hinweis(
                "Dieses Ziel lässt sich nicht als Verweis setzen. Erlaubt sind Webadressen \
                 (https://…) und Mailadressen."
                    .into(),
            ));
            return;
        }
        self.ausklapp = None;
        self.fokussieren(window, cx);
        cx.notify();
    }

    fn umschalten(&mut self, ausklapp: Ausklapp, cx: &mut Context<Self>) {
        self.ausklapp = (self.ausklapp != Some(ausklapp)).then_some(ausklapp);
        cx.notify();
    }

    /// Bild aus einer Datei.
    pub(crate) fn bild_waehlen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let auswahl = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Einfügen".into()),
        });
        cx.spawn_in(window, async move |feld, cx| {
            let Ok(Ok(Some(pfade))) = auswahl.await else {
                return;
            };
            let Some(pfad) = pfade.into_iter().next() else {
                return;
            };
            let gelesen = cx
                .background_spawn(async move {
                    let name = pfad
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "bild".into());
                    let groesse = std::fs::metadata(&pfad).map(|m| m.len()).unwrap_or(0);
                    if groesse > sd::BILD_HOECHSTENS as u64 {
                        return Err(format!(
                            "„{name}“ ist zu groß für ein Bild im Text — als Anhang geht es."
                        ));
                    }
                    let inhalt =
                        std::fs::read(&pfad).map_err(|grund| format!("„{name}“: {grund}"))?;
                    sd::bild_vorbereiten(Datei {
                        dateiname: name,
                        medientyp: None,
                        inhalt,
                    })
                    .map_err(|fehler| fehler.to_string())
                })
                .await;
            feld.update_in(cx, |feld, window, cx| {
                match gelesen {
                    Ok(eingebettet) => feld.bild_einsetzen(eingebettet, cx),
                    Err(hinweis) => cx.emit(Schreibereignis::Hinweis(hinweis)),
                }
                feld.fokussieren(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The toolbar above the text. One row with what a mail needs most —
    /// bold, italic, underline, lists, quote, link, picture — and "Aa" for
    /// a second row with the rest. No other mail program shows twenty
    /// buttons at once; Gmail, Outlook on the web and Mimestream fold their
    /// formatting away. The free space on the right is kept for the
    /// assistant (#754): its buttons come when they work, not before.
    pub(super) fn leiste(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let form = self.absatzform();
        let knopf = |id: &'static str, symbol: Symbol, hinweis: &'static str, an: bool| {
            Button::new(id)
                .ghost()
                .small()
                .icon(Icon::new(symbol))
                .selected(an)
                .tooltip(hinweis)
        };
        let trenner = || div().w(px(1.0)).h(px(18.0)).mx_1().bg(cx.theme().border);
        // "Aa" shows that something from the second row is in effect here,
        // even while the row is closed.
        let mehr_aktiv = self.more_formats
            || self.merkmal_an(Merkmal::Durchgestrichen)
            || matches!(form, Some(Absatzform::Ueberschrift(_)))
            || self.groesse() != Schriftgroesse::Normal
            || self.ausrichtung() != Ausrichtung::Links;
        v_flex()
            .id("schreibleiste")
            .w_full()
            .border_b_1()
            .border_color(cx.theme().border)
            // Ein Klick auf die Leiste nimmt dem Text nicht den Fokus.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_0p5()
                    .px_2()
                    .py_1()
                    .child(
                        knopf(
                            "fett",
                            Symbol::Bold,
                            concat!("Fett (", taste!("B"), ")"),
                            self.merkmal_an(Merkmal::Fett),
                        )
                        .on_click(cx.listener(|f, _, _, cx| f.merkmal(Merkmal::Fett, cx))),
                    )
                    .child(
                        knopf(
                            "kursiv",
                            Symbol::Italic,
                            concat!("Kursiv (", taste!("I"), ")"),
                            self.merkmal_an(Merkmal::Kursiv),
                        )
                        .on_click(cx.listener(|f, _, _, cx| f.merkmal(Merkmal::Kursiv, cx))),
                    )
                    .child(
                        knopf(
                            "unterstrichen",
                            Symbol::Underline,
                            concat!("Unterstrichen (", taste!("U"), ")"),
                            self.merkmal_an(Merkmal::Unterstrichen),
                        )
                        .on_click(cx.listener(|f, _, _, cx| f.merkmal(Merkmal::Unterstrichen, cx))),
                    )
                    .child(trenner())
                    .child(
                        knopf(
                            "aufzaehlung",
                            Symbol::List,
                            "Aufzählung",
                            form == Some(Absatzform::Aufzaehlung),
                        )
                        .on_click(cx.listener(|f, _, _, cx| {
                            f.absatzform_setzen(Absatzform::Aufzaehlung, cx)
                        })),
                    )
                    .child(
                        knopf(
                            "nummeriert",
                            Symbol::ListOrdered,
                            "Nummerierte Liste",
                            form == Some(Absatzform::Nummeriert),
                        )
                        .on_click(cx.listener(|f, _, _, cx| {
                            f.absatzform_setzen(Absatzform::Nummeriert, cx)
                        })),
                    )
                    .child(
                        knopf("zitat", Symbol::TextQuote, "Zitat", self.im_zitat())
                            .on_click(cx.listener(|f, _, _, cx| f.zitat_umschalten(cx))),
                    )
                    .child(trenner())
                    .child(
                        knopf(
                            "verweis",
                            Symbol::Link,
                            concat!("Verweis (", taste!("K"), ")"),
                            self.verweis_hier().is_some(),
                        )
                        .on_click(cx.listener(|f, _, window, cx| f.verweis_oeffnen(window, cx))),
                    )
                    .child(
                        knopf(
                            "bild",
                            Symbol::Image,
                            concat!("Bild einfügen (auch mit ", taste!("V"), ")"),
                            false,
                        )
                        .on_click(cx.listener(|f, _, window, cx| f.bild_waehlen(window, cx))),
                    )
                    .child(trenner())
                    .child(
                        Button::new("mehr-formate")
                            .ghost()
                            .small()
                            .label("Aa")
                            .icon(Icon::new(if self.more_formats {
                                Symbol::ChevronUp
                            } else {
                                Symbol::ChevronDown
                            }))
                            .selected(mehr_aktiv)
                            .tooltip(if self.more_formats {
                                "Weniger Formate"
                            } else {
                                "Mehr Formate: Überschrift, Größe, Farbe, Ausrichtung …"
                            })
                            .on_click(cx.listener(|f, _, _, cx| {
                                f.more_formats = !f.more_formats;
                                cx.notify();
                            })),
                    ),
            )
            .when(self.more_formats, |leiste| {
                leiste.child(self.mehr_zeile(cx))
            })
    }

    /// The second row behind "Aa".
    fn mehr_zeile(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let form = self.absatzform();
        let ausrichtung = self.ausrichtung();
        let knopf = |id: &'static str, symbol: Symbol, hinweis: &'static str, an: bool| {
            Button::new(id)
                .ghost()
                .small()
                .icon(Icon::new(symbol))
                .selected(an)
                .tooltip(hinweis)
        };
        let trenner = || div().w(px(1.0)).h(px(18.0)).mx_1().bg(cx.theme().border);
        h_flex()
            .id("schreibleiste-mehr")
            .w_full()
            .flex_wrap()
            .gap_0p5()
            .px_2()
            .py_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                knopf(
                    "absatz",
                    Symbol::Heading,
                    "Überschrift oder Absatz",
                    matches!(form, Some(Absatzform::Ueberschrift(_))),
                )
                .on_click(cx.listener(|f, _, _, cx| f.umschalten(Ausklapp::Absatz, cx))),
            )
            .child(
                knopf(
                    "groesse",
                    Symbol::ALargeSmall,
                    "Schriftgröße",
                    self.groesse() != Schriftgroesse::Normal,
                )
                .on_click(cx.listener(|f, _, _, cx| f.umschalten(Ausklapp::Groesse, cx))),
            )
            .child(
                knopf("farbe", Symbol::Palette, "Textfarbe", false)
                    .on_click(cx.listener(|f, _, _, cx| f.umschalten(Ausklapp::Farbe, cx))),
            )
            .child(
                knopf(
                    "durchgestrichen",
                    Symbol::Strikethrough,
                    "Durchgestrichen",
                    self.merkmal_an(Merkmal::Durchgestrichen),
                )
                .on_click(cx.listener(|f, _, _, cx| f.merkmal(Merkmal::Durchgestrichen, cx))),
            )
            .child(trenner())
            .child(
                knopf(
                    "ausruecken",
                    Symbol::ListIndentDecrease,
                    "Ausrücken (Umschalt+Tab)",
                    false,
                )
                .on_click(cx.listener(|f, _, _, cx| {
                    f.einruecken(-1, cx);
                })),
            )
            .child(
                knopf(
                    "einruecken",
                    Symbol::ListIndentIncrease,
                    "Einrücken (Tab)",
                    false,
                )
                .on_click(cx.listener(|f, _, _, cx| {
                    f.einruecken(1, cx);
                })),
            )
            .child(trenner())
            .child(
                knopf(
                    "links",
                    Symbol::TextAlignStart,
                    "Linksbündig",
                    ausrichtung == Ausrichtung::Links,
                )
                .on_click(cx.listener(|f, _, _, cx| f.ausrichtung_setzen(Ausrichtung::Links, cx))),
            )
            .child(
                knopf(
                    "mitte",
                    Symbol::TextAlignCenter,
                    "Zentriert",
                    ausrichtung == Ausrichtung::Mitte,
                )
                .on_click(cx.listener(|f, _, _, cx| f.ausrichtung_setzen(Ausrichtung::Mitte, cx))),
            )
            .child(
                knopf(
                    "rechts",
                    Symbol::TextAlignEnd,
                    "Rechtsbündig",
                    ausrichtung == Ausrichtung::Rechts,
                )
                .on_click(cx.listener(|f, _, _, cx| f.ausrichtung_setzen(Ausrichtung::Rechts, cx))),
            )
            .child(trenner())
            .child(
                knopf(
                    "ohne",
                    Symbol::RemoveFormatting,
                    "Formatierung entfernen",
                    false,
                )
                .on_click(cx.listener(|f, _, _, cx| f.formatierung_entfernen(cx))),
            )
            .child(trenner())
            .child(
                knopf(
                    "zurueck",
                    Symbol::Undo,
                    concat!("Zurücknehmen (", taste!("Z"), ")"),
                    false,
                )
                .disabled(!self.kann_zuruecknehmen())
                .on_click(cx.listener(|f, _, _, cx| f.zuruecknehmen(cx))),
            )
            .child(
                knopf(
                    "vor",
                    Symbol::Redo,
                    concat!("Wiederholen (", taste!(umschalt "Z"), ")"),
                    false,
                )
                .disabled(!self.kann_wiederholen())
                .on_click(cx.listener(|f, _, _, cx| f.wiederholen(cx))),
            )
    }

    pub(super) fn ausklapp_zeile(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ausklapp = self.ausklapp?;
        let zeile = h_flex()
            .id("ausklapp")
            .w_full()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().muted);
        let wahl = |id: SharedString, text: &'static str, an: bool| {
            Button::new(id)
                .xsmall()
                .label(text)
                .when(an, |k| k.primary())
                .when(!an, |k| k.ghost())
        };
        let zeile =
            match ausklapp {
                Ausklapp::Verweis => {
                    let vorhanden = self.verweis_hier().is_some();
                    zeile
                        .child(div().text_sm().child("Verweis auf"))
                        .child(div().flex_1().child(Input::new(&self.verweisfeld).small()))
                        .child(
                            Button::new("verweis-ok")
                                .primary()
                                .xsmall()
                                .label("Übernehmen")
                                .on_click(cx.listener(|f, _, window, cx| {
                                    f.verweis_uebernehmen(window, cx)
                                })),
                        )
                        .when(vorhanden, |zeile| {
                            zeile.child(
                                Button::new("verweis-weg")
                                    .ghost()
                                    .xsmall()
                                    .label("Entfernen")
                                    .on_click(cx.listener(|f, _, window, cx| {
                                        f.verweis_setzen(None, cx);
                                        f.ausklapp = None;
                                        f.fokussieren(window, cx);
                                    })),
                            )
                        })
                        .child(
                            Button::new("verweis-nicht")
                                .ghost()
                                .xsmall()
                                .label("Abbrechen")
                                .on_click(cx.listener(|f, _, window, cx| {
                                    f.ausklapp = None;
                                    f.fokussieren(window, cx);
                                    cx.notify();
                                })),
                        )
                }
                Ausklapp::Farbe => zeile
                    .child(div().text_sm().mr_1().child("Textfarbe"))
                    .children(FARBEN.iter().map(|(name, wert)| {
                        let wert = (*wert).to_owned();
                        let farbe = super::farbe_lesen(&wert).unwrap_or_default();
                        div()
                            .id(SharedString::from(format!("farbe-{name}")))
                            .size(px(18.0))
                            .rounded_full()
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(farbe)
                            .cursor_pointer()
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(*name).build(window, cx)
                            })
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |f, _, window, cx| {
                                f.farbe_setzen(Some(wert.clone()), cx);
                                f.ausklapp = None;
                                f.fokussieren(window, cx);
                            }))
                    }))
                    .child(
                        wahl("farbe-ohne".into(), "Ohne Farbe", false).on_click(cx.listener(
                            |f, _, window, cx| {
                                f.farbe_setzen(None, cx);
                                f.ausklapp = None;
                                f.fokussieren(window, cx);
                            },
                        )),
                    ),
                Ausklapp::Groesse => {
                    let jetzt = self.groesse();
                    zeile
                        .child(div().text_sm().mr_1().child("Größe des Absatzes"))
                        .children(
                            [
                                (Schriftgroesse::Klein, "Klein"),
                                (Schriftgroesse::Normal, "Normal"),
                                (Schriftgroesse::Gross, "Groß"),
                            ]
                            .into_iter()
                            .map(|(groesse, text)| {
                                wahl(format!("groesse-{text}").into(), text, jetzt == groesse)
                                    .on_click(cx.listener(move |f, _, window, cx| {
                                        f.groesse_setzen(groesse, cx);
                                        f.ausklapp = None;
                                        f.fokussieren(window, cx);
                                    }))
                            }),
                        )
                }
                Ausklapp::Absatz => {
                    let jetzt = self.absatzform();
                    zeile
                        .child(div().text_sm().mr_1().child("Absatzart"))
                        .children(
                            [
                                (Absatzform::Absatz, "Absatz"),
                                (Absatzform::Ueberschrift(1), "Überschrift 1"),
                                (Absatzform::Ueberschrift(2), "Überschrift 2"),
                                (Absatzform::Ueberschrift(3), "Überschrift 3"),
                            ]
                            .into_iter()
                            .map(|(form, text)| {
                                wahl(format!("form-{text}").into(), text, jetzt == Some(form))
                                    .on_click(cx.listener(move |f, _, window, cx| {
                                        f.absatzform_setzen(form, cx);
                                        f.ausklapp = None;
                                        f.fokussieren(window, cx);
                                    }))
                            }),
                        )
                }
            };
        Some(zeile.into_any_element())
    }
}
