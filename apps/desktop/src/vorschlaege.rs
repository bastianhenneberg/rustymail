//! Der Bereich „Vorschläge“: was Agenten in nanohive vorschlagen, ansehen und
//! ablehnen (#11716). Freigeben geht hier noch nicht.
//!
//! Der Kern liefert alles fertig aufbereitet (`mail_core::vorschlaege`); hier
//! steht nur, wie es aussieht und was gerade offen ist. Drei Dinge gelten:
//!
//! - **Reiner Text in eigenem Rahmen.** Jeder Wert kommt von außen. Aus keinem
//!   wird ein Verweis oder HTML, und weil jeder in einem eigenen Kasten steht,
//!   kann keiner wie die nächste Angabe aussehen.
//! - **Unter den Augen ändert sich nichts.** Hat ein Agent den offenen
//!   Vorschlag geändert, bleibt der gelesene Text stehen, und entschieden wird
//!   erst nach „Neue Fassung ansehen“.
//! - **Leise.** Ist nanohive nicht eingerichtet, gibt es den Eintrag nicht.
//!   Ist es weg, steht das im Bereich und nirgends sonst.

use std::path::Path;
use std::time::{Duration, SystemTime};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{
    Kern, Tresor, Unbeantwortet, Vorschlagsansicht, Vorschlagsfehler, Vorschlagsliste,
    Vorschlagswirkung, Vorschlagszeile,
};

use crate::{
    KOPFHOEHE, Postfach, Schluesselbund, Symbol, datenverzeichnis, farbschema, leise,
    nanohive_einrichten, ueberschrift, werkzeug, zeitpunkt,
};

/// nanohive meldet sich nicht von selbst, also fragt die App nach. Es läuft
/// auf demselben Rechner; eine Runde kostet drei kleine Anfragen.
const TAKT: Duration = Duration::from_secs(30);

/// Ein Vorschlag, wie er gerade auf dem Bildschirm steht.
#[derive(Debug, Clone, PartialEq)]
struct Gezeigt {
    ansicht: Vorschlagsansicht,
    /// Bei nanohive steht inzwischen etwas anderes.
    ueberholt: bool,
}

#[derive(Default)]
pub(crate) struct Bereich {
    /// Der Bereich steht statt Mailliste und Lesespalte da.
    pub(crate) offen: bool,
    liste: Option<Vorschlagsliste>,
    gezeigt: Option<Gezeigt>,
    /// Der Vorschlag, dessen Ablehnung gerade unterwegs ist.
    laeuft: Option<String>,
    /// Was zuletzt geschah: abgelehnt, oder warum nicht.
    meldung: Option<String>,
    /// Was die Technik zur `meldung` sagt. Steht nur unter „Details“.
    meldung_technik: Option<String>,
    /// Welche „Details“ aufgeklappt sind.
    details: Details,
    /// Die Einrichtung, die zuletzt übernommen wurde. Klappte das nicht, etwa
    /// weil der Schlüsselbund zu blieb, fragt die App nicht alle 30 Sekunden
    /// neu, sondern erst nach dem nächsten Einrichten oder Start.
    versucht: Option<SystemTime>,
}

/// Die Technik hinter einem Satz ist eingeklappt, bis jemand sie sehen will.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Details {
    stoerung: bool,
    meldung: bool,
}

#[derive(Debug, Clone, Copy)]
enum Wofuer {
    Stoerung,
    Meldung,
}

impl Bereich {
    fn eingerichtet(&self) -> bool {
        self.liste.as_ref().is_some_and(|liste| liste.eingerichtet)
    }

    fn wartende(&self) -> &[Vorschlagszeile] {
        self.liste.as_ref().map_or(&[], |liste| &liste.wartende)
    }

    fn stoerung(&self) -> Option<&str> {
        self.liste.as_ref()?.stoerung.as_deref()
    }

    fn stoerung_technik(&self) -> Option<&str> {
        self.liste.as_ref()?.stoerung_technik.as_deref()
    }

    /// Setzt die Meldung samt Technik; deren Details sind wieder zu.
    fn melden(&mut self, satz: Option<String>, technik: Option<String>) {
        self.meldung = satz;
        self.meldung_technik = technik;
        self.details.meldung = false;
    }

    fn fehler_melden(&mut self, fehler: &Vorschlagsfehler) {
        self.melden(
            Some(fehler.to_string()),
            fehler.technik().map(str::to_owned),
        );
    }

    fn offene_id(&self) -> Option<&str> {
        Some(&self.gezeigt.as_ref()?.ansicht.zeile.id)
    }

    fn oeffnen(&mut self, ansicht: Vorschlagsansicht) {
        self.melden(None, None);
        self.gezeigt = Some(Gezeigt {
            ansicht,
            ueberholt: false,
        });
    }

    fn schliessen(&mut self) {
        self.gezeigt = None;
        self.melden(None, None);
    }

    /// Der Kern hat neu gelesen. `neu` ist der offene Vorschlag in seiner
    /// jetzigen Fassung, wenn es ihn noch gibt.
    fn nachgelesen(&mut self, liste: Vorschlagsliste, neu: Option<Vorschlagsansicht>) {
        if !liste.eingerichtet {
            // Getrennt (#1965) oder nie eingerichtet: Es gibt den Bereich
            // nicht, also auch nichts Offenes und keine Meldung.
            *self = Self {
                liste: Some(liste),
                versucht: self.versucht,
                ..Self::default()
            };
            return;
        }
        let gestoert = liste.stoerung.is_some();
        let wartet_noch = |id: &str| liste.wartende.iter().any(|zeile| zeile.id == id);
        if let Some(gezeigt) = &mut self.gezeigt {
            let zeile = &gezeigt.ansicht.zeile;
            match neu {
                // Inzwischen ist ein anderer offen, den betrifft es nicht.
                Some(neu) if neu.zeile.id != zeile.id => {}
                Some(neu) if dasselbe(&gezeigt.ansicht, &neu) => {
                    *gezeigt = Gezeigt {
                        ansicht: neu,
                        ueberholt: false,
                    };
                }
                Some(_) => gezeigt.ueberholt = true,
                None if wartet_noch(&zeile.id) => {}
                // Die eigene Ablehnung meldet sich selbst.
                None if self.laeuft.as_ref() == Some(&zeile.id) => {}
                None => {
                    if !gestoert && self.meldung.is_none() {
                        let satz = format!(
                            "Der Vorschlag zu „{}“ wartet nicht mehr: Er wurde anderswo \
                             entschieden, zurückgezogen oder ist abgelaufen.",
                            zeile.betreff
                        );
                        self.melden(Some(satz), None);
                    }
                    self.gezeigt = None;
                }
            }
        }
        if liste.stoerung_technik.is_none() {
            self.details.stoerung = false;
        }
        self.liste = Some(liste);
    }

    /// Warum sich der offene Vorschlag gerade nicht ablehnen lässt.
    fn gesperrt(&self) -> Option<&str> {
        let gezeigt = self.gezeigt.as_ref()?;
        if gezeigt.ueberholt {
            return Some("Der Vorschlag hat sich geändert, seit du ihn geöffnet hast.");
        }
        gezeigt.ansicht.ablehnen_gesperrt.as_deref()
    }

    /// Beginnt eine Ablehnung: Id und Prüfsumme genau der Fassung, die auf dem
    /// Bildschirm steht. Die Prüfsumme geht unverändert an den Kern.
    fn ablehnung(&mut self) -> Option<(String, String)> {
        if self.laeuft.is_some() || self.gesperrt().is_some() {
            return None;
        }
        let ansicht = &self.gezeigt.as_ref()?.ansicht;
        let auftrag = (ansicht.zeile.id.clone(), ansicht.digest.clone());
        self.laeuft = Some(auftrag.0.clone());
        self.melden(None, None);
        Some(auftrag)
    }

    fn abgelehnt(&mut self, id: &str, ergebnis: Result<(), Vorschlagsfehler>) {
        self.laeuft = None;
        match ergebnis {
            Err(fehler) => self.fehler_melden(&fehler),
            Ok(()) => {
                let satz = match self.gezeigt.take_if(|eines| eines.ansicht.zeile.id == id) {
                    Some(eines) => format!("Abgelehnt: „{}“", eines.ansicht.zeile.betreff),
                    None => "Abgelehnt.".to_owned(),
                };
                self.melden(Some(satz), None);
            }
        }
    }
}

/// Ob ein Mensch, der `alt` gelesen hat, damit auch `neu` kennt.
fn dasselbe(alt: &Vorschlagsansicht, neu: &Vorschlagsansicht) -> bool {
    alt.digest == neu.digest
        && alt.felder == neu.felder
        && alt.beschreibung == neu.beschreibung
        && alt.zeile.antwort_an == neu.zeile.antwort_an
}

/// Wort für die Wirkung, und ob es eine Warnung ist.
fn wirkung(wirkung: &Vorschlagswirkung) -> (String, bool) {
    match wirkung {
        Vorschlagswirkung::BleibtImHaus => ("bleibt im Haus".to_owned(), false),
        Vorschlagswirkung::GehtNachAussen => ("geht nach außen".to_owned(), true),
        Vorschlagswirkung::Unwiderruflich => {
            ("lässt sich nicht rückgängig machen".to_owned(), true)
        }
        Vorschlagswirkung::Unbekannt { wort } => (
            format!("unbekannt („{wort}“), vielleicht nicht rückgängig zu machen"),
            true,
        ),
    }
}

/// Liest bei nanohive nach und gibt zurück, was danach zu zeigen ist. Ohne
/// eingerichtetes nanohive ist RustyMail ein Mailprogramm wie jedes andere:
/// Dann wird weder der Schlüsselbund gefragt noch etwas verbunden.
async fn lesen(
    kern: &Kern,
    tresor: &dyn Tresor,
    verzeichnis: &Path,
    versucht: Option<SystemTime>,
) -> (
    Option<SystemTime>,
    Result<Vorschlagsliste, Vorschlagsfehler>,
) {
    let eingerichtet = nanohive_einrichten::eingerichtet_am(verzeichnis);
    // `rustymail nanohive-trennen` lief, während die App offen war (#1965):
    // Der Kern vergisst Zugang und Vorschläge, der Bereich verschwindet.
    if eingerichtet.is_none() && versucht.is_some() {
        kern.nanohive_trennen().await;
    }
    if eingerichtet.is_some()
        && eingerichtet != versucht
        && let Err(grund) = nanohive_einrichten::aus_dem_tresor(kern, tresor, verzeichnis).await
    {
        tracing::warn!(%grund, "nanohive ist eingerichtet, aber nicht verbunden");
    }
    if eingerichtet.is_some()
        && let Err(fehler) = kern.vorschlaege_abgleichen().await
    {
        // Steht als `stoerung` in der Liste, dort sieht es, wen es angeht.
        tracing::debug!(%fehler, "Vorschläge nicht gelesen");
    }
    (eingerichtet, kern.vorschlaege().await)
}

impl Postfach {
    /// Vom Start an im Takt nachsehen. Endet mit dem Fenster.
    pub(crate) fn vorschlaege_beobachten(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.vorschlaege_lesen(window, cx);
        cx.spawn_in(window, async move |dies, cx| {
            loop {
                cx.background_executor().timer(TAKT).await;
                if dies
                    .update_in(cx, |dies, window, cx| dies.vorschlaege_lesen(window, cx))
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
    }

    fn vorschlaege_lesen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let versucht = self.vorschlaege.versucht;
        self.im_kern(
            window,
            cx,
            async move {
                let verzeichnis = datenverzeichnis();
                lesen(&kern, &Schluesselbund, Path::new(&verzeichnis), versucht).await
            },
            |dies, (versucht, liste), window, cx| {
                dies.vorschlaege.versucht = versucht;
                // Beim ersten Mal kommt kein Ereignis, wenn nichts da ist.
                if let Ok(liste) = liste {
                    dies.vorschlaege.liste = Some(liste);
                }
                dies.vorschlaege_nachlesen(window, cx);
            },
        );
    }

    /// Holt den Stand des Kerns, ohne bei nanohive nachzufragen.
    pub(crate) fn vorschlaege_nachlesen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let offen = self.vorschlaege.offene_id().map(str::to_owned);
        self.im_kern(
            window,
            cx,
            async move {
                let liste = kern.vorschlaege().await?;
                let neu = match offen {
                    Some(id) => kern.vorschlag(id).await.ok(),
                    None => None,
                };
                Ok::<_, Vorschlagsfehler>((liste, neu))
            },
            |dies, ergebnis, _window, _cx| match ergebnis {
                Ok((liste, neu)) => dies.vorschlaege.nachgelesen(liste, neu),
                Err(fehler) => tracing::warn!(%fehler, "Vorschläge nicht lesbar"),
            },
        );
    }

    fn vorschlaege_oeffnen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.einstellungen.is_some() {
            self.einstellungen_schliessen(cx);
        }
        self.vorschlaege.offen = true;
        self.vorschlaege_lesen(window, cx);
        cx.notify();
    }

    fn vorschlag_oeffnen(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        self.im_kern(
            window,
            cx,
            async move { kern.vorschlag(id).await },
            |dies, ergebnis, _window, _cx| match ergebnis {
                Ok(ansicht) => dies.vorschlaege.oeffnen(ansicht),
                Err(fehler) => {
                    dies.vorschlaege.schliessen();
                    dies.vorschlaege.fehler_melden(&fehler);
                }
            },
        );
    }

    fn vorschlag_ablehnen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let Some((id, digest)) = self.vorschlaege.ablehnung() else {
            return;
        };
        cx.notify();
        let angefragt = id.clone();
        self.im_kern(
            window,
            cx,
            async move { kern.vorschlag_ablehnen(id, digest).await },
            move |dies, ergebnis, window, cx| {
                dies.vorschlaege.abgelehnt(&angefragt, ergebnis);
                // Danach stimmt die Liste, auch wenn die Antwort ausblieb.
                dies.vorschlaege_lesen(window, cx);
            },
        );
    }

    /// Esc schließt den offenen Vorschlag. `false`: Hier war nichts zu tun.
    pub(crate) fn vorschlag_schliessen(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.vorschlaege.offen {
            return false;
        }
        self.vorschlaege.schliessen();
        cx.notify();
        true
    }

    /// Der Eintrag in der Seitenleiste, mit der Zahl der wartenden.
    pub(crate) fn vorschlaege_eintrag(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.vorschlaege.eingerichtet() {
            return None;
        }
        let zeile = self.seitenzeile(
            ElementId::from("vorschlaege"),
            Symbol::Lightbulb,
            "Vorschläge".to_owned(),
            self.vorschlaege.wartende().len() as u32,
            self.vorschlaege.offen && self.einstellungen.is_none(),
            cx,
        );
        Some(
            zeile.on_click(cx.listener(|dies, _, window, cx| dies.vorschlaege_oeffnen(window, cx))),
        )
    }

    /// Statt der Mailliste: wer auf eine Entscheidung wartet, und darunter,
    /// was kein Agent beantwortet hat.
    pub(crate) fn spalte_vorschlaege(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bereich = &self.vorschlaege;
        let wartende = bereich.wartende();
        let unbeantwortet: &[Unbeantwortet] = bereich
            .liste
            .as_ref()
            .map_or(&[], |liste| &liste.unbeantwortet);
        let gelesen_am = bereich.liste.as_ref().and_then(|liste| liste.gelesen_am);

        let kopf = h_flex()
            .h(px(KOPFHOEHE))
            .flex_shrink_0()
            .px_4()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Vorschläge"),
            )
            .when(!wartende.is_empty(), |kopf| {
                kopf.child(
                    leise(
                        match wartende.len() {
                            1 => "1 wartet".to_owned(),
                            n => format!("{n} warten"),
                        },
                        cx,
                    )
                    .text_color(farbschema::zahl_ungelesen(cx.theme())),
                )
            });

        let stoerung = bereich.stoerung().map(|text| {
            v_flex()
                .flex_shrink_0()
                .gap_2()
                .px_4()
                .py_3()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    h_flex()
                        .gap_2()
                        .items_start()
                        .child(
                            Icon::new(Symbol::TriangleAlert)
                                .small()
                                .mt_1()
                                .text_color(cx.theme().warning),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .whitespace_normal()
                                .child(text.to_owned()),
                        ),
                )
                .children(self.details(Wofuer::Stoerung, bereich.stoerung_technik(), cx))
                .when_some(gelesen_am, |kasten, am| {
                    kasten.child(leise(
                        format!("Die Liste ist der Stand von {}.", zeitpunkt(am)),
                        cx,
                    ))
                })
                .child(
                    h_flex().child(
                        Button::new("vorschlaege-nochmal")
                            .outline()
                            .small()
                            .label("Erneut versuchen")
                            .on_click(cx.listener(|dies, _, window, cx| {
                                dies.vorschlaege_lesen(window, cx)
                            })),
                    ),
                )
        });

        let mut inhalt = v_flex().w_full();
        for (stelle, zeile) in wartende.iter().enumerate() {
            inhalt = inhalt.child(self.vorschlagszeile(stelle, zeile, cx));
        }
        if wartende.is_empty() && (gelesen_am.is_some() || bereich.stoerung().is_none()) {
            inhalt = inhalt.child(div().p_4().child(leise(
                if gelesen_am.is_some() {
                    "Kein Vorschlag wartet auf dich."
                } else {
                    "lädt…"
                },
                cx,
            )));
        }
        if !unbeantwortet.is_empty() {
            inhalt = inhalt.child(
                div()
                    .px_4()
                    .pt_5()
                    .pb_1()
                    .child(ueberschrift("Von keinem Agenten beantwortet", cx)),
            );
            for mail in unbeantwortet {
                inhalt = inhalt.child(unbeantwortet_zeile(mail, cx));
            }
        }

        v_flex()
            .w(relative(0.26))
            .min_w(px(340.0))
            .max_w(px(540.0))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar.blend(cx.theme().background.opacity(0.5)))
            .child(kopf)
            .children(stoerung)
            .child(
                div()
                    .id("vorschlagsliste")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(inhalt),
            )
    }

    /// Eine Zeile je Vorschlag. Der Empfänger steht zuerst und bricht um, statt
    /// gekürzt zu werden; deshalb sind die Zeilen verschieden hoch.
    fn vorschlagszeile(
        &self,
        stelle: usize,
        zeile: &Vorschlagszeile,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let offen = self.vorschlaege.offene_id() == Some(zeile.id.as_str());
        let id = zeile.id.clone();
        v_flex()
            .id(("vorschlag", stelle))
            .w_full()
            .px_4()
            .py_2()
            .gap_0p5()
            .border_b_1()
            .border_color(theme.border.opacity(0.5))
            .cursor_pointer()
            .when(offen, |reihe| reihe.bg(theme.list_active))
            .when(!offen, |reihe| {
                reihe.hover(|stil| stil.bg(theme.list_hover))
            })
            .child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_normal()
                            .child(format!("An {}", zeile.antwort_an)),
                    )
                    .when_some(zeile.vorgeschlagen_am, |reihe, am| {
                        reihe.child(leise(zeitpunkt(am), cx).flex_shrink_0())
                    }),
            )
            .child(div().truncate().text_sm().child(zeile.betreff.clone()))
            .child(leise(format!("Von {}", zeile.von), cx).truncate())
            .child(leise(format!("Konto {}", zeile.konto), cx).truncate())
            .on_click(cx.listener(move |dies, _, window, cx| {
                dies.vorschlag_oeffnen(id.clone(), window, cx)
            }))
    }

    /// „Details“ zum Aufklappen: die Technik hinter einem Satz, oft englisch.
    /// `None`, wenn es keine gibt.
    fn details(
        &self,
        wofuer: Wofuer,
        technik: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let technik = technik?.to_owned();
        let (id, offen) = match wofuer {
            Wofuer::Stoerung => (
                "vorschlaege-details-stoerung",
                self.vorschlaege.details.stoerung,
            ),
            Wofuer::Meldung => (
                "vorschlaege-details-meldung",
                self.vorschlaege.details.meldung,
            ),
        };
        Some(
            v_flex()
                .gap_1()
                .items_start()
                .child(
                    Button::new(id)
                        .ghost()
                        .xsmall()
                        .label(if offen {
                            "Details ausblenden"
                        } else {
                            "Details"
                        })
                        .on_click(cx.listener(move |dies, _, _window, cx| {
                            let details = &mut dies.vorschlaege.details;
                            match wofuer {
                                Wofuer::Stoerung => details.stoerung = !details.stoerung,
                                Wofuer::Meldung => details.meldung = !details.meldung,
                            }
                            cx.notify();
                        })),
                )
                .when(offen, |kasten| {
                    kasten.child(leise(technik, cx).whitespace_normal().px_2())
                }),
        )
    }

    /// Statt der Lesespalte: der offene Vorschlag, ganz.
    pub(crate) fn spalte_vorschlag(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bereich = &self.vorschlaege;
        let spalte = v_flex().flex_1().min_w_0().h_full();
        let meldung = bereich.meldung.clone().map(|text| {
            v_flex()
                .gap_1()
                .flex_shrink_0()
                .min_h(px(KOPFHOEHE))
                .px_8()
                .py(px(14.0))
                .border_b_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().secondary)
                .text_sm()
                .whitespace_normal()
                .child(text)
                .children(self.details(Wofuer::Meldung, bereich.meldung_technik.as_deref(), cx))
        });
        let Some(Gezeigt { ansicht, ueberholt }) = &bereich.gezeigt else {
            return spalte.children(meldung).child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(
                        Icon::new(Symbol::Lightbulb)
                            .with_size(px(40.0))
                            .text_color(cx.theme().border),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Kein Vorschlag ausgewählt"),
                    ),
            );
        };
        let zeile = &ansicht.zeile;

        let kopf = h_flex()
            .h(px(KOPFHOEHE))
            .flex_shrink_0()
            .px_3()
            .pl_8()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_1()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Vorschlag eines Agenten"),
            )
            .when_some(zeile.verfaellt_am, |kopf, am| {
                kopf.child(leise(format!("verfällt {}", zeitpunkt(am)), cx))
            })
            .child(
                werkzeug("vorschlag-schliessen", Symbol::X, "Schließen").on_click(cx.listener(
                    |dies, _, _window, cx| {
                        dies.vorschlag_schliessen(cx);
                    },
                )),
            );

        let (wirkung, warnt) = wirkung(&zeile.wirkung);
        let konto = match zeile.konto_id {
            Some(_) => zeile.konto.clone(),
            None => format!("{} (hier nicht eingerichtet)", zeile.konto),
        };
        let angaben = [
            ("Konto", konto, false),
            ("Absender (laut Mail)", zeile.von.clone(), false),
            ("Betreff", zeile.betreff.clone(), false),
            ("Aktion", zeile.aktion.clone(), false),
            ("Was sie tut", ansicht.beschreibung.clone(), false),
            ("Wirkung", wirkung, warnt),
        ];
        let mut inhalt = v_flex().w_full().px_8().py_6().gap_4().child(
            v_flex()
                .gap_1()
                .child(ueberschrift("Antwort geht an", cx))
                .child(
                    rahmen(zeile.antwort_an.clone(), cx)
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD),
                ),
        );
        let mut tabelle = v_flex().gap_1p5();
        for (name, wert, warnt) in angaben {
            tabelle = tabelle.child(
                h_flex()
                    .gap_3()
                    .items_start()
                    .child(leise(name, cx).w(px(140.0)).flex_shrink_0().pt_1p5())
                    .child(
                        rahmen(wert, cx)
                            .flex_1()
                            .when(warnt, |kasten| kasten.border_color(cx.theme().warning)),
                    ),
            );
        }
        inhalt = inhalt.child(tabelle);
        for feld in &ansicht.felder {
            inhalt = inhalt.child(
                v_flex()
                    .gap_1()
                    .child(ueberschrift(feld.beschriftung.clone(), cx))
                    .child(rahmen(feld.wert.clone(), cx)),
            );
        }

        let laeuft = bereich.laeuft.is_some();
        let gesperrt = bereich.gesperrt().map(str::to_owned);
        let id = zeile.id.clone();
        // Unten und immer zu sehen, gleich wie lang der Text ist.
        let fuss = v_flex()
            .flex_shrink_0()
            .px_8()
            .py_3()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .when_some(gesperrt.clone(), |fuss, grund| {
                fuss.child(
                    h_flex()
                        .gap_2()
                        .items_start()
                        .child(
                            Icon::new(Symbol::TriangleAlert)
                                .small()
                                .mt_1()
                                .text_color(cx.theme().warning),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .whitespace_normal()
                                .child(grund),
                        ),
                )
            })
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .when(*ueberholt, |reihe| {
                        reihe.child(
                            Button::new("vorschlag-neu-ansehen")
                                .primary()
                                .small()
                                .label("Neue Fassung ansehen")
                                .on_click(cx.listener(move |dies, _, window, cx| {
                                    dies.vorschlag_oeffnen(id.clone(), window, cx)
                                })),
                        )
                    })
                    .child(
                        Button::new("vorschlag-ablehnen")
                            .outline()
                            .small()
                            .label(if laeuft {
                                "wird abgelehnt…"
                            } else {
                                "Ablehnen"
                            })
                            .disabled(laeuft || gesperrt.is_some())
                            .on_click(cx.listener(|dies, _, window, cx| {
                                dies.vorschlag_ablehnen(window, cx)
                            })),
                    )
                    .child(leise(ansicht.freigeben_gesperrt.clone(), cx)),
            );

        spalte
            .child(kopf)
            .children(meldung)
            .child(
                div()
                    // Je Vorschlag ein eigener Bildlauf: Jeder beginnt oben.
                    .id(ElementId::from(SharedString::from(format!(
                        "vorschlag-text-{}",
                        zeile.id
                    ))))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(inhalt),
            )
            .child(fuss)
    }
}

/// Ein Wert von außen: reiner Text im eigenen Kasten, ungekürzt.
fn rahmen(wert: String, cx: &App) -> Div {
    div()
        .min_w_0()
        .px_3()
        .py_1p5()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().secondary.opacity(0.4))
        .text_sm()
        .whitespace_normal()
        .child(wert)
}

fn unbeantwortet_zeile(mail: &Unbeantwortet, cx: &App) -> Div {
    let unlesbar = || "(nicht lesbar)".to_owned();
    v_flex()
        .w_full()
        .px_4()
        .py_2()
        .gap_0p5()
        .border_b_1()
        .border_color(cx.theme().border.opacity(0.5))
        .child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .child(mail.betreff.clone().unwrap_or_else(unlesbar)),
                )
                .when_some(mail.empfangen_am, |reihe, am| {
                    reihe.child(leise(zeitpunkt(am), cx).flex_shrink_0())
                }),
        )
        .child(
            leise(
                format!("Von {}", mail.von.clone().unwrap_or_else(unlesbar)),
                cx,
            )
            .truncate(),
        )
        .child(leise(format!("Konto {}", mail.konto), cx).truncate())
        .child(
            leise(
                match &mail.grund {
                    Some(grund) => format!("{}: {grund}", mail.stand),
                    None => mail.stand.clone(),
                },
                cx,
            )
            .whitespace_normal(),
        )
}

#[cfg(all(test, unix))]
mod tests {
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
    use core::prelude::v1::test;
    use std::sync::Arc;

    use mail_core::{Nanohiveort, Nanohivezugang};
    use nanohive_zugang::attrappe::{Attrappe, SCHLUESSEL, vorschlag};

    use super::*;
    use crate::konto_einrichten::tests::{Taschentresor, Wegwerf, kern};

    /// Der Bereich gegen ein gespieltes nanohive, ohne Fenster.
    struct Aufbau {
        kern: Arc<Kern>,
        nanohive: Attrappe,
        bereich: Bereich,
        _verzeichnis: Wegwerf,
    }

    impl Aufbau {
        /// Mit einem Vorschlag, der schon offen ist.
        async fn neu(name: &str) -> (Self, String) {
            let verzeichnis = Wegwerf::neu(&format!("vorschlaege-{name}"));
            let kern = kern(&verzeichnis, Arc::new(Taschentresor::default()));
            let socket = verzeichnis.0.join("n.sock");
            let nanohive = Attrappe::auf_socket(&socket).await;
            let id = nanohive.vorschlagen(vorschlag("abteilung", "Ja"));
            kern.nanohive_verbinden(Nanohivezugang {
                ort: Nanohiveort::Socket {
                    pfad: socket.display().to_string(),
                },
                schluessel: SCHLUESSEL.to_owned(),
            })
            .await
            .expect("verbunden");
            let mut aufbau = Self {
                kern,
                nanohive,
                bereich: Bereich::default(),
                _verzeichnis: verzeichnis,
            };
            aufbau.runde().await;
            aufbau.oeffnen(&id).await;
            (aufbau, id)
        }

        async fn oeffnen(&mut self, id: &str) {
            let ansicht = self.kern.vorschlag(id.to_owned()).await.expect("Ansicht");
            self.bereich.oeffnen(ansicht);
        }

        /// Wie `vorschlaege_lesen` und `vorschlaege_nachlesen`.
        async fn runde(&mut self) {
            let _ = self.kern.vorschlaege_abgleichen().await;
            let neu = match self.bereich.offene_id() {
                Some(id) => self.kern.vorschlag(id.to_owned()).await.ok(),
                None => None,
            };
            let liste = self.kern.vorschlaege().await.expect("Liste");
            self.bereich.nachgelesen(liste, neu);
        }

        async fn ablehnen(&mut self) {
            let (id, digest) = self.bereich.ablehnung().expect("ablehnbar");
            let ergebnis = self.kern.vorschlag_ablehnen(id.clone(), digest).await;
            self.bereich.abgelehnt(&id, ergebnis);
        }
    }

    #[tokio::test]
    async fn ablehnen_gibt_die_gezeigte_pruefsumme_unveraendert_weiter() {
        let (mut aufbau, id) = Aufbau::neu("digest").await;
        let gezeigt = aufbau.bereich.gezeigt.clone().unwrap().ansicht.digest;
        assert_eq!(gezeigt.len(), 64);
        aufbau.ablehnen().await;

        let entscheidungen = aufbau.nanohive.entscheidungen();
        assert_eq!(entscheidungen.len(), 1);
        assert_eq!(entscheidungen[0]["digest"], gezeigt.as_str());
        assert_eq!(entscheidungen[0]["approve"], false);
        assert_eq!(aufbau.nanohive.stand(&id), "refused");
        assert!(aufbau.bereich.gezeigt.is_none());

        aufbau.runde().await;
        assert!(aufbau.bereich.wartende().is_empty());
        assert_eq!(
            aufbau.bereich.meldung.as_deref(),
            Some("Abgelehnt: „Angebot“")
        );
    }

    #[tokio::test]
    async fn eine_neue_fassung_ersetzt_den_gelesenen_text_nicht() {
        let (mut aufbau, id) = Aufbau::neu("geaendert").await;
        let gelesen = aufbau.bereich.gezeigt.clone().unwrap().ansicht;
        aufbau
            .nanohive
            .aendern(&id, "/fields/0/value", "Nein".into());
        aufbau.runde().await;

        let gezeigt = aufbau.bereich.gezeigt.clone().unwrap();
        assert!(gezeigt.ueberholt);
        assert_eq!(gezeigt.ansicht, gelesen);
        assert!(aufbau.bereich.gesperrt().is_some());
        assert_eq!(aufbau.bereich.ablehnung(), None);
        assert!(aufbau.nanohive.entscheidungen().is_empty());

        // Erst wer die neue gesehen hat, entscheidet über sie.
        aufbau.oeffnen(&id).await;
        assert_eq!(
            aufbau.bereich.gezeigt.as_ref().unwrap().ansicht.felder[0].wert,
            "Nein"
        );
        aufbau.ablehnen().await;
        assert_eq!(aufbau.nanohive.stand(&id), "refused");
    }

    #[tokio::test]
    async fn anderswo_entschieden_schliesst_mit_begruendung() {
        let (mut aufbau, id) = Aufbau::neu("anderswo").await;
        aufbau.nanohive.setzen(&id, "/state", "approved".into());
        aufbau.runde().await;
        assert!(aufbau.bereich.gezeigt.is_none());
        let meldung = aufbau.bereich.meldung.clone().unwrap();
        assert!(meldung.contains("„Angebot“ wartet nicht mehr"), "{meldung}");
    }

    #[tokio::test]
    async fn ist_nanohive_weg_bleibt_stehen_was_offen_ist() {
        let (mut aufbau, _) = Aufbau::neu("weg").await;
        aufbau.nanohive.beenden().await;
        aufbau.runde().await;
        let stoerung = aufbau.bereich.stoerung().unwrap();
        // Der Satz ist deutsch, die Technik steht nur unter „Details“.
        assert_eq!(
            stoerung,
            "nanohive ist nicht erreichbar. Läuft es auf diesem Rechner?"
        );
        assert!(aufbau.bereich.stoerung_technik().is_some());
        assert!(!aufbau.bereich.details.stoerung, "zugeklappt");
        assert_eq!(aufbau.bereich.wartende().len(), 1);
        assert!(aufbau.bereich.gezeigt.is_some());

        // Ein Versuch sagt es, und danach geht es wieder.
        aufbau.ablehnen().await;
        assert!(
            aufbau
                .bereich
                .meldung
                .as_deref()
                .is_some_and(|text| text.starts_with("nanohive ist nicht erreichbar"))
        );
        assert!(aufbau.bereich.meldung_technik.is_some());
        assert!(aufbau.bereich.laeuft.is_none());
    }

    #[test]
    fn eine_unbekannte_wirkung_warnt() {
        assert!(!wirkung(&Vorschlagswirkung::BleibtImHaus).1);
        assert!(wirkung(&Vorschlagswirkung::GehtNachAussen).1);
        let (text, warnt) = wirkung(&Vorschlagswirkung::Unbekannt {
            wort: "sideways".to_owned(),
        });
        assert!(warnt && text.contains("sideways"));
    }

    /// Wer ihn anfasst, fällt auf.
    struct Unberuehrt;

    impl Tresor for Unberuehrt {
        fn lies(&self, _: String) -> mail_core::Ergebnis<Option<String>> {
            panic!("ohne nanohive wird der Schlüsselbund nicht gefragt")
        }
        fn schreib(&self, _: String, _: String) -> mail_core::Ergebnis<()> {
            panic!("ohne nanohive kommt nichts in den Schlüsselbund")
        }
        fn loesche(&self, _: String) -> mail_core::Ergebnis<()> {
            panic!("ohne nanohive ist nichts zu löschen")
        }
    }

    /// RustyMail ohne KI: kein Eintrag, keine Warnung, kein Verbindungsversuch,
    /// auch wenn auf nanohives Port jemand lauscht.
    #[tokio::test]
    async fn ohne_nanohive_deutet_nichts_darauf_hin() {
        let verzeichnis = Wegwerf::neu("vorschlaege-ohne");
        let kern = kern(&verzeichnis, Arc::new(Taschentresor::default()));
        let fremd = Attrappe::auf_port(7878).await;

        let mut bereich = Bereich::default();
        for _ in 0..3 {
            let (versucht, liste) =
                lesen(&kern, &Unberuehrt, &verzeichnis.0, bereich.versucht).await;
            bereich.versucht = versucht;
            bereich.nachgelesen(liste.expect("Liste"), None);
        }
        assert!(!bereich.eingerichtet(), "dann gäbe es den Eintrag");
        assert_eq!(bereich.stoerung(), None);
        assert_eq!(bereich.meldung, None);
        assert_eq!(bereich.versucht, None);
        assert!(!verzeichnis.0.join("nanohive").exists());
        if let Some(fremd) = fremd {
            assert_eq!(fremd.anfragen(), Vec::<String>::new());
        }
    }

    /// `rustymail nanohive-trennen`, während die App läuft (#1965): Bei der
    /// nächsten Runde ist der Bereich weg, ohne Neustart, und die App fragt
    /// nanohive nicht mehr. Ein neues Einrichten bringt ihn wieder.
    #[tokio::test]
    async fn nach_dem_trennen_verschwindet_der_bereich_ohne_neustart() {
        let verzeichnis = Wegwerf::neu("vorschlaege-trennen");
        let kern = kern(&verzeichnis, Arc::new(Taschentresor::default()));
        let socket = verzeichnis.0.join("n.sock");
        let nanohive = Attrappe::auf_socket(&socket).await;
        nanohive.vorschlagen(vorschlag("abteilung", "Ja"));
        let tresor = Taschentresor::default();
        let einrichten = || {
            tresor
                .schreib(
                    nanohive_einrichten::KENNUNG.to_owned(),
                    SCHLUESSEL.to_owned(),
                )
                .expect("Tresor");
            std::fs::write(
                nanohive_einrichten::ortsdatei(&verzeichnis.0),
                socket.display().to_string(),
            )
            .expect("Ort");
        };
        let mut bereich = Bereich::default();
        let runde = async |bereich: &mut Bereich| {
            let (versucht, liste) = lesen(&kern, &tresor, &verzeichnis.0, bereich.versucht).await;
            bereich.versucht = versucht;
            bereich.nachgelesen(liste.expect("Liste"), None);
        };

        einrichten();
        runde(&mut bereich).await;
        assert!(bereich.eingerichtet());
        assert_eq!(bereich.wartende().len(), 1);
        // Der Bereich ist offen, ein Vorschlag darin auch.
        bereich.offen = true;
        let id = bereich.wartende()[0].id.clone();
        bereich.oeffnen(kern.vorschlag(id).await.expect("Ansicht"));

        crate::nanohive_trennen::trennen(&tresor, &verzeichnis.0).expect("getrennt");
        let vorher = nanohive.anfragen().len();
        runde(&mut bereich).await;
        assert!(!bereich.eingerichtet(), "dann gäbe es den Eintrag noch");
        assert!(bereich.wartende().is_empty());
        assert_eq!(bereich.stoerung(), None);
        assert_eq!(bereich.versucht, None);
        assert!(
            !bereich.offen,
            "statt der Mailliste stünde ein leerer Bereich"
        );
        assert!(bereich.gezeigt.is_none());
        assert_eq!(bereich.meldung, None, "nichts von „wartet nicht mehr“");
        runde(&mut bereich).await;
        assert_eq!(
            nanohive.anfragen().len(),
            vorher,
            "nanohive wird nicht mehr gefragt"
        );

        // Wieder einrichten, wieder ohne Neustart.
        einrichten();
        runde(&mut bereich).await;
        assert!(bereich.eingerichtet());
        assert_eq!(bereich.wartende().len(), 1);
    }

    #[test]
    fn ohne_einrichtung_gibt_es_nichts_zu_zeigen() {
        let mut bereich = Bereich::default();
        assert!(!bereich.eingerichtet());
        assert_eq!(bereich.ablehnung(), None);
        assert_eq!(bereich.stoerung(), None);
    }
}
