//! „Zusammenfassen“ in der Leseansicht (#11762): der Knopf in der Leiste
//! des Gesprächs, die Anzeige, während es läuft, und die fertige
//! Zusammenfassung oben im Gespräch — über der Verlaufslinie, nicht als
//! Glied auf ihr.
//!
//! Eine Zusammenfassung ist ein Vorschlag: deutlich als solcher markiert,
//! mit der Quelle, schließbar, und nur im Arbeitsspeicher. Gefragt wird
//! nur auf Knopfdruck (Bastian, 22.12.2026: „Erst Knopfdruck“), und nur für
//! ein Konto, das eingewilligt hat — sonst steht ein Hinweis mit dem Weg in
//! die Einstellungen da, und es geht nichts hinaus.

use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{Assistentfehler, Assistentquelle};

use crate::assistent_seite::herkunft;
use crate::einstellungen::Bereich;
use crate::{Postfach, Symbol, leise, werkzeug};

/// Was für ein Gespräch angezeigt wird.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Anzeige {
    /// Der Auftrag läuft. `ollama`: Das Modell wird vielleicht erst geladen.
    Laeuft {
        herkunft: String,
        ollama: bool,
    },
    Fertig {
        text: String,
        herkunft: String,
    },
    Fehler {
        meldung: String,
        /// Lässt sich in den Einstellungen beheben.
        zu_einstellungen: bool,
    },
    /// Kein Fehler, sondern eine Einstellung: Für dieses Konto ist der
    /// Assistent nicht eingeschaltet. Mit Weg in die Einstellungen.
    Hinweis {
        meldung: String,
    },
}

/// Je Gespräch (Konto, Gespräch) die Anzeige. Nur im Arbeitsspeicher:
/// Nach dem Beenden ist sie weg, wie im Kern.
#[derive(Default)]
pub(crate) struct Zusammenfassungen {
    je: HashMap<(String, String), Anzeige>,
}

/// Das Konto einer Ordnerkennung (`konto/pfad`).
pub(crate) fn konto_von(ordner_id: &str) -> &str {
    ordner_id
        .split_once('/')
        .map_or(ordner_id, |(konto, _)| konto)
}

/// Ein Fehler des Kerns als Satz für die Anzeige, und ob die Einstellungen
/// helfen. Die Sätze des Kerns sind schon deutsch und enthalten weder
/// Schlüssel noch Mail; hier wird nur ergänzt, was der Mensch tun kann.
pub(crate) fn fehler_anzeige(fehler: &Assistentfehler) -> Anzeige {
    use Assistentfehler as F;
    let (meldung, zu_einstellungen) = match fehler {
        F::KeineEinwilligung { .. } => {
            return Anzeige::Hinweis {
                meldung: "Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts \
                          verschickt."
                    .to_owned(),
            };
        }
        F::KeinSchluessel => (
            "Für Claude ist noch kein API-Schlüssel hinterlegt.".to_owned(),
            true,
        ),
        F::SchluesselAbgelehnt => (
            "Anthropic hat den API-Schlüssel abgelehnt. Bitte in den Einstellungen prüfen oder \
             neu eintragen."
                .to_owned(),
            true,
        ),
        F::ZuVieleAnfragen {
            erneut_in_s: Some(sekunden),
        } => (
            format!(
                "Zu viele Anfragen an das Modell. Bitte in etwa {sekunden} Sekunden noch einmal."
            ),
            false,
        ),
        F::Aus
        | F::ModellNichtGefunden { .. }
        | F::OllamaNichtErreichbar { .. }
        | F::ModellNichtGeladen { .. }
        | F::AdresseUngueltig { .. } => (fehler.to_string(), true),
        anderer => (anderer.to_string(), false),
    };
    Anzeige::Fehler {
        meldung,
        zu_einstellungen,
    }
}

/// Der Text der Laufanzeige. Bei Ollama ehrlich: Ein vorhandenes, aber
/// nicht geladenes Modell lädt Ollama beim ersten Aufruf selbst, und ob es
/// schon geladen ist, fragt RustyMail nicht nach.
pub(crate) fn laufsatz(herkunft: &str, ollama: bool) -> String {
    let wer = herkunft.strip_prefix("von ").unwrap_or(herkunft);
    if ollama {
        format!(
            "{wer} fasst zusammen … Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das \
             kann eine Weile dauern."
        )
    } else {
        format!("{wer} fasst zusammen …")
    }
}

impl Postfach {
    /// Das offene Gespräch: Ordner und Gespräch, falls eins offen ist.
    fn offenes_gespraech(&self) -> Option<(String, String)> {
        Some((
            self.gespraech_ordner.clone()?,
            self.gewaehltes_gespraech.clone()?,
        ))
    }

    fn zusammenfassung_schluessel(&self) -> Option<(String, String)> {
        let (ordner, gespraech) = self.offenes_gespraech()?;
        Some((konto_von(&ordner).to_owned(), gespraech))
    }

    /// Der Knopf in der Leiste des Gesprächs. Nur, wenn eine Quelle gewählt
    /// ist; ohne Einwilligung für das Konto sagt der Hinweis, warum er nichts
    /// schickt.
    pub(crate) fn zusammenfassen_knopf(&self, cx: &mut Context<Self>) -> Option<Button> {
        if self.assistent.quelle == Assistentquelle::Aus || self.nachrichten.is_empty() {
            return None;
        }
        let (konto, _) = self.zusammenfassung_schluessel()?;
        let laeuft = matches!(
            self.zusammenfassung_schluessel()
                .and_then(|schluessel| self.zusammenfassungen.je.get(&schluessel)),
            Some(Anzeige::Laeuft { .. })
        );
        let knopf = Button::new("zusammenfassen")
            .ghost()
            .small()
            .icon(Symbol::Sparkles)
            .label("Zusammenfassen")
            .tooltip(if self.assistent.eingewilligt(&konto) {
                "Das Gespräch zusammenfassen lassen"
            } else {
                "Für dieses Konto nicht eingeschaltet"
            })
            .loading(laeuft)
            .disabled(laeuft)
            .on_click(cx.listener(|dies, _, window, cx| dies.zusammenfassen(window, cx)));
        Some(knopf)
    }

    fn zusammenfassen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(kern), Some((ordner, gespraech))) = (self.kern.clone(), self.offenes_gespraech())
        else {
            return;
        };
        let schluessel = (konto_von(&ordner).to_owned(), gespraech.clone());
        // Ohne Einwilligung fragt die Oberfläche gar nicht erst; der Kern
        // würde es ebenso ablehnen.
        if !self.assistent.eingewilligt(&schluessel.0) {
            self.zusammenfassungen.je.insert(
                schluessel,
                fehler_anzeige(&Assistentfehler::KeineEinwilligung {
                    konto_id: String::new(),
                }),
            );
            cx.notify();
            return;
        }
        let quelle = self.assistent.quelle.clone();
        let herkunft = herkunft(&quelle).unwrap_or_default();
        let ollama = matches!(quelle, Assistentquelle::Ollama { .. });
        self.zusammenfassungen.je.insert(
            schluessel.clone(),
            Anzeige::Laeuft {
                herkunft: herkunft.clone(),
                ollama,
            },
        );
        cx.notify();
        self.im_kern(
            window,
            cx,
            async move { kern.assistent_zusammenfassen(ordner, gespraech).await },
            move |dies, ergebnis, _window, _cx| {
                let anzeige = match ergebnis {
                    Ok(text) => Anzeige::Fertig { text, herkunft },
                    Err(fehler) => fehler_anzeige(&fehler),
                };
                // Wurde die Anzeige inzwischen geschlossen, bleibt sie zu.
                if let Some(eintrag) = dies.zusammenfassungen.je.get_mut(&schluessel) {
                    *eintrag = anzeige;
                }
            },
        );
    }

    fn zusammenfassung_schliessen(&mut self, cx: &mut Context<Self>) {
        let Some((ordner, gespraech)) = self.offenes_gespraech() else {
            return;
        };
        self.zusammenfassungen
            .je
            .remove(&(konto_von(&ordner).to_owned(), gespraech.clone()));
        if let Some(kern) = &self.kern
            && let Err(fehler) = kern.assistent_lage_vergessen(ordner, gespraech)
        {
            tracing::warn!(%fehler, "Assistent: Lage nicht vergessen");
        }
        cx.notify();
    }

    /// Öffnet die Einstellungen auf der Seite „Assistent“.
    fn assistent_einstellungen_zeigen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let konto = self
            .zusammenfassung_schluessel()
            .map(|(konto, _)| konto)
            .or_else(|| self.gewaehltes_konto.clone());
        self.einstellungen_oeffnen(konto, window, cx);
        if let Some(einstellungen) = self.einstellungen.as_mut() {
            einstellungen.bereich = Bereich::Assistent;
        }
        self.assistent_seite_oeffnen(window, cx);
    }

    /// Oben im Gespräch, unter dem Betreff: was gerade läuft oder vorliegt.
    pub(crate) fn zusammenfassung_karte(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let anzeige = self
            .zusammenfassung_schluessel()
            .and_then(|schluessel| self.zusammenfassungen.je.get(&schluessel))?
            .clone();
        let theme = cx.theme();
        let rahmen = |farbe: Hsla| {
            v_flex()
                .id("zusammenfassung")
                .mt_3()
                .p_3()
                .gap_2()
                .rounded_md()
                .border_1()
                .border_color(farbe)
                .bg(theme.muted.opacity(0.5))
                .text_sm()
                .font_weight(FontWeight::NORMAL)
        };
        let schliessen = werkzeug("zusammenfassung-schliessen", Symbol::X, "Schließen")
            .xsmall()
            .on_click(cx.listener(|dies, _, _window, cx| dies.zusammenfassung_schliessen(cx)));

        let karte = match anzeige {
            Anzeige::Laeuft { herkunft, ollama } => rahmen(theme.border).child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Spinner::new().small().color(theme.muted_foreground))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(theme.muted_foreground)
                            .child(laufsatz(&herkunft, ollama)),
                    ),
            ),
            Anzeige::Fertig { text, herkunft } => rahmen(theme.border)
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(
                            Icon::new(Symbol::Sparkles)
                                .small()
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Zusammenfassung"),
                        )
                        .child(
                            leise(format!("Vorschlag {herkunft} · bitte prüfen"), cx)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(schliessen),
                )
                .child(div().whitespace_normal().child(text)),
            Anzeige::Hinweis { meldung } => rahmen(theme.border).child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        Icon::new(Symbol::Info)
                            .small()
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .items_start()
                            .child(div().whitespace_normal().child(meldung))
                            .child(
                                Button::new("zusammenfassung-einschalten")
                                    .outline()
                                    .small()
                                    .label("Einstellungen → Assistent")
                                    .on_click(cx.listener(|dies, _, window, cx| {
                                        dies.assistent_einstellungen_zeigen(window, cx)
                                    })),
                            ),
                    )
                    .child(schliessen),
            ),
            Anzeige::Fehler {
                meldung,
                zu_einstellungen,
            } => rahmen(theme.danger.opacity(0.5)).child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(Icon::new(Symbol::CircleX).small().text_color(theme.danger))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .items_start()
                            .child(div().whitespace_normal().child(meldung))
                            .when(zu_einstellungen, |spalte| {
                                spalte.child(
                                    Button::new("zusammenfassung-einstellungen")
                                        .outline()
                                        .small()
                                        .label("Einstellungen → Assistent")
                                        .on_click(cx.listener(|dies, _, window, cx| {
                                            dies.assistent_einstellungen_zeigen(window, cx)
                                        })),
                                )
                            }),
                    )
                    .child(schliessen),
            ),
        };
        Some(karte.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    // Nicht `super::*`: Das holt `gpui_kit::*` herein, und dessen `test`
    // überdeckt `#[test]` (#7313).
    use super::{Anzeige, fehler_anzeige, konto_von, laufsatz};
    use mail_core::Assistentfehler;

    #[test]
    fn konto_aus_der_ordnerkennung() {
        assert_eq!(konto_von("k1/INBOX"), "k1");
        assert_eq!(konto_von("k1/Archiv/2026"), "k1");
        assert_eq!(konto_von("ohne"), "ohne");
    }

    fn zerlegt(anzeige: Anzeige) -> (String, bool) {
        match anzeige {
            Anzeige::Fehler {
                meldung,
                zu_einstellungen,
            } => (meldung, zu_einstellungen),
            andere => panic!("kein Fehler: {andere:?}"),
        }
    }

    /// Was sich in den Einstellungen beheben lässt, bekommt den Weg
    /// dorthin; alles andere nicht.
    #[test]
    fn fehler_mit_und_ohne_weg_in_die_einstellungen() {
        let mit = [
            Assistentfehler::Aus,
            Assistentfehler::KeinSchluessel,
            Assistentfehler::SchluesselAbgelehnt,
            Assistentfehler::ModellNichtGefunden { modell: "x".into() },
            Assistentfehler::OllamaNichtErreichbar {
                adresse: "http://127.0.0.1:11434".into(),
            },
            Assistentfehler::ModellNichtGeladen { modell: "x".into() },
        ];
        for fehler in mit {
            assert!(zerlegt(fehler_anzeige(&fehler)).1, "{fehler:?}");
        }
        let ohne = [
            Assistentfehler::Abgelehnt,
            Assistentfehler::Zeitueberschreitung { sekunden: 180 },
            Assistentfehler::Dienst { status: 500 },
            Assistentfehler::ZuVieleAnfragen { erneut_in_s: None },
        ];
        for fehler in ohne {
            assert!(!zerlegt(fehler_anzeige(&fehler)).1, "{fehler:?}");
        }
    }

    /// Jeder Fehler ist ein ganzer deutscher Satz; die Einwilligung sagt
    /// dazu, dass nichts hinausging.
    #[test]
    fn fehlersaetze() {
        let (satz, _) = zerlegt(fehler_anzeige(&Assistentfehler::SchluesselAbgelehnt));
        assert!(satz.starts_with("Anthropic hat den API-Schlüssel abgelehnt."));
        // Keine Einwilligung ist kein Fehler, sondern ein Hinweis, und er
        // sagt, dass nichts hinausging.
        match fehler_anzeige(&Assistentfehler::KeineEinwilligung {
            konto_id: "k1".into(),
        }) {
            Anzeige::Hinweis { meldung } => {
                assert!(
                    meldung.ends_with("Es wurde nichts verschickt."),
                    "{meldung}"
                );
                assert!(!meldung.contains("k1"));
            }
            andere => panic!("kein Hinweis: {andere:?}"),
        }
        let (satz, _) = zerlegt(fehler_anzeige(&Assistentfehler::ZuVieleAnfragen {
            erneut_in_s: Some(30),
        }));
        assert!(satz.contains("30 Sekunden"), "{satz}");
        for fehler in [
            Assistentfehler::Abgelehnt,
            Assistentfehler::Zeitueberschreitung { sekunden: 180 },
        ] {
            let (satz, _) = zerlegt(fehler_anzeige(&fehler));
            assert!(satz.ends_with('.'), "{satz}");
        }
    }

    /// Bei Ollama sagt die Anzeige, dass das Laden dauern kann; bei
    /// Claude nicht.
    #[test]
    fn laufsatz_sagt_bei_ollama_dass_es_dauern_kann() {
        assert_eq!(laufsatz("von Claude", false), "Claude fasst zusammen …");
        let ollama = laufsatz("von Ollama llama3.1:8b", true);
        assert!(ollama.starts_with("Ollama llama3.1:8b fasst zusammen …"));
        assert!(ollama.contains("lädt Ollama es zuerst"));
    }
}
