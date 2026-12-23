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
use mail_core::{Core, ListFilter, SortOrder, ThreadPage, ThreadSummary};

use crate::blaettern::Blaettern;
use crate::{Postfach, Symbol};

/// So viele Zeilen hat eine Seite; weiter geht es in `blaettern.rs`.
pub(crate) const ZEILEN: u32 = 100;

/// Was über der Liste steht und sich dort mit einem Klick zurücknehmen lässt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chip {
    Filter(ListFilter),
    Sortierung(SortOrder),
}

#[derive(Default)]
pub(crate) struct Listenwahl {
    pub filter: ListFilter,
    /// Wie die gezeigte Liste sortiert ist — kommt mit ihr aus dem Kern.
    sortierung: SortOrder,
    /// Zählt jede Wahl. Eine Antwort des Kerns auf eine frühere darf die
    /// neuere nicht überschreiben.
    stand: u32,
    pub aeltere_beim_server: bool,
    pub blaettern: Blaettern,
    /// Das offene Gespräch, wenn die Liste es nicht mehr zeigt: Wer beim
    /// Lesen filtert, liest weiter, und Stern und „Gelesen" in der Leiste
    /// müssen dabei stimmen.
    pub ausserhalb: Option<ThreadSummary>,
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
        self.filter != ListFilter::All
    }

    pub(crate) fn vorgabe(&self) -> bool {
        self.chips().is_empty()
    }

    /// Alles, was von „Alle, neueste zuerst" abweicht.
    fn chips(&self) -> Vec<Chip> {
        let filter = self.gefiltert().then_some(Chip::Filter(self.filter));
        let sortierung = (self.sortierung != SortOrder::NewestFirst)
            .then_some(Chip::Sortierung(self.sortierung));
        filter.into_iter().chain(sortierung).collect()
    }

    /// Ordnet zurückgeholte Zeilen ein, bis der Kern die Liste neu liest.
    /// Nach Absender kann das nur er; dort stehen sie so lange am Ende.
    pub(crate) fn einordnen(&self, zeilen: &mut [ThreadSummary]) {
        match self.sortierung {
            SortOrder::NewestFirst => {
                zeilen.sort_by_key(|zeile| std::cmp::Reverse(zeile.last_message_at));
            }
            SortOrder::OldestFirst => zeilen.sort_by_key(|zeile| zeile.last_message_at),
            SortOrder::Sender => {}
        }
    }
}

/// Welche Liste gelesen werden soll, festgehalten im Augenblick der Frage.
#[derive(Clone)]
pub(crate) struct Listenanfrage {
    ordner_id: String,
    entwuerfe: bool,
    filter: ListFilter,
    behalten: Option<String>,
    /// So viele Zeilen wie schon dastehen: Sonst spränge die Liste bei jedem
    /// Abgleich auf die erste Seite zurück.
    pub anzahl: u32,
    stand: u32,
}

pub(crate) struct Liste {
    pub seite: ThreadPage,
    sortierung: SortOrder,
}

impl Listenanfrage {
    /// Die Seite nach `marke`.
    pub(crate) async fn seite(self, kern: &Core, marke: String) -> mail_core::Result<ThreadPage> {
        kern.thread_list(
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
    pub(crate) async fn lesen(self, kern: &Core) -> mail_core::Result<Liste> {
        if self.entwuerfe {
            return Ok(Liste {
                seite: ThreadPage {
                    rows: kern.drafts(self.ordner_id).await?,
                    next_cursor: None,
                    older_at_server: false,
                },
                sortierung: SortOrder::NewestFirst,
            });
        }
        let sortierung = kern.sort_order(self.ordner_id.clone()).await?;
        let seite = kern
            .thread_list(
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

fn filtername(filter: ListFilter) -> &'static str {
    match filter {
        ListFilter::All => "Alle",
        ListFilter::Unread => "Ungelesen",
        ListFilter::Flagged => "Markiert",
        ListFilter::WithAttachment => "Mit Anhang",
    }
}

fn sortiername(sortierung: SortOrder) -> &'static str {
    match sortierung {
        SortOrder::NewestFirst => "Neueste zuerst",
        SortOrder::OldestFirst => "Älteste zuerst",
        SortOrder::Sender => "Absender A–Z",
    }
}

/// Was dasteht, wenn die Liste leer ist.
pub(crate) fn leer_hinweis(filter: ListFilter, ordner: &str) -> String {
    match filter {
        ListFilter::All => "Keine Nachrichten in diesem Ordner.".to_owned(),
        ListFilter::Unread => format!("Keine ungelesenen Mails in {ordner}."),
        ListFilter::Flagged => format!("Keine markierten Mails in {ordner}."),
        ListFilter::WithAttachment => format!("Keine Mails mit Anhang in {ordner}."),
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
        self.listenwahl.aeltere_beim_server = liste.seite.older_at_server;
        self.listenwahl.blaettern.liste_da(liste.seite.next_cursor);
        self.threads = liste.seite.rows;
    }

    pub(crate) fn filtern(
        &mut self,
        filter: ListFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.listenwahl.filter == filter {
            return;
        }
        self.listenwahl.filter = filter;
        self.wahl_anwenden(None, window, cx);
    }

    fn sortieren(&mut self, sortierung: SortOrder, window: &mut Window, cx: &mut Context<Self>) {
        if self.listenwahl.sortierung != sortierung {
            self.wahl_anwenden(Some(sortierung), window, cx);
        }
    }

    /// Liest die Liste nach einer Wahl neu, von oben.
    fn wahl_anwenden(
        &mut self,
        merken: Option<SortOrder>,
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
                    kern.set_sort_order(ordner_id, sortierung).await?;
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
                        ListFilter::All,
                        ListFilter::Unread,
                        ListFilter::Flagged,
                        ListFilter::WithAttachment,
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
                        SortOrder::NewestFirst,
                        SortOrder::OldestFirst,
                        SortOrder::Sender,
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
                    Chip::Filter(_) => dies.filtern(ListFilter::All, window, cx),
                    Chip::Sortierung(_) => dies.sortieren(SortOrder::NewestFirst, window, cx),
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
            (ListFilter::All, "Keine Nachrichten in diesem Ordner."),
            (
                ListFilter::Unread,
                "Keine ungelesenen Mails in Posteingang.",
            ),
            (
                ListFilter::Flagged,
                "Keine markierten Mails in Posteingang.",
            ),
            (
                ListFilter::WithAttachment,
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
        assert_eq!(chips(ListFilter::All, SortOrder::NewestFirst), []);
        assert_eq!(
            chips(ListFilter::All, SortOrder::Sender),
            [Chip::Sortierung(SortOrder::Sender)]
        );
        assert_eq!(
            chips(ListFilter::Flagged, SortOrder::OldestFirst),
            [
                Chip::Filter(ListFilter::Flagged),
                Chip::Sortierung(SortOrder::OldestFirst)
            ]
        );
    }

    /// Der Filter gilt bis zum nächsten Ordner, und eine Antwort auf die
    /// Frage davor gilt danach nicht mehr.
    #[test]
    fn ein_anderer_ordner_beginnt_ohne_filter() {
        let mut wahl = Listenwahl {
            filter: ListFilter::Unread,
            sortierung: SortOrder::Sender,
            stand: 4,
            ..Default::default()
        };
        assert!(wahl.gefiltert() && !wahl.vorgabe());
        wahl.neuer_ordner();
        assert!(wahl.vorgabe());
        assert_eq!(wahl.stand, 5);
    }
}
