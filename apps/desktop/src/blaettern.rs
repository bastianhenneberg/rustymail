//! Die Gesprächsliste bis zur ältesten Mail des Ordners (#11666, #11667).
//!
//! - **Auf diesem Gerät:** Kommt das Ende in Sicht, hängt sich die nächste
//!   Seite an, in jeder Sortierung und mit jedem Filter.
//! - **Vom Server:** Ist hier alles gezeigt und der Server hat Älteres, holt
//!   die Liste in „Neueste zuerst" ohne Filter selbst nach. Sonst steht oben
//!   beim Hinweis ein Knopf: Bei „Älteste zuerst" gehört das Nachgeholte an
//!   den Anfang, und ein Filter, der nichts findet, zöge sonst den ganzen
//!   Ordner herunter.
//! - **Bringt ein Nachschub keine Zeile** (alles gehörte zu Gesprächen, die
//!   schon dastehen), geht es erst auf Knopfdruck weiter.

use gpui_kit::component::button::Button;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex};
use gpui_kit::*;
use mail_core::Fehler;

use crate::listenwahl::ZEILEN;
use crate::{Postfach, leise};

/// So viele Zeilen vor dem Ende beginnt das Nachladen.
const VORLAUF: usize = 20;

/// Wie es um den Nachschub vom Server steht.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Nachschub {
    /// Die Liste ist noch nicht gelesen. Was dasteht, gehört zur alten Wahl
    /// und sagt nichts über das Ende der neuen.
    #[default]
    Wartet,
    Bereit,
    Laeuft,
    /// Der letzte brachte keine neue Zeile.
    AufKnopfdruck,
    Offline,
    Fehler(String),
}

#[derive(Default)]
pub(crate) struct Blaettern {
    /// Die Marke für die nächste Seite auf diesem Gerät.
    weitere_marke: Option<String>,
    /// Eine Seite aus dem Bestand ist unterwegs.
    seite_laeuft: bool,
    nachschub: Nachschub,
    /// Es kam schon etwas dazu. Erst dann ist das Ende eine Nachricht wert —
    /// unter drei Mails sagt es nichts.
    geblaettert: bool,
}

/// Was unter der letzten Zeile steht.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Listenende {
    Laedt,
    Knopf,
    Offline,
    Fehler(String),
    Alles,
}

impl Blaettern {
    /// `selbst`: Die Liste darf am Ende von allein nachholen.
    fn ende(&self, selbst: bool, aeltere_beim_server: bool) -> Option<Listenende> {
        if self.weitere_marke.is_some() || !selbst {
            return None;
        }
        match &self.nachschub {
            Nachschub::Wartet => None,
            Nachschub::Laeuft => Some(Listenende::Laedt),
            _ if !aeltere_beim_server => self.geblaettert.then_some(Listenende::Alles),
            Nachschub::Bereit => Some(Listenende::Laedt),
            Nachschub::AufKnopfdruck => Some(Listenende::Knopf),
            Nachschub::Offline => Some(Listenende::Offline),
            Nachschub::Fehler(grund) => Some(Listenende::Fehler(grund.clone())),
        }
    }

    /// Die Liste ist gelesen.
    pub(crate) fn liste_da(&mut self, weitere_marke: Option<String>) {
        self.weitere_marke = weitere_marke;
        if self.nachschub == Nachschub::Wartet {
            self.nachschub = Nachschub::Bereit;
        }
    }

    /// Ein Abgleich ist gelungen, der Server also wieder da.
    pub(crate) fn wieder_erreichbar(&mut self) {
        if self.nachschub == Nachschub::Offline {
            self.nachschub = Nachschub::Bereit;
        }
    }
}

const OFFLINE: &str = "Offline. Ältere Mails liegen auf dem Server.";

impl Postfach {
    fn listenende(&self) -> Option<Listenende> {
        if self.laedt || self.gewaehlter_ordner.is_none() {
            return None;
        }
        self.listenwahl.blaettern.ende(
            self.listenwahl.vorgabe(),
            self.listenwahl.aeltere_beim_server,
        )
    }

    /// Die Zeilen der Liste samt der am Ende.
    pub(crate) fn listenlaenge(&self) -> usize {
        self.threads.len() + usize::from(self.listenende().is_some())
    }

    /// Die Liste hat die Zeilen bis `bis` gezeichnet. Kommt das Ende in
    /// Sicht, geht es weiter.
    pub(crate) fn ende_in_sicht(
        &mut self,
        bis: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.laedt || bis + VORLAUF < self.threads.len() {
            return;
        }
        let blaettern = &self.listenwahl.blaettern;
        let lokal = blaettern.weitere_marke.is_some() && !blaettern.seite_laeuft;
        let vom_server = blaettern.nachschub == Nachschub::Bereit
            && self.listenende() == Some(Listenende::Laedt);
        if !lokal && !vom_server {
            return;
        }
        // Nicht mitten im Zeichnen.
        cx.defer_in(window, move |dies, window, cx| {
            if lokal {
                dies.naechste_seite(window, cx);
            } else {
                dies.aeltere_holen(window, cx);
            }
        });
    }

    fn naechste_seite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(kern), Some(ordner_id)) = (self.kern.clone(), self.gewaehlter_ordner.clone())
        else {
            return;
        };
        if self.listenwahl.blaettern.seite_laeuft {
            return;
        }
        let Some(marke) = self.listenwahl.blaettern.weitere_marke.clone() else {
            return;
        };
        self.listenwahl.blaettern.seite_laeuft = true;
        let angefragt = self.listenanfrage(ordner_id);
        let anfrage = angefragt.clone();
        let ab = marke.clone();
        self.im_kern(
            window,
            cx,
            async move { anfrage.seite(&kern, ab).await },
            move |dies, seite, _window, cx| {
                // Gehört sie noch zu dieser Liste?
                if !dies.anfrage_gilt(&angefragt) {
                    return;
                }
                dies.listenwahl.blaettern.seite_laeuft = false;
                // Inzwischen neu gelesen, und sie endet woanders: Angehängt
                // fehlten dazwischen Zeilen. Das Zeichnen fragt noch einmal.
                if dies.listenwahl.blaettern.weitere_marke.as_ref() != Some(&marke) {
                    cx.notify();
                    return;
                }
                match seite {
                    Ok(seite) => {
                        let neue = seite.zeilen.into_iter().filter(|neu| {
                            !dies.threads.iter().any(|da| da.thread_id == neu.thread_id)
                        });
                        let neue: Vec<_> = neue.collect();
                        dies.threads.extend(neue);
                        dies.listenwahl.blaettern.weitere_marke = seite.weitere_marke;
                        dies.listenwahl.blaettern.geblaettert = true;
                        tracing::info!(anzahl = dies.threads.len(), "Gesprächsliste geblättert");
                    }
                    Err(fehler) => {
                        tracing::warn!(%fehler, "Nächste Seite nicht gelesen");
                        dies.listenwahl.blaettern.weitere_marke = None;
                        dies.hinweis = Some(fehler.to_string());
                    }
                }
                cx.notify();
            },
        );
    }

    /// Die nächsten älteren Mails vom Server, danach die Liste neu: Eine alte
    /// Mail kann auch zu einem Gespräch gehören, das schon dasteht.
    fn aeltere_holen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(kern), Some(ordner_id)) = (self.kern.clone(), self.gewaehlter_ordner.clone())
        else {
            return;
        };
        if self.listenwahl.blaettern.nachschub == Nachschub::Laeuft {
            return;
        }
        self.listenwahl.blaettern.nachschub = Nachschub::Laeuft;
        cx.notify();
        let angefragt = self.listenanfrage(ordner_id.clone());
        self.im_kern(
            window,
            cx,
            async move { kern.aeltere_nachholen(ordner_id).await },
            move |dies, ergebnis, window, cx| {
                if !dies.anfrage_gilt(&angefragt) {
                    return;
                }
                match ergebnis {
                    Ok(_) => dies.nach_dem_holen(window, cx),
                    Err(fehler) => {
                        tracing::warn!(%fehler, "Ältere Mails nicht geholt");
                        dies.listenwahl.blaettern.nachschub = match fehler {
                            Fehler::NichtErreichbar { .. } => Nachschub::Offline,
                            andere => Nachschub::Fehler(andere.to_string()),
                        };
                        cx.notify();
                    }
                }
            },
        );
    }

    fn nach_dem_holen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(kern), Some(ordner_id)) = (self.kern.clone(), self.gewaehlter_ordner.clone())
        else {
            return;
        };
        let mut anfrage = self.listenanfrage(ordner_id);
        anfrage.anzahl += ZEILEN;
        let angefragt = anfrage.clone();
        self.im_kern(
            window,
            cx,
            async move { anfrage.lesen(&kern).await },
            move |dies, liste, window, cx| {
                if !dies.anfrage_gilt(&angefragt) {
                    return;
                }
                dies.listenwahl.blaettern.nachschub = Nachschub::Bereit;
                match liste {
                    Ok(liste) => {
                        let vorher = dies.threads.len();
                        dies.oben_einfuegen_ohne_wegrutschen(&liste.seite.zeilen);
                        dies.liste_uebernehmen(liste);
                        dies.listenwahl.blaettern.geblaettert = true;
                        if dies.threads.len() <= vorher {
                            dies.listenwahl.blaettern.nachschub = Nachschub::AufKnopfdruck;
                        }
                        // Auch Ungelesenes kann dabei sein.
                        dies.ordner_auffrischen(window, cx);
                    }
                    Err(fehler) => {
                        dies.listenwahl.blaettern.nachschub = Nachschub::Fehler(fehler.to_string());
                    }
                }
                cx.notify();
            },
        );
    }

    /// Die Zeile unter der letzten, so hoch wie alle anderen.
    pub(crate) fn endzeile(&self, hoehe: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let zeile = h_flex()
            .id("listenende")
            .w_full()
            .h(hoehe)
            .px_4()
            .gap_2()
            .items_center()
            .justify_center();
        match self.listenende() {
            Some(Listenende::Laedt) => zeile
                .child(Spinner::new().small())
                .child(leise("Ältere Mails werden geholt …", cx)),
            Some(Listenende::Knopf) => zeile.child(self.holen_knopf("Ältere vom Server holen", cx)),
            Some(Listenende::Offline) => zeile
                .child(leise(OFFLINE, cx))
                .child(self.holen_knopf("Erneut versuchen", cx)),
            Some(Listenende::Fehler(grund)) => zeile
                .child(fehlertext(&grund, cx))
                .child(self.holen_knopf("Erneut versuchen", cx)),
            Some(Listenende::Alles) => {
                zeile.child(leise("Keine älteren Mails in diesem Ordner.", cx))
            }
            None => zeile,
        }
    }

    fn holen_knopf(&self, text: &'static str, cx: &mut Context<Self>) -> Button {
        let laeuft = self.listenwahl.blaettern.nachschub == Nachschub::Laeuft;
        Button::new("aeltere-holen")
            .outline()
            .xsmall()
            .flex_shrink_0()
            .label(text)
            .loading(laeuft)
            .disabled(laeuft)
            .on_click(cx.listener(|dies, _, window, cx| dies.aeltere_holen(window, cx)))
    }

    /// Unter den Chips, wenn die Liste nicht von selbst nachholt.
    pub(crate) fn nachholen_hinweis(&self, cx: &mut Context<Self>) -> AnyElement {
        let (text, beschriftung) = match &self.listenwahl.blaettern.nachschub {
            Nachschub::Laeuft => (None, "Ältere werden geholt …"),
            Nachschub::Offline => (Some(leise(OFFLINE, cx).id("offline")), "Erneut versuchen"),
            Nachschub::Fehler(grund) => (Some(fehlertext(grund, cx)), "Erneut versuchen"),
            Nachschub::Wartet | Nachschub::Bereit | Nachschub::AufKnopfdruck => (
                Some(leise("Nur Mails auf diesem Gerät.", cx).id("nur-hier")),
                "Ältere vom Server holen",
            ),
        };
        h_flex()
            .flex_wrap()
            .gap_2()
            .items_center()
            .children(text)
            .child(self.holen_knopf(beschriftung, cx))
            .into_any_element()
    }
}

/// Was schiefging, in einer Zeile; ganz steht es im Hinweis unter dem Zeiger.
fn fehlertext(grund: &str, cx: &App) -> Stateful<Div> {
    let text: SharedString = format!("Nicht geholt: {grund}").into();
    div()
        .id("nachholen-fehler")
        .min_w_0()
        .truncate()
        .text_xs()
        .text_color(cx.theme().danger)
        .child(text.clone())
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
    use core::prelude::v1::test;

    fn mit(nachschub: Nachschub) -> Blaettern {
        Blaettern {
            nachschub,
            ..Default::default()
        }
    }

    #[test]
    fn erst_der_bestand_dann_der_server() {
        let mut blaettern = mit(Nachschub::Bereit);
        blaettern.weitere_marke = Some("m".into());
        assert_eq!(blaettern.ende(true, true), None);
        blaettern.weitere_marke = None;
        assert_eq!(blaettern.ende(true, true), Some(Listenende::Laedt));
    }

    /// Sonst holte das Ende der alten, gefilterten Liste sofort nach.
    #[test]
    fn vor_der_ersten_liste_geht_nichts_los() {
        let mut blaettern = Blaettern::default();
        assert_eq!(blaettern.ende(true, true), None);
        blaettern.liste_da(None);
        assert_eq!(blaettern.ende(true, true), Some(Listenende::Laedt));
    }

    /// Mit Filter oder anderer Sortierung holt die Liste nie selbst.
    #[test]
    fn ohne_vorgabe_steht_am_ende_nichts() {
        for nachschub in [Nachschub::Bereit, Nachschub::Laeuft, Nachschub::Offline] {
            assert_eq!(mit(nachschub).ende(false, true), None);
        }
    }

    #[test]
    fn das_ende_wird_nur_nach_dem_blaettern_genannt() {
        let mut blaettern = mit(Nachschub::Bereit);
        assert_eq!(blaettern.ende(true, false), None);
        blaettern.geblaettert = true;
        assert_eq!(blaettern.ende(true, false), Some(Listenende::Alles));
    }

    #[test]
    fn nach_einem_fehler_wird_nicht_von_selbst_wiederholt() {
        let mut offline = mit(Nachschub::Offline);
        assert_eq!(offline.ende(true, true), Some(Listenende::Offline));
        offline.wieder_erreichbar();
        assert_eq!(offline.ende(true, true), Some(Listenende::Laedt));

        let mut kaputt = mit(Nachschub::Fehler("voll".into()));
        kaputt.wieder_erreichbar();
        assert_eq!(
            kaputt.ende(true, true),
            Some(Listenende::Fehler("voll".into()))
        );
        assert_eq!(
            mit(Nachschub::AufKnopfdruck).ende(true, true),
            Some(Listenende::Knopf)
        );
    }
}
