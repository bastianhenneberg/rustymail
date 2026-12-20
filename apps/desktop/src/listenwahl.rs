//! Die Gesprächsliste filtern und sortieren (#11664).
//!
//! - **Menü:** Ein Knopf im Kopf der Mittelspalte, darin Filter und
//!   Sortierung. Er ist eingefärbt, solange eines von beiden nicht die
//!   Vorgabe ist.
//! - **Filter:** Steht als Chip mit X unter dem Suchfeld; ein Klick darauf
//!   oder Esc hebt ihn auf. Er gilt, bis ein Ordner gewählt wird.
//! - **Sortierung:** Merkt sich der Kern je Ordner. Weicht sie von „Neueste
//!   zuerst" ab, steht auch sie als Chip da: Wer die Wahl vergessen hat, hält
//!   die Liste sonst für falsch sortiert. Das X setzt diesen Ordner zurück.
//! - **Suche:** Sie geht über alle Ordner und kennt den Filter nicht. Danach
//!   steht die Liste wieder so da wie vorher, mit Filter.
//!
//! Gerechnet wird im Kern (`mail_core::sortierung`).

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{Kern, Listenfilter, Sortierung, ThreadSeite, ThreadZeile};

use crate::blaettern::Blaettern;
use crate::{Postfach, Symbol};

/// So viele Zeilen hat eine Seite; weiter geht es in `blaettern.rs`.
pub(crate) const ZEILEN: u32 = 100;

/// Was über der Liste steht und sich dort mit einem Klick zurücknehmen lässt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chip {
    Filter(Listenfilter),
    Sortierung(Sortierung),
}

#[derive(Default)]
pub(crate) struct Listenwahl {
    pub filter: Listenfilter,
    /// Wie die gezeigte Liste sortiert ist — kommt mit ihr aus dem Kern.
    sortierung: Sortierung,
    /// Zählt jede Wahl. Eine Antwort des Kerns auf eine frühere darf die
    /// neuere nicht überschreiben.
    stand: u32,
    pub aeltere_beim_server: bool,
    pub blaettern: Blaettern,
    /// Das offene Gespräch, wenn die Liste es nicht mehr zeigt: Wer beim
    /// Lesen filtert, liest weiter, und Stern und „Gelesen" in der Leiste
    /// müssen dabei stimmen.
    pub ausserhalb: Option<ThreadZeile>,
}

impl Listenwahl {
    /// Ein anderer Ordner beginnt ohne Filter; seine Sortierung kommt mit
    /// der Liste.
    pub(crate) fn neuer_ordner(&mut self) {
        *self = Self {
            stand: self.stand + 1,
            ..Self::default()
        };
    }

    pub(crate) fn gefiltert(&self) -> bool {
        self.filter != Listenfilter::Alle
    }

    pub(crate) fn vorgabe(&self) -> bool {
        self.chips().is_empty()
    }

    /// Alles, was von „Alle, neueste zuerst" abweicht.
    fn chips(&self) -> Vec<Chip> {
        let filter = self.gefiltert().then_some(Chip::Filter(self.filter));
        let sortierung = (self.sortierung != Sortierung::NeuesteZuerst)
            .then_some(Chip::Sortierung(self.sortierung));
        filter.into_iter().chain(sortierung).collect()
    }

    /// Ordnet zurückgeholte Zeilen ein, bis der Kern die Liste neu liest.
    /// Nach Absender kann das nur er; dort stehen sie so lange am Ende.
    pub(crate) fn einordnen(&self, zeilen: &mut [ThreadZeile]) {
        match self.sortierung {
            Sortierung::NeuesteZuerst => {
                zeilen.sort_by_key(|zeile| std::cmp::Reverse(zeile.letzte_nachricht_am));
            }
            Sortierung::AeltesteZuerst => zeilen.sort_by_key(|zeile| zeile.letzte_nachricht_am),
            Sortierung::Absender => {}
        }
    }
}

/// Welche Liste gelesen werden soll, festgehalten im Augenblick der Frage.
#[derive(Clone)]
pub(crate) struct Listenanfrage {
    ordner_id: String,
    entwuerfe: bool,
    filter: Listenfilter,
    behalten: Option<String>,
    /// So viele Zeilen wie schon dastehen: Sonst spränge die Liste bei jedem
    /// Abgleich auf die erste Seite zurück.
    pub anzahl: u32,
    stand: u32,
}

pub(crate) struct Liste {
    pub seite: ThreadSeite,
    sortierung: Sortierung,
}

impl Listenanfrage {
    /// Die Seite nach `marke`.
    pub(crate) async fn seite(
        self,
        kern: &Kern,
        marke: String,
    ) -> mail_core::Ergebnis<ThreadSeite> {
        kern.gespraechsliste(
            self.ordner_id,
            self.filter,
            Some(marke),
            ZEILEN,
            self.behalten,
        )
        .await
    }

    /// Im Ordner „Entwürfe" eine Zeile je Entwurf statt je Gespräch, samt
    /// denen, die nur auf diesem Gerät liegen.
    pub(crate) async fn lesen(self, kern: &Kern) -> mail_core::Ergebnis<Liste> {
        if self.entwuerfe {
            return Ok(Liste {
                seite: ThreadSeite {
                    zeilen: kern.entwuerfe(self.ordner_id).await?,
                    weitere_marke: None,
                    aeltere_beim_server: false,
                },
                sortierung: Sortierung::NeuesteZuerst,
            });
        }
        let sortierung = kern.sortierung(self.ordner_id.clone()).await?;
        let seite = kern
            .gespraechsliste(
                self.ordner_id,
                self.filter,
                None,
                self.anzahl,
                self.behalten,
            )
            .await?;
        Ok(Liste { seite, sortierung })
    }
}

fn filtername(filter: Listenfilter) -> &'static str {
    match filter {
        Listenfilter::Alle => "Alle",
        Listenfilter::Ungelesen => "Ungelesen",
        Listenfilter::Markiert => "Markiert",
        Listenfilter::MitAnhang => "Mit Anhang",
    }
}

fn sortiername(sortierung: Sortierung) -> &'static str {
    match sortierung {
        Sortierung::NeuesteZuerst => "Neueste zuerst",
        Sortierung::AeltesteZuerst => "Älteste zuerst",
        Sortierung::Absender => "Absender A–Z",
    }
}

/// Was dasteht, wenn die Liste leer ist.
pub(crate) fn leer_hinweis(filter: Listenfilter, ordner: &str) -> String {
    match filter {
        Listenfilter::Alle => "Keine Nachrichten in diesem Ordner.".to_owned(),
        Listenfilter::Ungelesen => format!("Keine ungelesenen Mails in {ordner}."),
        Listenfilter::Markiert => format!("Keine markierten Mails in {ordner}."),
        Listenfilter::MitAnhang => format!("Keine Mails mit Anhang in {ordner}."),
    }
}

impl Postfach {
    pub(crate) fn listenanfrage(&self, ordner_id: String) -> Listenanfrage {
        // Nur was schon in der Liste steht: Ein Filter soll nichts zeigen,
        // was ihm nie entsprochen hat.
        let behalten = self
            .gewaehltes_gespraech
            .clone()
            .filter(|offen| self.threads.iter().any(|zeile| zeile.thread_id == *offen));
        Listenanfrage {
            entwuerfe: self.ist_entwuerfe(&ordner_id),
            ordner_id,
            filter: self.listenwahl.filter,
            behalten,
            anzahl: ZEILEN.max(self.threads.len() as u32),
            stand: self.listenwahl.stand,
        }
    }

    /// Seit der Frage wurde weitergeblättert: Die Antwort nähme Zeilen weg,
    /// die schon dastehen.
    pub(crate) fn anfrage_zu_kurz(&self, anfrage: &Listenanfrage) -> bool {
        (anfrage.anzahl as usize) < self.threads.len()
    }

    /// Ob die Antwort darauf noch die ist, die gezeigt werden soll.
    pub(crate) fn anfrage_gilt(&self, anfrage: &Listenanfrage) -> bool {
        self.gewaehlter_ordner.as_deref() == Some(anfrage.ordner_id.as_str())
            && self.listenwahl.stand == anfrage.stand
    }

    pub(crate) fn liste_uebernehmen(&mut self, liste: Liste) {
        let offen = self.gewaehltes_gespraech.as_deref();
        if let Some(zeile) = self
            .threads
            .iter()
            .find(|zeile| Some(zeile.thread_id.as_str()) == offen)
        {
            self.listenwahl.ausserhalb = Some(zeile.clone());
        }
        self.listenwahl.sortierung = liste.sortierung;
        self.listenwahl.aeltere_beim_server = liste.seite.aeltere_beim_server;
        self.listenwahl
            .blaettern
            .liste_da(liste.seite.weitere_marke);
        self.threads = liste.seite.zeilen;
    }

    pub(crate) fn filtern(
        &mut self,
        filter: Listenfilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.listenwahl.filter == filter {
            return;
        }
        self.listenwahl.filter = filter;
        self.wahl_anwenden(None, window, cx);
    }

    fn sortieren(&mut self, sortierung: Sortierung, window: &mut Window, cx: &mut Context<Self>) {
        if self.listenwahl.sortierung != sortierung {
            self.wahl_anwenden(Some(sortierung), window, cx);
        }
    }

    /// Liest die Liste nach einer Wahl neu, von oben.
    fn wahl_anwenden(
        &mut self,
        merken: Option<Sortierung>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(kern), Some(ordner_id)) = (self.kern.clone(), self.gewaehlter_ordner.clone())
        else {
            return;
        };
        self.listenwahl.stand += 1;
        self.listenwahl.blaettern = Blaettern::default();
        let mut anfrage = self.listenanfrage(ordner_id.clone());
        anfrage.behalten = None;
        anfrage.anzahl = ZEILEN;
        let angefragt = anfrage.clone();
        cx.notify();
        self.im_kern(
            window,
            cx,
            async move {
                if let Some(sortierung) = merken {
                    kern.sortierung_setzen(ordner_id, sortierung).await?;
                }
                anfrage.lesen(&kern).await
            },
            move |dies, liste, _window, cx| {
                if !dies.anfrage_gilt(&angefragt) {
                    return;
                }
                match liste {
                    Ok(liste) => {
                        dies.liste_uebernehmen(liste);
                        dies.liste_bildlauf
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(point(px(0.0), px(0.0)));
                    }
                    Err(fehler) => {
                        tracing::warn!(%fehler, "Liste nicht gefiltert oder sortiert");
                        dies.hinweis = Some(fehler.to_string());
                    }
                }
                cx.notify();
            },
        );
    }

    /// Der Knopf im Kopf der Mittelspalte. Entwürfe sind eine eigene, kurze
    /// Liste und haben ihn nicht.
    pub(crate) fn listenmenue(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let ordner = self.gewaehlter_ordner.as_deref()?;
        if self.ist_entwuerfe(ordner) {
            return None;
        }
        let (filter, sortierung) = (self.listenwahl.filter, self.listenwahl.sortierung);
        let symbol = Icon::new(Symbol::ListFilter).when(!self.listenwahl.vorgabe(), |symbol| {
            symbol.text_color(cx.theme().primary)
        });
        let postfach = cx.entity().downgrade();
        Some(
            Button::new("filtern-und-sortieren")
                .ghost()
                .small()
                .icon(symbol)
                .tooltip(format!(
                    "Filtern und sortieren ({})",
                    sortiername(sortierung)
                ))
                .dropdown_menu(move |mut menue, _window, _cx| {
                    menue = menue.item(PopupMenuItem::label("Anzeigen"));
                    for wahl in [
                        Listenfilter::Alle,
                        Listenfilter::Ungelesen,
                        Listenfilter::Markiert,
                        Listenfilter::MitAnhang,
                    ] {
                        let postfach = postfach.clone();
                        menue = menue.item(
                            PopupMenuItem::new(filtername(wahl))
                                .checked(wahl == filter)
                                .on_click(move |_, window, cx| {
                                    postfach
                                        .update(cx, |dies, cx| dies.filtern(wahl, window, cx))
                                        .ok();
                                }),
                        );
                    }
                    menue = menue
                        .separator()
                        .item(PopupMenuItem::label("Sortieren (dieser Ordner)"));
                    for wahl in [
                        Sortierung::NeuesteZuerst,
                        Sortierung::AeltesteZuerst,
                        Sortierung::Absender,
                    ] {
                        let postfach = postfach.clone();
                        menue = menue.item(
                            PopupMenuItem::new(sortiername(wahl))
                                .checked(wahl == sortierung)
                                .on_click(move |_, window, cx| {
                                    postfach
                                        .update(cx, |dies, cx| dies.sortieren(wahl, window, cx))
                                        .ok();
                                }),
                        );
                    }
                    menue
                }),
        )
    }

    /// Unter dem Suchfeld: aktiver Filter und abweichende Sortierung mit X,
    /// und was die Liste nicht wissen kann.
    pub(crate) fn filterleiste(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chips = self.listenwahl.chips();
        if chips.is_empty() {
            return None;
        }
        // Solange geladen wird, steht noch nicht fest, was fehlt.
        let unvollstaendig = self.listenwahl.aeltere_beim_server && !self.laedt;
        let chips = chips.into_iter().map(|chip| {
            let (id, name, hinweis) = match chip {
                Chip::Filter(filter) => (
                    "filter-aufheben",
                    filtername(filter),
                    "Filter aufheben (Esc)",
                ),
                Chip::Sortierung(sortierung) => (
                    "sortierung-zuruecksetzen",
                    sortiername(sortierung),
                    "Wieder neueste zuerst (dieser Ordner)",
                ),
            };
            Button::new(id)
                .primary()
                .xsmall()
                .label(name)
                .child(Icon::new(Symbol::X).xsmall())
                .tooltip(hinweis)
                .on_click(cx.listener(move |dies, _, window, cx| match chip {
                    Chip::Filter(_) => dies.filtern(Listenfilter::Alle, window, cx),
                    Chip::Sortierung(_) => dies.sortieren(Sortierung::NeuesteZuerst, window, cx),
                }))
        });
        let chips = h_flex().flex_wrap().gap_1().children(chips);
        Some(
            v_flex()
                .flex_shrink_0()
                .px_3()
                .py_1p5()
                .gap_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(chips)
                .when(unvollstaendig, |leiste| {
                    leiste.child(self.nachholen_hinweis(cx))
                })
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
    use core::prelude::v1::test;

    #[test]
    fn ein_leerer_filter_sagt_was_fehlt_und_wo() {
        for (filter, soll) in [
            (Listenfilter::Alle, "Keine Nachrichten in diesem Ordner."),
            (
                Listenfilter::Ungelesen,
                "Keine ungelesenen Mails in Posteingang.",
            ),
            (
                Listenfilter::Markiert,
                "Keine markierten Mails in Posteingang.",
            ),
            (
                Listenfilter::MitAnhang,
                "Keine Mails mit Anhang in Posteingang.",
            ),
        ] {
            assert_eq!(leer_hinweis(filter, "Posteingang"), soll);
        }
    }

    #[test]
    fn nur_was_von_der_vorgabe_abweicht_steht_als_chip_da() {
        let chips = |filter, sortierung| {
            Listenwahl {
                filter,
                sortierung,
                ..Default::default()
            }
            .chips()
        };
        assert_eq!(chips(Listenfilter::Alle, Sortierung::NeuesteZuerst), []);
        assert_eq!(
            chips(Listenfilter::Alle, Sortierung::Absender),
            [Chip::Sortierung(Sortierung::Absender)]
        );
        assert_eq!(
            chips(Listenfilter::Markiert, Sortierung::AeltesteZuerst),
            [
                Chip::Filter(Listenfilter::Markiert),
                Chip::Sortierung(Sortierung::AeltesteZuerst)
            ]
        );
    }

    /// Der Filter gilt bis zum nächsten Ordner, und eine Antwort auf die
    /// Frage davor gilt danach nicht mehr.
    #[test]
    fn ein_anderer_ordner_beginnt_ohne_filter() {
        let mut wahl = Listenwahl {
            filter: Listenfilter::Ungelesen,
            sortierung: Sortierung::Absender,
            stand: 4,
            ..Default::default()
        };
        assert!(wahl.gefiltert() && !wahl.vorgabe());
        wahl.neuer_ordner();
        assert!(wahl.vorgabe());
        assert_eq!(wahl.stand, 5);
    }
}
