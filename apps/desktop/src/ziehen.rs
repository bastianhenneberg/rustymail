//! Ziehen und Schlummern in der Gesprächsliste.
//!
//! - **Auswahl:** Strg-Klick nimmt ein Gespräch dazu oder heraus,
//!   Umschalt-Klick wählt den Bereich ab dem zuletzt geklickten. Ein
//!   gewöhnlicher Klick öffnet wie bisher und hebt die Auswahl auf.
//! - **Ziehen:** Eine Zeile — oder die ganze Auswahl, wenn die Zeile dazu
//!   gehört — lässt sich auf einen Ordner der Seitenleiste ziehen. Der Ordner
//!   leuchtet, solange etwas über ihm schwebt.
//! - **Rückgängig:** Nach dem Ablegen steht unter der Liste „Verschoben nach
//!   … · Rückgängig"; Strg+Z tut dasselbe. Die Zeilen kommen sofort zurück,
//!   der Kern holt die Nachrichten beim Server zurück.
//! - **Schlummern:** Ein Menü mit festen Zeiten und einem Kalender. Die
//!   Zeiten rechnet die Oberfläche in der Ortszeit des Rechners aus, mit
//!   Sommer- und Winterzeit; der Kern bekommt nur den Zeitpunkt.

use std::time::Duration;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Weekday};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{OrdnerAnsicht, Ordnerrolle, ThreadZeile, Verschiebung};

use crate::rechtsklick::Ziel;
use crate::{Postfach, Symbol};

/// So lange steht „Rückgängig" unter der Liste.
const RUECKGAENGIG_SICHTBAR: Duration = Duration::from_secs(15);

/// Ein anderer Ordner desselben Kontos (`<Konto>/<Pfad>`).
pub(crate) fn darf_ablegen(von: &str, nach: &str) -> bool {
    let konto = |id: &str| id.split_once('/').map(|(konto, _)| konto.to_owned());
    von != nach && konto(von) == konto(nach)
}

/// Was beim Ziehen mitfliegt.
#[derive(Clone, Debug)]
pub(crate) struct Gezogen {
    pub ordner_id: String,
    pub thread_ids: Vec<String>,
    pub beschriftung: SharedString,
}

impl Gezogen {
    fn ziel(&self) -> Ziel {
        Ziel {
            ordner_id: self.ordner_id.clone(),
            thread_ids: self.thread_ids.clone(),
        }
    }
}

/// Das Bild am Mauszeiger während des Ziehens.
pub(crate) struct Ziehbild {
    beschriftung: SharedString,
    /// Wo in der Zeile gegriffen wurde. GPUI setzt das Bild so, dass dieser
    /// Punkt unter dem Zeiger bleibt — ohne Ausgleich hinge es links aus der
    /// Liste heraus.
    griff: Point<Pixels>,
}

impl Ziehbild {
    pub(crate) fn von(gezogen: &Gezogen, griff: Point<Pixels>) -> Self {
        Self {
            beschriftung: gezogen.beschriftung.clone(),
            griff,
        }
    }
}

impl Render for Ziehbild {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .pl(self.griff.x + px(14.0))
            .pt(self.griff.y + px(10.0))
            .child(
                h_flex()
                    .gap_1p5()
                    .px_3()
                    .py_1p5()
                    .max_w(px(320.0))
                    .rounded_md()
                    .shadow_md()
                    .bg(theme.primary)
                    .text_color(theme.primary_foreground)
                    .text_sm()
                    .child(Icon::new(Symbol::Mail).small())
                    .child(div().truncate().child(self.beschriftung.clone())),
            )
    }
}

/// Der letzte Umzug, solange er sich zurücknehmen lässt.
pub(crate) struct Zuletzt {
    /// Kommt mit der Antwort des Kerns; bis dahin ist „Rückgängig" aus.
    quittung: Option<Verschiebung>,
    /// Die Zeilen, wie sie vorher dastanden — sie kommen beim Zurücknehmen
    /// sofort wieder, nicht erst nach dem Abgleich.
    zeilen: Vec<ThreadZeile>,
    text: String,
}

#[derive(Default)]
pub(crate) struct Ziehen {
    /// Ausgewählte Gespräche (Thread-Kennungen) des gezeigten Ordners.
    pub(crate) auswahl: Vec<String>,
    /// Wo ein Umschalt-Klick den Bereich beginnt.
    anker: Option<String>,
    zuletzt: Option<Zuletzt>,
    zuletzt_stand: u64,
    _ausblenden: Option<Task<()>>,
    /// Der Monat, den der Kalender für „Datum wählen…" zeigt (sein Erster),
    /// solange er offen ist.
    kalender: Option<NaiveDate>,
    kalender_tag: Option<NaiveDate>,
    /// Wofür der Kalender schlummert; `None`: Auswahl oder offenes Gespräch.
    kalender_ziel: Option<Ziel>,
}

impl Postfach {
    /// Ein Klick auf eine Zeile der Gesprächsliste.
    pub(crate) fn zeile_geklickt(
        &mut self,
        stelle: usize,
        ereignis: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self
            .threads
            .get(stelle)
            .map(|zeile| zeile.thread_id.clone())
        else {
            return;
        };
        let tasten = ereignis.modifiers();

        if tasten.control || tasten.platform {
            let auswahl = &mut self.ablage.auswahl;
            // Die erste Strg-Wahl nimmt das offene Gespräch mit: Wer eines
            // liest und ein zweites dazunimmt, meint beide.
            if auswahl.is_empty()
                && let Some(offen) = &self.gewaehltes_gespraech
                && *offen != id
                && self.threads.iter().any(|zeile| zeile.thread_id == *offen)
            {
                auswahl.push(offen.clone());
            }
            if let Some(stelle) = auswahl.iter().position(|wahl| *wahl == id) {
                auswahl.remove(stelle);
            } else {
                auswahl.push(id.clone());
            }
            self.ablage.anker = Some(id);
            cx.notify();
            return;
        }

        if tasten.shift {
            let anker = self
                .ablage
                .anker
                .clone()
                .or_else(|| self.gewaehltes_gespraech.clone())
                .and_then(|anker| self.threads.iter().position(|z| z.thread_id == anker))
                .unwrap_or(stelle);
            let (von, bis) = (anker.min(stelle), anker.max(stelle));
            self.ablage.auswahl = self.threads[von..=bis]
                .iter()
                .map(|zeile| zeile.thread_id.clone())
                .collect();
            cx.notify();
            return;
        }

        self.ablage.auswahl.clear();
        self.ablage.anker = Some(id.clone());
        self.gespraech_waehlen(id, window, cx);
    }

    pub(crate) fn ist_ausgewaehlt(&self, thread_id: &str) -> bool {
        self.ablage.auswahl.iter().any(|wahl| wahl == thread_id)
    }

    /// Die Auswahl, soweit sie im gezeigten Ordner steht, in Listenreihenfolge.
    pub(crate) fn auswahl_in_liste(&self) -> Vec<String> {
        self.threads
            .iter()
            .filter(|zeile| self.ist_ausgewaehlt(&zeile.thread_id))
            .map(|zeile| zeile.thread_id.clone())
            .collect()
    }

    /// Was eine Zeile beim Ziehen mitnimmt: die Auswahl, wenn sie dazu
    /// gehört, sonst nur sich selbst — dieselbe Wahl wie beim Rechtsklick.
    pub(crate) fn gezogen_fuer(&self, stelle: usize) -> Option<Gezogen> {
        let Ziel {
            ordner_id,
            thread_ids,
        } = self.ziel_zeile(stelle)?;
        let zeile = self.threads.get(stelle)?;
        let beschriftung = match thread_ids.len() {
            1 => zeile.betreff.clone(),
            n => format!("{n} Gespräche"),
        };
        Some(Gezogen {
            ordner_id,
            thread_ids,
            beschriftung: beschriftung.into(),
        })
    }

    /// Macht eine Ordnerzeile der Seitenleiste zum Ablageort. Nicht für den
    /// Ordner, aus dem gezogen wird, nicht für die eines anderen Kontos
    /// (dorthin verschiebt der Kern nichts) und nicht für „Schlummern": Dorthin
    /// gehört eine Zeit, und die gibt das Schlummern-Menü.
    pub(crate) fn ablageort(
        &self,
        zeile: Stateful<Div>,
        ordner: &OrdnerAnsicht,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if ordner.rolle == Ordnerrolle::Schlummern {
            return zeile;
        }
        let theme = cx.theme();
        let (leuchten, rand) = (theme.primary.opacity(0.18), theme.list_active_border);
        let ziel = ordner.id.clone();
        let name = crate::ordner_anzeigename(ordner);
        let pruefen = ordner.id.clone();
        zeile
            .can_drop(move |wert, _window, _cx| {
                wert.downcast_ref::<Gezogen>()
                    .is_some_and(|gezogen| darf_ablegen(&gezogen.ordner_id, &pruefen))
            })
            .drag_over::<Gezogen>(move |stil, _, _, _| {
                stil.bg(leuchten).border_1().border_color(rand)
            })
            .on_drop(cx.listener(move |dies, gezogen: &Gezogen, window, cx| {
                dies.ablegen(gezogen.ziel(), ziel.clone(), name.clone(), window, cx)
            }))
    }

    /// Nimmt die Zeilen sofort aus der Liste und gibt sie zurück.
    fn zeilen_herausnehmen(&mut self, ordner_id: &str, thread_ids: &[String]) -> Vec<ThreadZeile> {
        let mut heraus = Vec::new();
        if self.gewaehlter_ordner.as_deref() == Some(ordner_id) {
            let (weg, bleiben): (Vec<_>, Vec<_>) = std::mem::take(&mut self.threads)
                .into_iter()
                .partition(|zeile| thread_ids.contains(&zeile.thread_id));
            self.threads = bleiben;
            heraus = weg;
        }
        if self
            .gewaehltes_gespraech
            .as_ref()
            .is_some_and(|offen| thread_ids.contains(offen))
        {
            self.gewaehltes_gespraech = None;
            self.gespraech_ordner = None;
            self.nachrichten.clear();
        }
        self.ablage
            .auswahl
            .retain(|wahl| !thread_ids.contains(wahl));
        heraus
    }

    /// Gespräche in einen Ordner verschieben — abgelegt nach dem Ziehen oder
    /// über das Kontextmenü.
    pub(crate) fn ablegen(
        &mut self,
        gezogen: Ziel,
        nach: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let anzahl = gezogen.thread_ids.len();
        let zeilen = self.zeilen_herausnehmen(&gezogen.ordner_id, &gezogen.thread_ids);
        let text = match anzahl {
            1 => format!("Verschoben nach „{name}“"),
            n => format!("{n} verschoben nach „{name}“"),
        };
        self.hinweis = None;
        let stand = self.zuletzt_beginnen(zeilen, text);
        cx.notify();

        let Ziel {
            ordner_id,
            thread_ids,
        } = gezogen;
        self.im_kern(
            window,
            cx,
            async move {
                kern.gespraeche_verschieben(ordner_id, thread_ids, nach)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            move |dies, ergebnis, window, cx| dies.zuletzt_quittiert(stand, ergebnis, window, cx),
        );
    }

    /// Gespräche ins Archiv oder in den Papierkorb — mit Rückgängig. Den
    /// Ordner sucht der Kern (`gespraeche_wegraeumen`): erst über die Rolle,
    /// die der Server nennt, dann über den Namen.
    ///
    /// Ist das offene Gespräch nicht dabei, bleibt es offen.
    pub(crate) fn wegraeumen(
        &mut self,
        ziel: Ordnerrolle,
        gespraeche: Ziel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let Ziel {
            ordner_id,
            thread_ids,
        } = gespraeche;

        // Sofort aus Liste und Suchtreffern und zurück zur Übersicht: Ein
        // Gespräch, das nach dem Archivieren noch offen steht, wirkt wie ein
        // nicht angekommener Klick.
        if let Some(ergebnis) = self.suchergebnis.as_mut() {
            ergebnis.treffer.retain(|treffer| {
                !(treffer.ordner_id == ordner_id && thread_ids.contains(&treffer.zeile.thread_id))
            });
        }
        let zeilen = self.zeilen_herausnehmen(&ordner_id, &thread_ids);
        let text = match (ziel.clone(), thread_ids.len()) {
            (Ordnerrolle::Archiv, 1) => "Archiviert".to_owned(),
            (Ordnerrolle::Archiv, n) => format!("{n} archiviert"),
            (_, 1) => "In den Papierkorb gelegt".to_owned(),
            (_, n) => format!("{n} in den Papierkorb gelegt"),
        };
        self.hinweis = None;
        let stand = self.zuletzt_beginnen(zeilen, text);
        cx.notify();

        self.im_kern(
            window,
            cx,
            async move {
                kern.gespraeche_wegraeumen(ordner_id, thread_ids, ziel)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            move |dies, ergebnis, window, cx| dies.zuletzt_quittiert(stand, ergebnis, window, cx),
        );
    }

    /// Schlummert `ziel` — ohne Ziel die Auswahl oder, ohne Auswahl, das
    /// offene Gespräch.
    pub(crate) fn schlummern_bis(
        &mut self,
        bis: i64,
        wann: String,
        ziel: Option<Ziel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let auswahl = self.auswahl_in_liste();
        let (ordner_id, thread_ids) = if let Some(ziel) = ziel {
            (ziel.ordner_id, ziel.thread_ids)
        } else if !auswahl.is_empty() {
            match self.gewaehlter_ordner.clone() {
                Some(ordner) => (ordner, auswahl),
                None => return,
            }
        } else {
            match self.gespraech_bezug() {
                Some((_, ordner, thread)) => (ordner, vec![thread]),
                None => {
                    self.hinweis = Some("Erst ein Gespräch wählen.".to_owned());
                    cx.notify();
                    return;
                }
            }
        };
        self.ablage.kalender = None;
        self.ablage.kalender_ziel = None;

        let zeilen = self.zeilen_herausnehmen(&ordner_id, &thread_ids);
        let text = match thread_ids.len() {
            1 => format!("Schlummert bis {wann}"),
            n => format!("{n} schlummern bis {wann}"),
        };
        self.hinweis = None;
        let stand = self.zuletzt_beginnen(zeilen, text);
        cx.notify();

        self.im_kern(
            window,
            cx,
            async move {
                kern.schlummern(ordner_id, thread_ids, bis)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            move |dies, ergebnis, window, cx| dies.zuletzt_quittiert(stand, ergebnis, window, cx),
        );
    }

    fn zuletzt_beginnen(&mut self, zeilen: Vec<ThreadZeile>, text: String) -> u64 {
        self.ablage.zuletzt_stand += 1;
        self.ablage.zuletzt = Some(Zuletzt {
            quittung: None,
            zeilen,
            text,
        });
        self.ablage._ausblenden = None;
        self.ablage.zuletzt_stand
    }

    /// Die Antwort des Kerns auf Verschieben oder Schlummern.
    fn zuletzt_quittiert(
        &mut self,
        stand: u64,
        ergebnis: Result<Verschiebung, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let aktuell = self.ablage.zuletzt_stand == stand;
        match ergebnis {
            Ok(quittung) => {
                if !aktuell {
                    return;
                }
                if let Some(zuletzt) = self.ablage.zuletzt.as_mut() {
                    if quittung.ohne_kennung > 0 {
                        zuletzt.text.push_str(&format!(
                            " ({} ohne Message-ID lassen sich nicht zurückholen)",
                            quittung.ohne_kennung
                        ));
                    }
                    zuletzt.quittung = Some(quittung);
                }
                // Die Zahlen in der Seitenleiste: Ungelesenes ist umgezogen.
                self.ordner_auffrischen(window, cx);
                let uhr = cx.background_executor().timer(RUECKGAENGIG_SICHTBAR);
                self.ablage._ausblenden = Some(cx.spawn_in(window, async move |dies, cx| {
                    uhr.await;
                    dies.update(cx, |dies, cx| {
                        if dies.ablage.zuletzt_stand == stand {
                            dies.ablage.zuletzt = None;
                            cx.notify();
                        }
                    })
                    .ok();
                }));
            }
            Err(grund) => {
                tracing::warn!(%grund, "Verschieben oder Schlummern fehlgeschlagen");
                self.hinweis = Some(grund);
                if aktuell {
                    self.ablage.zuletzt = None;
                }
                // Was lokal schon weg war, bringt die Liste aus dem Bestand zurück.
                self.liste_nachladen(window, cx);
            }
        }
        cx.notify();
    }

    /// Strg+Z oder der Knopf: den letzten Umzug zurücknehmen.
    pub(crate) fn rueckgaengig(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let Some(zuletzt) = self.ablage.zuletzt.take_if(|z| z.quittung.is_some()) else {
            return;
        };
        let Some(quittung) = zuletzt.quittung else {
            return;
        };
        self.ablage._ausblenden = None;
        self.ablage.zuletzt_stand += 1;

        if self.gewaehlter_ordner.as_deref() == Some(quittung.von_ordner_id.as_str()) {
            for zeile in zuletzt.zeilen {
                if !self.threads.iter().any(|z| z.thread_id == zeile.thread_id) {
                    self.threads.push(zeile);
                }
            }
            self.listenwahl.einordnen(&mut self.threads);
        }
        self.hinweis = None;
        cx.notify();

        self.im_kern(
            window,
            cx,
            async move {
                kern.verschieben_rueckgaengig(quittung)
                    .await
                    .map_err(|fehler| fehler.to_string())
            },
            |dies, ergebnis, window, cx| {
                if let Err(grund) = ergebnis {
                    tracing::warn!(%grund, "Rückgängig fehlgeschlagen");
                    dies.hinweis = Some(grund);
                }
                // Die Zurückgeholten tragen beim Server neue Kennungen.
                dies.liste_nachladen(window, cx);
                dies.ordner_auffrischen(window, cx);
            },
        );
    }

    /// Unter der Liste: „Verschoben nach … · Rückgängig".
    pub(crate) fn rueckgaengig_leiste(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let zuletzt = self.ablage.zuletzt.as_ref()?;
        let bereit = zuletzt.quittung.is_some();
        let theme = cx.theme();
        Some(
            h_flex()
                .id("rueckgaengig-leiste")
                .flex_shrink_0()
                .mx_3()
                .my_2()
                .px_3()
                .py_1p5()
                .gap_2()
                .items_center()
                .rounded_md()
                .bg(theme.foreground)
                .text_color(theme.background)
                .text_sm()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(zuletzt.text.clone()),
                )
                .child(
                    Button::new("rueckgaengig")
                        .ghost()
                        .xsmall()
                        .icon(Symbol::Undo2)
                        .label("Rückgängig")
                        .text_color(theme.background)
                        .disabled(!bereit)
                        .tooltip(concat!("Rückgängig (", taste!("Z"), ")"))
                        .on_click(cx.listener(|dies, _, window, cx| dies.rueckgaengig(window, cx))),
                )
                .child(
                    Button::new("rueckgaengig-schliessen")
                        .ghost()
                        .xsmall()
                        .icon(Symbol::X)
                        .text_color(theme.background)
                        .on_click(cx.listener(|dies, _, _window, cx| {
                            dies.ablage.zuletzt = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    /// Über der Liste, solange mehrere gewählt sind.
    pub(crate) fn auswahl_kopf(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let anzahl = self.auswahl_in_liste().len();
        if anzahl == 0 {
            return None;
        }
        let theme = cx.theme();
        Some(
            h_flex()
                .h(px(crate::KOPFHOEHE))
                .flex_shrink_0()
                .px_4()
                .gap_2()
                .items_center()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.list_active)
                .child(
                    div()
                        .flex_1()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(match anzahl {
                            1 => "1 Gespräch gewählt".to_owned(),
                            n => format!("{n} Gespräche gewählt"),
                        }),
                )
                .child(self.schlummer_knopf("schlummern-auswahl", true, cx))
                .child(
                    Button::new("auswahl-aufheben")
                        .ghost()
                        .xsmall()
                        .icon(Symbol::X)
                        .tooltip("Auswahl aufheben")
                        .on_click(cx.listener(|dies, _, _window, cx| {
                            dies.ablage.auswahl.clear();
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    /// Der Knopf mit dem Schlummern-Menü. Die Zeiten werden beim Öffnen
    /// gerechnet, nicht beim Zeichnen — ein Fenster steht auch über Nacht.
    pub(crate) fn schlummer_knopf(
        &self,
        id: &'static str,
        mit_text: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let postfach = cx.entity().downgrade();
        let knopf = Button::new(id)
            .ghost()
            .small()
            .icon(Symbol::AlarmClock)
            .tooltip("Schlummern");
        let knopf = if mit_text {
            knopf.label("Schlummern")
        } else {
            knopf
        };
        knopf.dropdown_menu(move |menue, _window, _cx| {
            schlummer_eintraege(menue, postfach.clone(), None)
        })
    }

    fn kalender_oeffnen(&mut self, ziel: Option<Ziel>, cx: &mut Context<Self>) {
        let heute = Local::now().date_naive();
        self.ablage.kalender = heute.with_day(1);
        self.ablage.kalender_tag = None;
        self.ablage.kalender_ziel = ziel;
        cx.notify();
    }

    /// Der Kalender, solange „Datum wählen…" offen ist. Eigener statt des
    /// Datumswählers aus gpui-kit: Der kennt kein Deutsch und beginnt die
    /// Woche am Sonntag.
    pub(crate) fn kalender_zeile(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let monat = self.ablage.kalender?;
        let tag = self.ablage.kalender_tag;
        let bis = tag.and_then(um_acht);
        let jetzt = Local::now();
        let gueltig = bis.is_some_and(|bis| bis > jetzt);
        let heute = jetzt.date_naive();
        let theme = cx.theme();

        let mut gitter = v_flex().gap_0p5().child(h_flex().children(
            ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"].map(|name| {
                div()
                    .flex_1()
                    .text_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(name)
            }),
        ));
        for woche in kalenderwochen(monat) {
            let mut reihe = h_flex();
            for datum in woche {
                let im_monat = datum.month() == monat.month();
                let vorbei = datum < heute;
                let gewaehlt = tag == Some(datum);
                let feld = div()
                    .id(("kalendertag", datum.num_days_from_ce() as usize))
                    .flex_1()
                    .h(px(26.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .text_sm()
                    .when(!im_monat || vorbei, |feld| {
                        feld.text_color(theme.muted_foreground.opacity(0.5))
                    })
                    .when(datum == heute && !gewaehlt, |feld| {
                        feld.border_1().border_color(theme.border)
                    })
                    .when(gewaehlt, |feld| {
                        feld.bg(theme.primary).text_color(theme.primary_foreground)
                    })
                    .when(!vorbei && !gewaehlt, |feld| {
                        feld.cursor_pointer()
                            .hover(|stil| stil.bg(theme.list_hover))
                            .on_click(cx.listener(move |dies, _, _window, cx| {
                                dies.ablage.kalender_tag = Some(datum);
                                cx.notify();
                            }))
                    })
                    .child(datum.day().to_string());
                reihe = reihe.child(feld);
            }
            gitter = gitter.child(reihe);
        }

        let blaettern = |id: &'static str, symbol: Symbol, um: i32, cx: &mut Context<Self>| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(symbol)
                .disabled(um < 0 && monat <= heute.with_day(1).unwrap_or(heute))
                .on_click(cx.listener(move |dies, _, _window, cx| {
                    if let Some(monat) = dies.ablage.kalender {
                        dies.ablage.kalender = monat_verschieben(monat, um);
                        cx.notify();
                    }
                }))
        };

        Some(
            v_flex()
                .flex_shrink_0()
                .px_3()
                .py_2()
                .gap_2()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(Icon::new(Symbol::AlarmClock).small())
                        .child(div().flex_1().text_sm().child("Schlummern bis"))
                        .child(blaettern("monat-zurueck", Symbol::ChevronLeft, -1, cx))
                        .child(
                            div()
                                .w(px(120.0))
                                .text_center()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{} {}", monatsname(monat.month()), monat.year())),
                        )
                        .child(blaettern("monat-vor", Symbol::ChevronRight, 1, cx)),
                )
                .child(gitter)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().flex_1().min_w_0().text_sm().child(match bis {
                            Some(bis) => wann_lesbar(bis, jetzt),
                            None => "Tag wählen".to_owned(),
                        }))
                        .child(
                            Button::new("kalender-abbrechen")
                                .ghost()
                                .small()
                                .label("Abbrechen")
                                .on_click(cx.listener(|dies, _, _window, cx| {
                                    dies.ablage.kalender = None;
                                    dies.ablage.kalender_ziel = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("kalender-ok")
                                .primary()
                                .small()
                                .label("Schlummern")
                                .disabled(!gueltig)
                                .on_click(cx.listener(move |dies, _, window, cx| {
                                    if let Some(bis) = bis {
                                        let ziel = dies.ablage.kalender_ziel.clone();
                                        dies.schlummern_bis(
                                            bis.timestamp_millis(),
                                            wann_lesbar(bis, Local::now()),
                                            ziel,
                                            window,
                                            cx,
                                        );
                                    }
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// Die Einträge des Schlummern-Menüs — am Knopf (`ziel: None`: Auswahl
/// oder offenes Gespräch) und im Kontextmenü einer Zeile. Die Zeiten werden
/// beim Öffnen gerechnet, nicht beim Zeichnen — ein Fenster steht auch über
/// Nacht.
pub(crate) fn schlummer_eintraege(
    mut menue: PopupMenu,
    postfach: WeakEntity<Postfach>,
    ziel: Option<Ziel>,
) -> PopupMenu {
    for vorschlag in vorschlaege(Local::now()) {
        let (postfach, ziel) = (postfach.clone(), ziel.clone());
        let (bis, wann) = (vorschlag.bis, vorschlag.wann.clone());
        menue = menue.item(
            PopupMenuItem::new(format!("{}  ·  {}", vorschlag.name, vorschlag.wann)).on_click(
                move |_, window, cx| {
                    postfach
                        .update(cx, |dies, cx| {
                            dies.schlummern_bis(bis, wann.clone(), ziel.clone(), window, cx)
                        })
                        .ok();
                },
            ),
        );
    }
    let (kalender, kalender_ziel) = (postfach.clone(), ziel.clone());
    menue = menue.separator().item(
        PopupMenuItem::new("Datum wählen…")
            .icon(Symbol::CalendarDays)
            .on_click(move |_, _window, cx| {
                kalender
                    .update(cx, |dies, cx| {
                        dies.kalender_oeffnen(kalender_ziel.clone(), cx)
                    })
                    .ok();
            }),
    );
    if cfg!(feature = "test-support") {
        menue = menue
            .separator()
            .item(
                PopupMenuItem::new("In einer Minute (Test)").on_click(move |_, window, cx| {
                    let bis = Local::now() + chrono::Duration::minutes(1);
                    postfach
                        .update(cx, |dies, cx| {
                            dies.schlummern_bis(
                                bis.timestamp_millis(),
                                bis.format("%H:%M").to_string(),
                                ziel.clone(),
                                window,
                                cx,
                            )
                        })
                        .ok();
                }),
            );
    }
    menue
}

fn monatsname(monat: u32) -> &'static str {
    [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ]
    .get(monat.saturating_sub(1) as usize)
    .copied()
    .unwrap_or("")
}

fn monat_verschieben(erster: NaiveDate, um: i32) -> Option<NaiveDate> {
    let zaehler = erster.year() * 12 + erster.month0() as i32 + um;
    NaiveDate::from_ymd_opt(zaehler.div_euclid(12), zaehler.rem_euclid(12) as u32 + 1, 1)
}

/// Die Wochen, die einen Monat zeigen, Montag zuerst — mit den Tagen davor
/// und danach, damit jede Reihe voll ist.
fn kalenderwochen(erster: NaiveDate) -> Vec<[NaiveDate; 7]> {
    let start = erster - Days::new(u64::from(erster.weekday().num_days_from_monday()));
    let mut wochen = Vec::new();
    let mut montag = start;
    while montag.month() == erster.month() || montag < erster {
        let mut woche = [montag; 7];
        for (stelle, tag) in woche.iter_mut().enumerate() {
            *tag = montag + Days::new(stelle as u64);
        }
        wochen.push(woche);
        montag = montag + Days::new(7);
    }
    wochen
}

/// Eine feste Schlummerzeit im Menü.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Vorschlag {
    pub name: &'static str,
    pub wann: String,
    pub bis: i64,
}

/// Wochentag kurz, deutsch — chrono kennt nur Englisch.
fn wochentag(tag: Weekday) -> &'static str {
    match tag {
        Weekday::Mon => "Mo",
        Weekday::Tue => "Di",
        Weekday::Wed => "Mi",
        Weekday::Thu => "Do",
        Weekday::Fri => "Fr",
        Weekday::Sat => "Sa",
        Weekday::Sun => "So",
    }
}

/// „heute 18:00", „morgen 08:00", „Mo 22.12. 08:00".
fn wann_lesbar<Tz: TimeZone>(bis: DateTime<Tz>, jetzt: DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let tage = (bis.date_naive() - jetzt.date_naive()).num_days();
    let uhrzeit = bis.format("%H:%M");
    match tage {
        0 => format!("heute {uhrzeit}"),
        1 => format!("morgen {uhrzeit}"),
        _ => format!(
            "{} {} {uhrzeit}",
            wochentag(bis.weekday()),
            bis.format("%d.%m.")
        ),
    }
}

/// 08:00 Ortszeit an diesem Tag. Fällt die Uhrzeit in eine Zeitumstellung,
/// gilt die frühere der beiden.
fn um_acht(tag: NaiveDate) -> Option<DateTime<Local>> {
    um(tag, 8, &Local)
}

fn um<Tz: TimeZone>(tag: NaiveDate, stunde: u32, zone: &Tz) -> Option<DateTime<Tz>> {
    zone.from_local_datetime(&tag.and_time(NaiveTime::from_hms_opt(stunde, 0, 0)?))
        .earliest()
}

/// Die festen Zeiten:
/// - **Heute Abend** 18:00 — nur bis 17:00, sonst lohnt es nicht.
/// - **Morgen früh** 08:00.
/// - **Nächste Woche** Montag 08:00 (auch an einem Montag: der nächste).
pub(crate) fn vorschlaege<Tz: TimeZone>(jetzt: DateTime<Tz>) -> Vec<Vorschlag>
where
    Tz::Offset: std::fmt::Display,
{
    let zone = jetzt.timezone();
    let heute = jetzt.date_naive();
    let mut liste = Vec::new();
    let mut dazu = |name: &'static str, bis: Option<DateTime<Tz>>| {
        // Sonntags ist „nächste Woche" morgen früh — dann nur einmal.
        if let Some(bis) = bis.filter(|bis| *bis > jetzt)
            && !liste
                .iter()
                .any(|v: &Vorschlag| v.bis == bis.timestamp_millis())
        {
            liste.push(Vorschlag {
                name,
                wann: wann_lesbar(bis.clone(), jetzt.clone()),
                bis: bis.timestamp_millis(),
            });
        }
    };
    if jetzt.hour() < 17 {
        dazu("Heute Abend", um(heute, 18, &zone));
    }
    dazu("Morgen früh", um(heute + Days::new(1), 8, &zone));
    let bis_montag = 7 - u64::from(heute.weekday().num_days_from_monday());
    dazu("Nächste Woche", um(heute + Days::new(bis_montag), 8, &zone));
    liste
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` bringt ein eigenes `test`-Makro mit — wie in main.rs.
    use chrono::FixedOffset;
    use core::prelude::v1::test;

    fn zeit(text: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(text).unwrap()
    }

    #[test]
    fn abgelegt_wird_nur_im_selben_konto() {
        assert!(darf_ablegen("a/INBOX", "a/Archiv/2026"));
        assert!(!darf_ablegen("a/INBOX", "a/INBOX"));
        assert!(!darf_ablegen("a/INBOX", "b/INBOX"));
    }

    #[test]
    fn der_kalender_beginnt_montags_und_zeigt_ganze_wochen() {
        let dezember = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let wochen = kalenderwochen(dezember);
        assert_eq!(wochen.len(), 5);
        assert_eq!(wochen[0][0], NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
        assert_eq!(wochen[4][6], NaiveDate::from_ymd_opt(2027, 1, 3).unwrap());
        // Ein Monat, der am Montag beginnt, hat keine Woche davor.
        let maerz = NaiveDate::from_ymd_opt(2027, 3, 1).unwrap();
        assert_eq!(kalenderwochen(maerz)[0][0], maerz);
        assert_eq!(
            monat_verschieben(dezember, 1),
            NaiveDate::from_ymd_opt(2027, 1, 1)
        );
        assert_eq!(
            monat_verschieben(dezember, -12),
            NaiveDate::from_ymd_opt(2025, 12, 1)
        );
        assert_eq!(monatsname(3), "März");
    }

    #[test]
    fn am_vormittag_gibt_es_heute_abend() {
        // Dienstag, 15.12.2026, 10:30
        let liste = vorschlaege(zeit("2026-12-15T10:30:00+01:00"));
        let namen: Vec<_> = liste.iter().map(|v| (v.name, v.wann.as_str())).collect();
        assert_eq!(
            namen,
            [
                ("Heute Abend", "heute 18:00"),
                ("Morgen früh", "morgen 08:00"),
                ("Nächste Woche", "Mo 21.12. 08:00"),
            ]
        );
        assert_eq!(
            liste[0].bis,
            zeit("2026-12-15T18:00:00+01:00").timestamp_millis()
        );
    }

    #[test]
    fn am_abend_nicht_mehr_und_montags_der_naechste_montag() {
        // Montag, 21.12.2026, 17:05
        let liste = vorschlaege(zeit("2026-12-21T17:05:00+01:00"));
        assert_eq!(
            liste.iter().map(|v| v.name).collect::<Vec<_>>(),
            ["Morgen früh", "Nächste Woche"]
        );
        assert_eq!(liste[1].wann, "Mo 28.12. 08:00");
    }

    #[test]
    fn sonntags_ist_naechste_woche_morgen_frueh_und_steht_nur_einmal_da() {
        // Sonntag, 20.12.2026, 09:00 — der Montag ist morgen.
        let liste = vorschlaege(zeit("2026-12-20T09:00:00+01:00"));
        assert_eq!(
            liste
                .iter()
                .map(|v| (v.name, v.wann.as_str()))
                .collect::<Vec<_>>(),
            [
                ("Heute Abend", "heute 18:00"),
                ("Morgen früh", "morgen 08:00")
            ]
        );
    }

    #[test]
    fn ueber_die_zeitumstellung_bleibt_es_acht_uhr() {
        // Freitag vor der Umstellung auf Sommerzeit (29.03.2026).
        let zone = chrono_tz_berlin();
        let jetzt = zone
            .from_local_datetime(
                &NaiveDate::from_ymd_opt(2026, 3, 27)
                    .unwrap()
                    .and_hms_opt(20, 0, 0)
                    .unwrap(),
            )
            .unwrap();
        let woche = vorschlaege(jetzt)
            .into_iter()
            .find(|v| v.name == "Nächste Woche")
            .unwrap();
        // Montag, 30.03.2026, 08:00 Sommerzeit = 06:00 UTC.
        assert_eq!(
            woche.bis,
            zeit("2026-03-30T06:00:00+00:00").timestamp_millis()
        );
    }

    /// Berlin ohne Zeitzonendatenbank: Winterzeit +1, ab dem letzten
    /// Märzsonntag 02:00 UTC+1 Sommerzeit +2 — genug für den Test.
    fn chrono_tz_berlin() -> Berlin {
        Berlin
    }

    #[derive(Clone, Copy, Debug)]
    struct Berlin;

    impl TimeZone for Berlin {
        type Offset = FixedOffset;
        fn from_offset(_: &FixedOffset) -> Self {
            Berlin
        }
        fn offset_from_local_date(&self, _: &NaiveDate) -> chrono::LocalResult<FixedOffset> {
            unimplemented!()
        }
        fn offset_from_local_datetime(
            &self,
            lokal: &chrono::NaiveDateTime,
        ) -> chrono::LocalResult<FixedOffset> {
            let umstellung = NaiveDate::from_ymd_opt(2026, 3, 29)
                .unwrap()
                .and_hms_opt(2, 0, 0)
                .unwrap();
            let stunden = if *lokal < umstellung { 1 } else { 2 };
            chrono::LocalResult::Single(FixedOffset::east_opt(stunden * 3600).unwrap())
        }
        fn offset_from_utc_date(&self, _: &NaiveDate) -> FixedOffset {
            unimplemented!()
        }
        fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> FixedOffset {
            let umstellung = NaiveDate::from_ymd_opt(2026, 3, 29)
                .unwrap()
                .and_hms_opt(1, 0, 0)
                .unwrap();
            let stunden = if *utc < umstellung { 1 } else { 2 };
            FixedOffset::east_opt(stunden * 3600).unwrap()
        }
    }
}
