//! Die Breiten der Ordnerleiste und der Mail-Liste (#11748): an der
//! Trennlinie mit der Maus gezogen, ein Doppelklick stellt die Vorgabe
//! wieder her. Die Leseansicht nimmt den Rest.
//!
//! Wie die Darstellung Sache des Geräts, nicht des Kontos und nicht des
//! Kerns: eine kleine Datei neben der Datenbank, keine Wanderung. Je Zeile
//! ein Rand und seine Breite in Punkten (`leiste 260`). Fehlt eine Zeile,
//! gilt dort die Vorgabe.
//!
//! Gespeichert wird der Wunsch, nicht was gerade passt: Wird das Fenster
//! schmaler, rücken beide Spalten zusammen (`Bereiche::breiten`), und
//! wird es wieder breit, stehen sie wie zuvor.

use std::path::{Path, PathBuf};

use gpui_kit::component::InteractiveElementExt;
use gpui_kit::component::resizable::{HandleEdge, resize_handle};
use gpui_kit::{
    AppContext, Axis, Context, Div, DragMoveEvent, InteractiveElement, IntoElement, MouseUpEvent,
    ParentElement, Render, Styled, Window, canvas,
};

use crate::{Postfach, datenverzeichnis};

pub(crate) const LEISTE_VORGABE: f32 = 232.0;
pub(crate) const LEISTE_MIN: f32 = 180.0;
pub(crate) const LEISTE_MAX: f32 = 400.0;
pub(crate) const LISTE_MIN: f32 = 280.0;
pub(crate) const LISTE_MAX: f32 = 700.0;
/// So schmal wird die Leseansicht durch Ziehen nie. Nur ein Fenster, in
/// dem selbst die schmalsten Spalten keinen Platz dafür lassen, gibt ihr
/// weniger.
pub(crate) const LESEN_MIN: f32 = 400.0;

/// Ohne gezogene Breite wächst die Liste mit dem Fenster, wie vor #11748:
/// Auf einem breiten Schirm passen längere Betreffs, auf einem schmalen
/// bleibt dem Lesen genug Platz.
const LISTE_ANTEIL: f32 = 0.26;
const LISTE_VORGABE_MIN: f32 = 340.0;
const LISTE_VORGABE_MAX: f32 = 540.0;

/// Welche Trennlinie gezogen wird — zugleich die Last des Ziehens, an der
/// GPUI die beiden auseinanderhält.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rand {
    /// Rechts der Ordnerleiste.
    Leiste,
    /// Rechts der Mail-Liste (auch der Suchtreffer und der Vorschläge).
    Liste,
}

/// Die gewünschten Breiten. `None` ist die Vorgabe.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Bereiche {
    pub(crate) leiste: Option<f32>,
    pub(crate) liste: Option<f32>,
}

/// Was in einem Fenster gegebener Breite tatsächlich gezeichnet wird.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Breiten {
    pub(crate) leiste: f32,
    pub(crate) liste: f32,
}

impl Bereiche {
    /// Die Breiten für ein Fenster von `fenster` Punkten.
    ///
    /// Bleiben der Leseansicht keine `LESEN_MIN`, geben beide Spalten
    /// anteilig an dem ab, was sie über ihrem Mindestmaß haben — bis
    /// beide beim Mindestmaß sind. Abgeschnitten wird nichts: Die Spalten
    /// passen immer, nur die Leseansicht wird dann schmaler.
    pub(crate) fn breiten(&self, fenster: f32) -> Breiten {
        let mut leiste = self
            .leiste
            .unwrap_or(LEISTE_VORGABE)
            .clamp(LEISTE_MIN, LEISTE_MAX);
        let mut liste = self
            .liste
            .unwrap_or_else(|| liste_vorgabe(fenster))
            .clamp(LISTE_MIN, LISTE_MAX);
        let zu_viel = leiste + liste + LESEN_MIN - fenster;
        if zu_viel > 0.0 {
            let spiel_leiste = leiste - LEISTE_MIN;
            let spiel_liste = liste - LISTE_MIN;
            let spiel = spiel_leiste + spiel_liste;
            if spiel > 0.0 {
                let anteil = (zu_viel / spiel).min(1.0);
                leiste -= spiel_leiste * anteil;
                liste -= spiel_liste * anteil;
            }
        }
        // Ganze Punkte: Eine Trennlinie auf halbem Punkt wird unscharf.
        Breiten {
            leiste: leiste.round(),
            liste: liste.round(),
        }
    }

    /// Der Zeiger steht beim Ziehen von `rand` bei `x` (vom linken
    /// Fensterrand). Die neue Breite bleibt in ihren Grenzen und lässt
    /// der Leseansicht `LESEN_MIN`, soweit das Fenster es hergibt; die
    /// andere Spalte bleibt, wie sie ist.
    pub(crate) fn ziehen(&mut self, rand: Rand, x: f32, fenster: f32) {
        let jetzt = self.breiten(fenster);
        match rand {
            Rand::Leiste => {
                let hoechstens = (fenster - LESEN_MIN - jetzt.liste).min(LEISTE_MAX);
                self.leiste = Some(x.min(hoechstens).max(LEISTE_MIN).round());
            }
            Rand::Liste => {
                let hoechstens = (fenster - LESEN_MIN - jetzt.leiste).min(LISTE_MAX);
                let breite = x - jetzt.leiste;
                self.liste = Some(breite.min(hoechstens).max(LISTE_MIN).round());
            }
        }
    }

    /// Der Doppelklick auf die Trennlinie.
    pub(crate) fn zuruecksetzen(&mut self, rand: Rand) {
        match rand {
            Rand::Leiste => self.leiste = None,
            Rand::Liste => self.liste = None,
        }
    }
}

fn liste_vorgabe(fenster: f32) -> f32 {
    (fenster * LISTE_ANTEIL).clamp(LISTE_VORGABE_MIN, LISTE_VORGABE_MAX)
}

pub(crate) fn datei(datenverzeichnis: &str) -> PathBuf {
    Path::new(datenverzeichnis).join("bereiche")
}

/// Keine Datei (erster Start) oder Unlesbares heisst: die Vorgabe. Eine
/// Zeile, die jemand von Hand verdorben hat, kostet nur ihren Rand.
pub(crate) fn lesen_aus(ziel: &Path) -> Bereiche {
    let mut bereiche = Bereiche::default();
    let Ok(inhalt) = std::fs::read_to_string(ziel) else {
        return bereiche;
    };
    for zeile in inhalt.lines() {
        let mut teile = zeile.split_whitespace();
        let (Some(name), Some(wert), None) = (teile.next(), teile.next(), teile.next()) else {
            continue;
        };
        let Some(breite) = wert.parse::<f32>().ok().filter(|breite| breite.is_finite()) else {
            continue;
        };
        match name {
            "leiste" => bereiche.leiste = Some(breite),
            "liste" => bereiche.liste = Some(breite),
            _ => {}
        }
    }
    bereiche
}

/// Schreibt über eine Zwischendatei: Bricht das Schreiben ab, bleiben die
/// alten Breiten stehen statt halber.
pub(crate) fn speichern_in(bereiche: &Bereiche, ziel: &Path) -> std::io::Result<()> {
    if let Some(ordner) = ziel.parent() {
        std::fs::create_dir_all(ordner)?;
    }
    let mut inhalt = String::new();
    if let Some(breite) = bereiche.leiste {
        inhalt.push_str(&format!("leiste {breite}\n"));
    }
    if let Some(breite) = bereiche.liste {
        inhalt.push_str(&format!("liste {breite}\n"));
    }
    let zwischen = ziel.with_extension("neu");
    std::fs::write(&zwischen, inhalt)?;
    std::fs::rename(zwischen, ziel)
}

/// Was beim Ziehen am Zeiger hängt: nichts. Die Spalte selbst folgt ihm.
pub(crate) struct Ziehbild;

impl Render for Ziehbild {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

impl Postfach {
    /// Die Breiten im Fenster, wie `render` es zuletzt gemessen hat.
    pub(crate) fn breiten(&self) -> Breiten {
        self.bereiche.breiten(self.fensterbreite)
    }

    /// Die Trennlinie am rechten Rand einer Spalte. Die Spalte muss sie als
    /// letztes Kind tragen und hat selbst keinen rechten Rahmen: Die
    /// Haarlinie der Trennlinie ist ihr Rand.
    ///
    /// Gezeichnet von gpui-kit (Spaltenzeiger, Haarlinie, beim Anfassen die
    /// Pille in Farben des Schemas); was das Ziehen verändert, führt das
    /// Postfach selbst (`ziehen_folgen`).
    pub(crate) fn trennlinie(&self, rand: Rand, cx: &mut Context<Self>) -> impl IntoElement {
        let id = match rand {
            Rand::Leiste => "trennlinie-leiste",
            Rand::Liste => "trennlinie-liste",
        };
        resize_handle::<Rand, Ziehbild>(id, Axis::Horizontal)
            .inside(HandleEdge::Trailing)
            .on_drag(rand, |_, _, _, cx| cx.new(|_| Ziehbild))
            .on_double_click(cx.listener(move |dies, _, _, cx| {
                dies.bereiche.zuruecksetzen(rand);
                dies.bereiche_merken(cx);
            }))
    }

    /// Für die Wurzel des Fensters: folgt dem Zeiger, solange eine
    /// Trennlinie gezogen wird, und merkt die Breiten beim Loslassen —
    /// auch wenn der Zeiger dabei über keiner Spalte mehr steht.
    pub(crate) fn ziehen_folgen(&self, wurzel: Div, cx: &mut Context<Self>) -> Div {
        let wurzel = wurzel.on_drag_move(cx.listener(
            |dies, ereignis: &DragMoveEvent<Rand>, _window, cx| {
                let rand = *ereignis.drag(cx);
                let x = f32::from(ereignis.event.position.x - ereignis.bounds.left());
                let vorher = dies.bereiche;
                dies.bereiche
                    .ziehen(rand, x, f32::from(ereignis.bounds.size.width));
                dies.zieht = true;
                if dies.bereiche != vorher {
                    cx.notify();
                }
            },
        ));
        if !self.zieht {
            return wurzel;
        }
        let postfach = cx.entity().downgrade();
        wurzel.cursor_col_resize().child(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase.bubble() {
                            let _ = postfach.update(cx, |dies, cx| dies.bereiche_merken(cx));
                        }
                    });
                },
            )
            .absolute(),
        )
    }

    fn bereiche_merken(&mut self, cx: &mut Context<Self>) {
        self.zieht = false;
        if let Err(fehler) = speichern_in(&self.bereiche, &datei(&datenverzeichnis())) {
            tracing::warn!(%fehler, "Spaltenbreiten nicht gespeichert");
            self.hinweis = Some(format!(
                "Spaltenbreite gilt bis zum Beenden — speichern ging nicht: {fehler}"
            ));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Bereiche, Breiten, LEISTE_MAX, LEISTE_MIN, LEISTE_VORGABE, LESEN_MIN, LISTE_MAX, LISTE_MIN,
        Rand, datei, lesen_aus, speichern_in,
    };

    // `gpui_kit::*` bringt ein Makro `test` mit (siehe main.rs).
    use core::prelude::v1::test;

    fn ordner(name: &str) -> std::path::PathBuf {
        let ordner =
            std::env::temp_dir().join(format!("rustymail-bereiche-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ordner);
        ordner
    }

    #[test]
    fn ohne_datei_steht_alles_wie_vor_dem_ziehen() {
        let bereiche = lesen_aus(&ordner("leer").join("bereiche"));
        assert_eq!(bereiche, Bereiche::default());
        // Die Liste wie bisher: 26 % des Fensters, zwischen 340 und 540.
        assert_eq!(
            bereiche.breiten(1280.0),
            Breiten {
                leiste: LEISTE_VORGABE,
                liste: 340.0
            }
        );
        assert_eq!(bereiche.breiten(1920.0).liste, 499.0);
        assert_eq!(bereiche.breiten(2560.0).liste, 540.0);
    }

    #[test]
    fn breiten_ueberstehen_speichern_und_lesen() {
        let ziel = datei(ordner("rund").join("tief").to_str().expect("utf8"));
        for bereiche in [
            Bereiche {
                leiste: Some(260.0),
                liste: Some(512.0),
            },
            Bereiche {
                leiste: None,
                liste: Some(300.0),
            },
            Bereiche::default(),
        ] {
            speichern_in(&bereiche, &ziel).expect("gespeichert");
            assert_eq!(lesen_aus(&ziel), bereiche);
        }
        assert!(!ziel.with_extension("neu").exists(), "Zwischendatei blieb");
    }

    #[test]
    fn verdorbene_zeilen_kosten_nur_ihren_rand() {
        let ziel = ordner("kaputt").join("bereiche");
        std::fs::create_dir_all(ziel.parent().expect("ordner")).expect("ordner");
        std::fs::write(&ziel, "leiste breit\nliste 420\nliste\nfoo 3\nleiste NaN\n")
            .expect("geschrieben");
        assert_eq!(
            lesen_aus(&ziel),
            Bereiche {
                leiste: None,
                liste: Some(420.0)
            }
        );
    }

    #[test]
    fn ziehen_bleibt_in_den_grenzen() {
        let mut bereiche = Bereiche::default();
        bereiche.ziehen(Rand::Leiste, 50.0, 1920.0);
        assert_eq!(bereiche.leiste, Some(LEISTE_MIN));
        bereiche.ziehen(Rand::Leiste, 900.0, 1920.0);
        assert_eq!(bereiche.leiste, Some(LEISTE_MAX));
        bereiche.ziehen(Rand::Leiste, 300.4, 1920.0);
        assert_eq!(bereiche.leiste, Some(300.0));

        // Die Liste misst ab der Leiste.
        bereiche.ziehen(Rand::Liste, 300.0 + 100.0, 1920.0);
        assert_eq!(bereiche.liste, Some(LISTE_MIN));
        bereiche.ziehen(Rand::Liste, 300.0 + 2000.0, 1920.0);
        assert_eq!(bereiche.liste, Some(LISTE_MAX));
        bereiche.ziehen(Rand::Liste, 300.0 + 450.0, 1920.0);
        assert_eq!(bereiche.liste, Some(450.0));
    }

    #[test]
    fn ziehen_laesst_der_leseansicht_ihren_platz() {
        let mut bereiche = Bereiche::default();
        // 1280: Leiste 232, Liste höchstens 1280 - 400 - 232 = 648.
        bereiche.ziehen(Rand::Liste, 1200.0, 1280.0);
        assert_eq!(bereiche.liste, Some(648.0));
        let breiten = bereiche.breiten(1280.0);
        assert_eq!(1280.0 - breiten.leiste - breiten.liste, LESEN_MIN);
        // Und die Leiste darf die Liste dann nicht verdrängen.
        bereiche.ziehen(Rand::Leiste, 380.0, 1280.0);
        assert_eq!(bereiche.leiste, Some(LEISTE_VORGABE));
        assert_eq!(bereiche.breiten(1280.0).liste, 648.0);
    }

    #[test]
    fn ein_schmales_fenster_kuerzt_beide_anteilig() {
        let bereiche = Bereiche {
            leiste: Some(LEISTE_MAX),
            liste: Some(LISTE_MAX),
        };
        assert_eq!(
            bereiche.breiten(1920.0),
            Breiten {
                leiste: LEISTE_MAX,
                liste: LISTE_MAX
            }
        );
        // 1280: 220 + 420 Spiel, 220 zu viel → je ein gutes Drittel.
        let breiten = bereiche.breiten(1280.0);
        assert_eq!(breiten.leiste + breiten.liste + LESEN_MIN, 1280.0);
        assert!(breiten.leiste > LEISTE_MIN && breiten.liste > LISTE_MIN);
        assert!(breiten.liste - LISTE_MIN > breiten.leiste - LEISTE_MIN);
        // Ganz schmal: beide beim Mindestmaß, nichts darunter.
        assert_eq!(
            bereiche.breiten(700.0),
            Breiten {
                leiste: LEISTE_MIN,
                liste: LISTE_MIN
            }
        );
        // Wieder breit: der Wunsch steht noch.
        assert_eq!(bereiche.breiten(1920.0).liste, LISTE_MAX);
    }

    #[test]
    fn doppelklick_stellt_die_vorgabe_wieder_her() {
        let mut bereiche = Bereiche {
            leiste: Some(300.0),
            liste: Some(500.0),
        };
        bereiche.zuruecksetzen(Rand::Liste);
        assert_eq!(bereiche.liste, None);
        assert_eq!(bereiche.leiste, Some(300.0));
        bereiche.zuruecksetzen(Rand::Leiste);
        assert_eq!(bereiche, Bereiche::default());
    }
}
