//! Die Einstellungen (#11742): links die Bereiche, rechts je Bereich eine
//! Seite mit Überschrift, Gruppen und kurzen Erklärungen.
//!
//! Was für ein Konto gilt, steht auf der Seite dieses Kontos. Was für das
//! Programm auf diesem Gerät gilt — Darstellung, Lesen, Benachrichtigungen —,
//! hat je eine eigene Seite. Vorher stand beides untereinander in einer
//! schmalen Spalte neben dem Kontoformular, und man musste suchen, ob eine
//! Einstellung zum Konto gehört oder zum Gerät.
//!
//! Die Einstellungen ersetzen beim Öffnen das ganze Fenster: Die
//! Ordnerleiste daneben war eine zweite Navigation, die mit dieser hier nichts
//! zu tun hatte. Zurück geht es oben links, wo sonst „Neue E-Mail“ steht.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{Anmeldeart, Gesundheit, Protokoll, Verschluesselung};

use crate::{Einstellungen, Farbmodus, Farbschema, Formular, Postfach, Symbol, leise, mailschrift};

/// Welche Seite rechts steht. Ein Konto ist kein eigener Bereich, sondern
/// `Konto` mit der `konto_id` der Einstellungen — `None` heisst: neues Konto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Bereich {
    #[default]
    Konto,
    Darstellung,
    Lesen,
    Benachrichtigungen,
    /// Der Postfachassistent (`assistent_seite.rs`).
    Assistent,
}

impl Bereich {
    /// Die Bereiche, die für das ganze Programm gelten, in der Reihenfolge
    /// der Navigation.
    const ALLGEMEIN: [(Bereich, Symbol, &'static str); 4] = [
        (Bereich::Darstellung, Symbol::Palette, "Darstellung"),
        (Bereich::Lesen, Symbol::BookOpen, "Lesen"),
        (
            Bereich::Benachrichtigungen,
            Symbol::Bell,
            "Benachrichtigungen",
        ),
        (Bereich::Assistent, Symbol::Sparkles, "Assistent"),
    ];
}

/// Wie es einem Konto geht, in Worten und als Ton für den Punkt davor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ton {
    Gut,
    Achtung,
    Fehler,
    Leise,
}

fn kontozustand(gesundheit: &Gesundheit) -> (&'static str, Ton) {
    match gesundheit {
        Gesundheit::Gut => ("Verbunden", Ton::Gut),
        Gesundheit::Wacklig { .. } => ("Verbindung wacklig", Ton::Achtung),
        Gesundheit::Kaputt { .. } => ("Gestört", Ton::Fehler),
        Gesundheit::AnmeldungNoetig { .. } => ("Anmeldung nötig", Ton::Fehler),
        Gesundheit::Unbekannt => ("Noch nicht geprüft", Ton::Leise),
    }
}

/// Kopf einer Seite: Titel, darunter ein Satz, worum es geht.
pub(crate) fn seitenkopf(
    titel: impl Into<SharedString>,
    unterzeile: impl IntoElement,
    cx: &App,
) -> Div {
    v_flex()
        .gap_1()
        .pb_5()
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(titel.into()),
        )
        .child(unterzeile)
}

pub(crate) fn unterzeile(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .whitespace_normal()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Eine Gruppe auf einer Seite: Überschrift, auf Wunsch eine Erklärung,
/// darunter die Bedienelemente. Gruppen trennt eine Linie.
pub(crate) fn gruppe(titel: &'static str, erklaerung: Option<&'static str>, cx: &App) -> Div {
    v_flex()
        .gap_3()
        .py_5()
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            v_flex()
                .gap_0p5()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(titel),
                )
                .when_some(erklaerung, |kopf, text| {
                    kopf.child(leise(text, cx).whitespace_normal())
                }),
        )
}

/// Ein Eingabefeld mit Beschriftung darüber.
fn feld(beschriftung: impl Into<SharedString>, zustand: &Entity<InputState>, cx: &App) -> Div {
    v_flex()
        .gap_1()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(beschriftung.into()),
        )
        .child(Input::new(zustand).small())
}

/// Beschriftung über einer Auswahl, wie bei einem Feld.
pub(crate) fn beschriftet(beschriftung: &'static str, inhalt: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .gap_1()
        .items_start()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(beschriftung),
        )
        .child(inhalt)
}

/// Der farbige Punkt vor einem Kontozustand.
fn zustandspunkt(ton: Ton, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .size(px(8.0))
        .flex_shrink_0()
        .rounded_full()
        .bg(match ton {
            Ton::Gut => theme.success,
            Ton::Achtung => theme.warning,
            Ton::Fehler => theme.danger,
            Ton::Leise => theme.muted_foreground,
        })
}

impl Postfach {
    /// Eine Seite wählen. Ein Klick auf das Konto, dessen Formular schon
    /// offen ist (oder auf „Konto hinzufügen“, während das neue offen ist),
    /// lädt nicht neu — sonst wäre eine halb getippte Änderung weg, nur weil
    /// man kurz bei der Darstellung nachgesehen hat.
    fn einstellungen_konto_zeigen(
        &mut self,
        konto_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.einstellungen.as_mut() {
            Some(einstellungen) if einstellungen.konto_id == konto_id => {
                einstellungen.bereich = Bereich::Konto;
                cx.notify();
            }
            _ => self.einstellungen_oeffnen(konto_id, window, cx),
        }
    }

    fn bereich_zeigen(&mut self, bereich: Bereich, cx: &mut Context<Self>) {
        if let Some(einstellungen) = self.einstellungen.as_mut() {
            einstellungen.bereich = bereich;
            cx.notify();
        }
    }

    /// Eine Auswahl aus wenigen festen Möglichkeiten als Knopfreihe —
    /// gewählt ist primär, der Rest umrandet, wie bei der Signatur.
    pub(crate) fn wahl<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        moeglichkeiten: &[(T, &'static str)],
        aktuell: T,
        cx: &mut Context<Self>,
        waehlen: impl Fn(&mut Postfach, T, &mut Window, &mut Context<Postfach>) + 'static,
    ) -> Div {
        let waehlen = std::rc::Rc::new(waehlen);
        h_flex()
            .gap_1()
            .children(
                moeglichkeiten
                    .iter()
                    .enumerate()
                    .map(|(nummer, (wert, beschriftung))| {
                        let (wert, gewaehlt) = (*wert, *wert == aktuell);
                        let waehlen = waehlen.clone();
                        Button::new((id, nummer))
                            .small()
                            .when(gewaehlt, |knopf| knopf.primary())
                            .when(!gewaehlt, |knopf| knopf.outline())
                            .label(*beschriftung)
                            .on_click(cx.listener(move |dies, _, window, cx| {
                                waehlen(dies, wert, window, cx)
                            }))
                    }),
            )
    }

    pub(crate) fn spalte_einstellungen(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(einstellungen) = &self.einstellungen else {
            return div().into_any_element();
        };
        let (seite, leiste) = match einstellungen.bereich {
            Bereich::Konto => {
                let (seite, leiste) = self.seite_konto(einstellungen, cx);
                (seite, Some(leiste))
            }
            Bereich::Darstellung => (self.seite_darstellung(cx), None),
            Bereich::Lesen => (self.seite_lesen(cx), None),
            Bereich::Benachrichtigungen => (self.seite_benachrichtigungen(cx), None),
            Bereich::Assistent => (self.seite_assistent(cx), None),
        };
        h_flex()
            .flex_1()
            .h_full()
            .child(self.einstellungen_navigation(einstellungen, cx))
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .child(
                        div()
                            // Je Seite eine eigene Kennung: Eine andere Seite
                            // beginnt oben, nicht bei der Scrollhöhe der vorigen.
                            .id(SharedString::from(format!(
                                "einstellungen-seite-{:?}-{}",
                                einstellungen.bereich,
                                einstellungen.konto_id.as_deref().unwrap_or("neu")
                            )))
                            .flex_1()
                            .overflow_y_scroll()
                            .child(div().px_8().pt_6().pb_4().max_w(px(640.0)).child(seite)),
                    )
                    .children(leiste),
            )
            .into_any_element()
    }

    /// Links: zurück zur Post, die Konten, die allgemeinen Bereiche. Sieht aus
    /// wie die Ordnerleiste, damit man sich nicht umgewöhnen muss.
    fn einstellungen_navigation(
        &self,
        einstellungen: &Einstellungen,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let auf_konto = einstellungen.bereich == Bereich::Konto;
        let gruppenkopf = |text: &'static str, cx: &App| {
            div()
                .px_2()
                .pt_4()
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(text)
        };

        let mut konten = v_flex().gap_px().child(gruppenkopf("Konten", cx));
        for (nummer, konto) in self.konten.iter().enumerate() {
            let gewaehlt =
                auf_konto && einstellungen.konto_id.as_deref() == Some(konto.id.as_str());
            let (_, ton) = kontozustand(&konto.gesundheit);
            let id = konto.id.clone();
            let zeile = self
                .seitenzeile(
                    ElementId::from(("einst-konto", nummer)),
                    Symbol::CircleUser,
                    konto.beschriftung.clone(),
                    0,
                    gewaehlt,
                    cx,
                )
                .when(ton == Ton::Fehler, |zeile| {
                    zeile.child(
                        Icon::new(Symbol::TriangleAlert)
                            .xsmall()
                            .text_color(cx.theme().warning),
                    )
                })
                .on_click(cx.listener(move |dies, _, window, cx| {
                    dies.einstellungen_konto_zeigen(Some(id.clone()), window, cx)
                }));
            konten = konten.child(zeile);
        }
        konten =
            konten.child(
                self.seitenzeile(
                    ElementId::from("konto-neu"),
                    Symbol::Plus,
                    "Konto hinzufügen".to_owned(),
                    0,
                    auf_konto && einstellungen.konto_id.is_none(),
                    cx,
                )
                .on_click(cx.listener(|dies, _, window, cx| {
                    dies.einstellungen_konto_zeigen(None, window, cx)
                })),
            );

        let mut allgemein = v_flex().gap_px().child(gruppenkopf("Allgemein", cx));
        for (bereich, symbol, name) in Bereich::ALLGEMEIN {
            allgemein = allgemein.child(
                self.seitenzeile(
                    ElementId::from(SharedString::from(format!("bereich-{name}"))),
                    symbol,
                    name.to_owned(),
                    0,
                    einstellungen.bereich == bereich,
                    cx,
                )
                .on_click(cx.listener(move |dies, _, window, cx| {
                    dies.bereich_zeigen(bereich, cx);
                    if bereich == Bereich::Assistent {
                        dies.assistent_seite_oeffnen(window, cx);
                    }
                })),
            );
        }

        let theme = cx.theme();
        v_flex()
            .w(px(self.breiten().leiste))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(theme.sidebar_border)
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .child(
                div().p_3().child(
                    Button::new("zur-post")
                        .outline()
                        .w_full()
                        .icon(Symbol::ArrowLeft)
                        .label("Zurück zur Post")
                        .on_click(
                            cx.listener(|dies, _, _window, cx| dies.einstellungen_schliessen(cx)),
                        ),
                ),
            )
            .child(
                div()
                    .id("einstellungen-navigation")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(v_flex().px_2().pb_3().child(konten).child(allgemein)),
            )
    }

    /// Ein Konto: Absender, Server, Signatur, Entfernen. Speichern und
    /// Prüfen stehen in einer Leiste unter der Seite, damit sie nicht erst
    /// nach dem Scrollen auftauchen.
    fn seite_konto(
        &self,
        einstellungen: &Einstellungen,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let browser_block = self.browser_block(einstellungen, cx);
        let signatur_block = self.signatur_einstellungen(
            einstellungen.konto_id.as_deref(),
            &self.felder.signatur,
            cx,
        );
        let felder = &self.felder;
        let jmap = einstellungen.protokoll == Protokoll::Jmap;
        let neu = einstellungen.konto_id.is_none();
        let gesperrt = einstellungen.laedt || einstellungen.laeuft;
        let konto = einstellungen
            .konto_id
            .as_deref()
            .and_then(|id| self.konten.iter().find(|konto| konto.id == id));

        // Kopf: Name des Kontos, darunter Adresse und Zustand.
        let kopf = match konto {
            Some(konto) => {
                let (zustand, ton) = kontozustand(&konto.gesundheit);
                seitenkopf(
                    konto.beschriftung.clone(),
                    h_flex()
                        .gap_2()
                        .items_center()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(konto.adresse.clone())
                        .child("·")
                        .child(zustandspunkt(ton, cx))
                        .child(zustand),
                    cx,
                )
            }
            None => seitenkopf(
                if neu { "Konto hinzufügen" } else { "Konto" },
                unterzeile(
                    if neu {
                        "Ein Postfach auf diesem Gerät einrichten."
                    } else {
                        "Wird geladen …"
                    },
                    cx,
                ),
                cx,
            ),
        };

        let protokollwahl = self.wahl(
            "protokoll",
            &[(Protokoll::Imap, "IMAP + SMTP"), (Protokoll::Jmap, "JMAP")],
            einstellungen.protokoll,
            cx,
            |dies, protokoll, window, cx| dies.protokoll_waehlen(protokoll, window, cx),
        );
        let verschluesselungswahl = self.wahl(
            "verschluesselung",
            &[
                (Verschluesselung::Tls, "TLS"),
                (Verschluesselung::Starttls, "STARTTLS"),
            ],
            einstellungen.verschluesselung,
            cx,
            |dies, verschluesselung, window, cx| {
                dies.verschluesselung_waehlen(verschluesselung, window, cx)
            },
        );

        let mut seite = v_flex().child(kopf);
        if let Some(block) = browser_block {
            seite = seite.child(
                gruppe(
                    if neu {
                        "Im Browser anmelden"
                    } else {
                        "Anmeldung"
                    },
                    (!neu).then_some(
                        "Server und Zugang legt der Anbieter fest; ein Passwort gibt es für \
                         dieses Konto nicht.",
                    ),
                    cx,
                )
                .child(block),
            );
        }

        seite = seite.child(
            gruppe("Absender", Some("So erscheinst du bei den Empfängern."), cx)
                .child(feld(
                    "Absendername (steht im „Von“)",
                    &felder.absendername,
                    cx,
                ))
                .child(feld("E-Mail-Adresse", &felder.adresse, cx))
                .child(feld(
                    "Bezeichnung (nur für dich, in der Seitenleiste)",
                    &felder.beschriftung,
                    cx,
                )),
        );

        // Bei einem im Browser angemeldeten Konto gehören Server und Zugang
        // dem Anbieter; hier gäbe es nur etwas kaputtzumachen.
        if einstellungen.anbieter.is_none() {
            let mut server = gruppe(
                "Server und Anmeldung",
                Some(if jmap {
                    "Verschlüsselung: HTTPS. Ohne Verschlüsselung meldet sich RustyMail nirgends an."
                } else {
                    "Ohne Verschlüsselung meldet sich RustyMail nirgends an."
                }),
                cx,
            )
            .child(beschriftet("Protokoll", protokollwahl, cx))
            .child(
                h_flex()
                    .gap_3()
                    .items_end()
                    .child(feld(
                        if jmap { "JMAP-Server" } else { "IMAP-Server" },
                        &felder.host,
                        cx,
                    ))
                    .child(div().w(px(150.0)).flex_shrink_0().child(feld(
                        format!("Port (leer = {})", Formular::vorgabeport(einstellungen.protokoll)),
                        &felder.port,
                        cx,
                    ))),
            )
            .when(!jmap, |server| {
                server.child(beschriftet("Verschlüsselung beim Lesen", verschluesselungswahl, cx))
            })
            .when(jmap, |server| {
                server.child(feld(
                    "Sitzungsadresse (leer = https://Server)",
                    &felder.jmap_sitzung,
                    cx,
                ))
            })
            .child(feld("Benutzername (leer = Adresse)", &felder.benutzer, cx))
            .child(feld(
                if neu {
                    "Passwort"
                } else {
                    "Neues Passwort (leer = unverändert)"
                },
                &felder.passwort,
                cx,
            ));
            if einstellungen.anmeldeart == Anmeldeart::XOauth2 {
                server = server.child(leise(
                    "Dieses Konto meldet sich mit XOAUTH2 an. Das Passwortfeld nimmt dann ein \
                     Zugriffstoken.",
                    cx,
                ));
            }
            seite = seite.child(server);

            if !jmap {
                seite = seite.child(
                    gruppe(
                        "Postausgang (SMTP)",
                        Some("465 mit TLS, 587 mit STARTTLS."),
                        cx,
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .items_end()
                            .child(feld("SMTP-Server (leer = wie IMAP)", &felder.smtp_host, cx))
                            .child(div().w(px(150.0)).flex_shrink_0().child(feld(
                                "Port (leer = 465)",
                                &felder.smtp_port,
                                cx,
                            ))),
                    ),
                );
            }
        }

        seite = seite.child(gruppe("Schreiben und Signatur", None, cx).child(signatur_block));

        // Entfernen, mit Rückfrage
        if let Some(konto_id) = einstellungen.konto_id.clone() {
            let mut gefahr = gruppe(
                "Konto entfernen",
                Some(
                    "Löscht die Kopie auf diesem Rechner und das gespeicherte Passwort. Das \
                     Postfach auf dem Server bleibt, wie es ist.",
                ),
                cx,
            );
            if einstellungen.entfernen_frage {
                gefahr = gefahr
                    .child(div().text_sm().child("Wirklich entfernen?"))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("entfernen-ja")
                                    .danger()
                                    .small()
                                    .label("Ja, entfernen")
                                    .on_click(cx.listener(move |dies, _, window, cx| {
                                        dies.entfernen(konto_id.clone(), window, cx)
                                    })),
                            )
                            .child(
                                Button::new("entfernen-nein")
                                    .ghost()
                                    .small()
                                    .label("Abbrechen")
                                    .on_click(cx.listener(|dies, _, _window, cx| {
                                        if let Some(einstellungen) = dies.einstellungen.as_mut() {
                                            einstellungen.entfernen_frage = false;
                                        }
                                        cx.notify();
                                    })),
                            ),
                    );
            } else {
                gefahr = gefahr.child(
                    h_flex().child(
                        Button::new("entfernen")
                            .danger()
                            .small()
                            .label("Konto entfernen …")
                            .on_click(cx.listener(|dies, _, _window, cx| {
                                if let Some(einstellungen) = dies.einstellungen.as_mut() {
                                    einstellungen.entfernen_frage = true;
                                }
                                cx.notify();
                            })),
                    ),
                );
            }
            seite = seite.child(gefahr);
        }

        // Die Leiste unten: Speichern, Prüfen, und was dabei herauskam.
        let theme = cx.theme();
        let ergebnis: Option<AnyElement> = match &einstellungen.pruefung {
            Some(Gesundheit::Gut) => Some(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .text_sm()
                    .text_color(theme.success)
                    .child(Icon::new(Symbol::CircleCheck).small())
                    .child(if jmap {
                        "Anmeldung klappt."
                    } else {
                        "Anmeldung klappt — Posteingang und Postausgang."
                    })
                    .into_any_element(),
            ),
            Some(
                Gesundheit::Kaputt { grund }
                | Gesundheit::Wacklig { grund }
                | Gesundheit::AnmeldungNoetig { grund },
            ) => Some(
                h_flex()
                    .gap_1p5()
                    .items_start()
                    .text_sm()
                    .text_color(theme.danger)
                    .child(Icon::new(Symbol::CircleX).small())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .child(grund.clone()),
                    )
                    .into_any_element(),
            ),
            Some(Gesundheit::Unbekannt) | None => None,
        };
        let leiste = h_flex()
            .flex_shrink_0()
            .gap_2()
            .items_center()
            .px_8()
            .py_3()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                Button::new("einst-speichern")
                    .primary()
                    .small()
                    .loading(einstellungen.laeuft)
                    .disabled(gesperrt)
                    .label(if neu { "Konto anlegen" } else { "Speichern" })
                    .on_click(
                        cx.listener(|dies, _, window, cx| dies.einstellungen_speichern(window, cx)),
                    ),
            )
            .child(
                Button::new("einst-pruefen")
                    .outline()
                    .small()
                    .loading(einstellungen.pruefung_laeuft)
                    .disabled(gesperrt || einstellungen.pruefung_laeuft)
                    .label("Verbindung prüfen")
                    .on_click(
                        cx.listener(|dies, _, window, cx| dies.einstellungen_pruefen(window, cx)),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .pl_2()
                    .gap_0p5()
                    .children(ergebnis)
                    .when_some(einstellungen.hinweis.clone(), |spalte, hinweis| {
                        spalte.child(div().text_sm().whitespace_normal().child(hinweis))
                    }),
            );

        (seite.into_any_element(), leiste.into_any_element())
    }

    fn seite_darstellung(&self, cx: &mut Context<Self>) -> AnyElement {
        let hell_dunkel = self.wahl(
            "darstellung",
            &Farbmodus::ALLE,
            self.farbmodus,
            cx,
            |dies, modus, window, cx| dies.farbmodus_waehlen(modus, window, cx),
        );
        let farbschema = self.wahl(
            "farbschema",
            &Farbschema::ALLE,
            self.farbschema,
            cx,
            |dies, schema, window, cx| dies.farbschema_waehlen(schema, window, cx),
        );
        let gattung = self.wahl(
            "mailschrift",
            &[
                (mail_html::GenericFamily::SansSerif, "Serifenlos"),
                (mail_html::GenericFamily::Serif, "Mit Serifen"),
            ],
            self.mailschrift.generic_family,
            cx,
            |dies, gattung, _window, cx| {
                let vorgabe = mail_html::DefaultFont {
                    generic_family: gattung,
                    font: dies.mailschrift.font.clone(),
                };
                dies.mailschrift_waehlen(vorgabe, cx)
            },
        );
        let system = (self.farbmodus == Farbmodus::System).then(|| {
            leise(
                if cx.theme().is_dark() {
                    "Das System zeigt gerade: dunkel"
                } else {
                    "Das System zeigt gerade: hell"
                },
                cx,
            )
        });

        v_flex()
            .child(seitenkopf(
                "Darstellung",
                unterzeile(
                    "Gilt für alle Konten auf diesem Gerät und wirkt sofort.",
                    cx,
                ),
                cx,
            ))
            .child(
                gruppe("Hell oder dunkel", None, cx)
                    .child(h_flex().child(hell_dunkel))
                    .children(system),
            )
            .child(gruppe("Farbschema", None, cx).child(h_flex().child(farbschema)))
            .child(
                gruppe(
                    "Schrift in Mails",
                    Some("Für Mails, die keine Schrift nennen. Thunderbird zeigt sie serifenlos."),
                    cx,
                )
                .child(h_flex().child(gattung))
                .when_some(self.schriftauswahl.as_ref(), |gruppe, (auswahl, _)| {
                    gruppe.child(beschriftet(
                        "Bestimmte Schrift",
                        div().w(px(280.0)).child(
                            Select::new(auswahl)
                                .small()
                                .placeholder(mailschrift::SYSTEMSTANDARD)
                                .menu_width(px(320.0))
                                .search_placeholder("Schrift suchen"),
                        ),
                        cx,
                    ))
                }),
            )
            .into_any_element()
    }

    fn seite_lesen(&self, cx: &mut Context<Self>) -> AnyElement {
        let order = self.wahl(
            "time-order",
            &crate::verlauf::TimeOrder::ALL,
            self.time_order,
            cx,
            |dies, order, _window, cx| dies.time_order_choose(order, cx),
        );
        v_flex()
            .child(seitenkopf(
                "Lesen",
                unterzeile("Gilt für alle Konten auf diesem Gerät.", cx),
                cx,
            ))
            .child(
                gruppe(
                    "Reihenfolge im Gespräch",
                    Some("Wo die neueste Nachricht steht: unten, wie in einem Chat, oder oben."),
                    cx,
                )
                .child(h_flex().child(order)),
            )
            .child(
                gruppe(
                    "Bilder automatisch laden",
                    Some("Bilder aus dem Netz lädt RustyMail nur von diesen Absendern ohne Nachfrage."),
                    cx,
                )
                .child(self.bilderfreigaben_zeigen(cx)),
            )
            .into_any_element()
    }

    fn seite_benachrichtigungen(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .child(seitenkopf(
                "Benachrichtigungen",
                unterzeile("Gilt für dieses Gerät.", cx),
                cx,
            ))
            .child(
                gruppe(
                    "Neue Post",
                    Some(
                        "Wenn das Fenster nicht vorn ist: Absender und Betreff neuer Mails im \
                         Eingang.",
                    ),
                    cx,
                )
                .child(
                    h_flex().child(
                        Switch::new("benachrichtigungen")
                            .checked(self.benachrichtigungen.an)
                            .label("Bei neuer Post benachrichtigen")
                            .on_click(cx.listener(|dies, an: &bool, _window, cx| {
                                dies.benachrichtigungen_waehlen(*an, cx)
                            })),
                    ),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // Nicht `super::*`: Das holt `gpui_kit::*` herein, und dessen `test`
    // überdeckt `#[test]` (#7313).
    use super::{Ton, kontozustand};
    use mail_core::Gesundheit;

    /// Jeder Zustand hat ein eigenes Wort, und alles, was den Abgleich
    /// anhält, ist rot — das Warnzeichen in der Navigation hängt daran.
    #[test]
    fn jeder_kontozustand_hat_wort_und_ton() {
        let grund = || "x".to_owned();
        let faelle = [
            (Gesundheit::Gut, Ton::Gut),
            (Gesundheit::Wacklig { grund: grund() }, Ton::Achtung),
            (Gesundheit::Kaputt { grund: grund() }, Ton::Fehler),
            (Gesundheit::AnmeldungNoetig { grund: grund() }, Ton::Fehler),
            (Gesundheit::Unbekannt, Ton::Leise),
        ];
        let mut woerter = Vec::new();
        for (gesundheit, ton) in faelle {
            let (wort, erhalten) = kontozustand(&gesundheit);
            assert_eq!(erhalten, ton, "{gesundheit:?}");
            woerter.push(wort);
        }
        woerter.sort();
        woerter.dedup();
        assert_eq!(woerter.len(), 5);
    }
}
