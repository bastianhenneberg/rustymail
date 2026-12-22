//! Ein Gespräch als Verlauf (#11760): oben die älteste Nachricht, unten die
//! neueste, verbunden durch eine Linie, die durch die Absenderkreise läuft.
//! Wechselt der Tag, steht eine Zeile mit dem Datum auf der Linie; die
//! Nachrichten tragen dann nur noch die Uhrzeit.
//!
//! Hier steht, WAS in welcher Reihenfolge gezeigt wird und was offen ist —
//! als reine Funktionen, damit es ohne Fenster prüfbar bleibt. `main.rs`
//! zeichnet die Karten selbst und ruft für die Linie `schiene`.

use std::collections::HashSet;
use std::ops::Range;

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::NachrichtAnsicht;

/// Wo die Linie steht: Mitte des Absenderkreises (Rand 32 px + halber Kreis).
pub(crate) const LINIE_X: f32 = 32.0 + crate::AVATAR / 2.0;
/// Wie breit sie ist.
const LINIE_BREITE: f32 = 2.0;
/// Höhe der Tageszeile; die Linie hat dort ihren Punkt in der Mitte.
const TAGESZEILE: f32 = 32.0;

/// Ein Glied des Verlaufs, von oben nach unten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Glied {
    /// Ein neuer Tag beginnt; der Zeitpunkt der ersten Nachricht darin.
    Tag(i64),
    /// Zusammengefasste ältere Nachrichten (Stellen in `nachrichten`).
    Buendel(Range<usize>),
    /// Eine Nachricht, offen oder zu (Stelle in `nachrichten`).
    Karte(usize),
}

/// Die Glieder, wie sie untereinander stehen. `gebuendelt` ist der Bereich,
/// den `buendel` zusammenfasst, oder `None`.
pub(crate) fn glieder(
    nachrichten: &[NachrichtAnsicht],
    gebuendelt: Option<Range<usize>>,
) -> Vec<Glied> {
    let mut glieder = Vec::with_capacity(nachrichten.len() + 4);
    let mut letzter_tag: Option<NaiveDate> = None;
    for (stelle, nachricht) in nachrichten.iter().enumerate() {
        if let Some(bereich) = &gebuendelt
            && bereich.contains(&stelle)
        {
            // Das Bündel steht an der Stelle seiner ersten Nachricht. Den
            // Tag der letzten darin merken: Nach dem Bündel beginnt nur
            // dann ein neuer, wenn er wirklich wechselt.
            if stelle == bereich.start {
                glieder.push(Glied::Buendel(bereich.clone()));
            }
            letzter_tag = tag(nachricht.gesendet_am).or(letzter_tag);
            continue;
        }
        let heute = tag(nachricht.gesendet_am);
        if heute.is_some() && heute != letzter_tag {
            glieder.push(Glied::Tag(nachricht.gesendet_am));
        }
        letzter_tag = heute.or(letzter_tag);
        glieder.push(Glied::Karte(stelle));
    }
    glieder
}

/// Was beim Öffnen offen ist: die neueste und die ungelesenen Nachrichten,
/// dazu, was jemand schon aufgeklappt hat und noch da ist. Was man kennt,
/// ist eine Zeile; was neu ist, liest man (Bastian, 19.12.2026).
pub(crate) fn offen_beim_oeffnen(
    nachrichten: &[NachrichtAnsicht],
    bisher: &HashSet<String>,
) -> HashSet<String> {
    let mut offen: HashSet<String> = bisher
        .iter()
        .filter(|id| nachrichten.iter().any(|nachricht| &nachricht.id == *id))
        .cloned()
        .collect();
    if let Some(neueste) = nachrichten.last() {
        offen.insert(neueste.id.clone());
    }
    offen.extend(
        nachrichten
            .iter()
            .filter(|nachricht| nachricht.ungelesen)
            .map(|nachricht| nachricht.id.clone()),
    );
    offen
}

/// Wohin die Ansicht beim Öffnen rollt (Stelle in `glieder`): zur ersten
/// ungelesenen Nachricht, sonst zur neuesten — dort, wo man weiterliest.
/// Steht direkt darüber ihr Tag, zu dem, damit das Datum mit im Bild ist.
pub(crate) fn bildlaufziel(nachrichten: &[NachrichtAnsicht], glieder: &[Glied]) -> Option<usize> {
    let ziel = nachrichten
        .iter()
        .position(|nachricht| nachricht.ungelesen)
        .or_else(|| nachrichten.len().checked_sub(1))?;
    let stelle = glieder
        .iter()
        .position(|glied| *glied == Glied::Karte(ziel))?;
    Some(match stelle.checked_sub(1).map(|davor| &glieder[davor]) {
        Some(Glied::Tag(_)) => stelle - 1,
        _ => stelle,
    })
}

fn tag(millisekunden: i64) -> Option<NaiveDate> {
    Local
        .timestamp_millis_opt(millisekunden)
        .single()
        .map(|zeit| zeit.date_naive())
}

/// „Heute“, „Gestern“, „Montag, 21. Dezember“; in einem anderen Jahr mit
/// Jahreszahl.
pub(crate) fn tagesname(millisekunden: i64) -> String {
    let Some(datum) = tag(millisekunden) else {
        return String::new();
    };
    tagesname_am(datum, Local::now().date_naive())
}

fn tagesname_am(datum: NaiveDate, heute: NaiveDate) -> String {
    if datum == heute {
        return "Heute".into();
    }
    if heute.pred_opt() == Some(datum) {
        return "Gestern".into();
    }
    const WOCHENTAGE: [&str; 7] = [
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
        "Sonntag",
    ];
    const MONATE: [&str; 12] = [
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
    ];
    let wochentag = WOCHENTAGE[datum.weekday().num_days_from_monday() as usize];
    let monat = MONATE[datum.month0() as usize];
    if datum.year() == heute.year() {
        format!("{wochentag}, {}. {monat}", datum.day())
    } else {
        format!("{wochentag}, {}. {monat} {}", datum.day(), datum.year())
    }
}

/// Nur die Uhrzeit — das Datum steht in der Tageszeile darüber.
pub(crate) fn uhrzeit(millisekunden: i64) -> String {
    Local
        .timestamp_millis_opt(millisekunden)
        .single()
        .map(|zeit| zeit.format("%H:%M").to_string())
        .unwrap_or_default()
}

/// Die Linie hinter einem Glied: von oben bis zur Mitte des Kreises
/// (`mitte`, von oben gemessen) und von dort bis unten. Am ersten Glied
/// fehlt das obere Stück, am letzten das untere. Sie liegt unter dem Inhalt;
/// der Kreis deckt sie zu und wird so zum Punkt auf der Linie.
pub(crate) fn schiene(
    glied: Div,
    mitte: f32,
    oben: bool,
    unten: bool,
    farbe: impl Into<Hsla>,
) -> Div {
    let farbe = farbe.into();
    let stueck = || {
        div()
            .absolute()
            .left(px(LINIE_X - LINIE_BREITE / 2.0))
            .w(px(LINIE_BREITE))
            .bg(farbe)
    };
    // Die Kinder des Glieds kommen nach der Linie und malen über sie.
    div()
        .relative()
        .when(oben, |rahmen| rahmen.child(stueck().top_0().h(px(mitte))))
        .when(unten, |rahmen| {
            rahmen.child(stueck().top(px(mitte)).bottom_0())
        })
        .child(glied)
}

/// Die Zeile eines neuen Tages: ein Punkt auf der Linie, daneben das Datum
/// in der Spalte, in der die Namen stehen.
pub(crate) fn tageszeile(millisekunden: i64, cx: &App) -> Div {
    let theme = cx.theme();
    h_flex()
        .h(px(TAGESZEILE))
        .items_center()
        .child(
            div()
                .w(px(LINIE_X + 12.0 + crate::AVATAR / 2.0))
                .flex_shrink_0()
                .flex()
                .child(
                    div()
                        .ml(px(LINIE_X - 4.0))
                        .size(px(8.0))
                        .rounded_full()
                        .border_2()
                        .border_color(theme.muted_foreground.opacity(0.6))
                        .bg(theme.background),
                ),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(tagesname(millisekunden)),
        )
}

/// Wo die Linie an einer Tageszeile ihren Punkt hat.
pub(crate) const TAGESZEILE_MITTE: f32 = TAGESZEILE / 2.0;

#[cfg(test)]
mod tests {
    use super::*;
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
    use core::prelude::v1::test;
    use mail_core::Adresse;

    /// `stunde` Uhr UTC am `tag` im Dezember. Um die Mittagszeit, damit
    /// jede Zeitzone denselben Tag sieht.
    fn am(tag: u32, stunde: u32) -> i64 {
        NaiveDate::from_ymd_opt(2026, 12, tag)
            .and_then(|datum| datum.and_hms_opt(stunde, 0, 0))
            .expect("Zeitpunkt")
            .and_utc()
            .timestamp_millis()
    }

    fn nachricht(id: &str, gesendet_am: i64, ungelesen: bool) -> NachrichtAnsicht {
        NachrichtAnsicht {
            id: id.to_owned(),
            thread_id: "t".into(),
            betreff: "Angebot".into(),
            von: Adresse {
                name: None,
                adresse: "a@beispiel.de".into(),
            },
            an: Vec::new(),
            kopie: Vec::new(),
            blindkopie: Vec::new(),
            gesendet_am,
            ungelesen,
            koerper: mail_core::Koerper::Text {
                inhalt: String::new(),
            },
            anhaenge: Vec::new(),
            von_mir: false,
            antwort_auf: None,
            faltung: None,
        }
    }

    fn menge(kennungen: &[&str]) -> HashSet<String> {
        kennungen.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn ein_neuer_tag_bekommt_eine_zeile_derselbe_nicht() {
        let faden = [
            nachricht("1", am(20, 12), false),
            nachricht("2", am(20, 13), false),
            nachricht("3", am(21, 12), false),
        ];
        assert_eq!(
            glieder(&faden, None),
            [
                Glied::Tag(am(20, 12)),
                Glied::Karte(0),
                Glied::Karte(1),
                Glied::Tag(am(21, 12)),
                Glied::Karte(2),
            ]
        );
    }

    /// Das Bündel verschluckt auch die Tage darin. Danach steht ein Tag nur,
    /// wenn er sich von dem der letzten gebündelten Nachricht unterscheidet.
    #[test]
    fn nach_dem_buendel_zaehlt_der_tag_der_letzten_darin() {
        let faden = [
            nachricht("1", am(18, 12), false),
            nachricht("2", am(19, 12), false),
            nachricht("3", am(20, 12), false),
            nachricht("4", am(20, 13), false),
            nachricht("5", am(21, 12), false),
        ];
        assert_eq!(
            glieder(&faden, Some(1..3)),
            [
                Glied::Tag(am(18, 12)),
                Glied::Karte(0),
                Glied::Buendel(1..3),
                Glied::Karte(3),
                Glied::Tag(am(21, 12)),
                Glied::Karte(4),
            ]
        );
    }

    /// Die Reihenfolge bleibt die des Kerns: älteste oben, neueste unten.
    #[test]
    fn die_karten_stehen_in_der_reihenfolge_des_kerns() {
        let faden: Vec<_> = (0u32..6)
            .map(|stelle| nachricht(&stelle.to_string(), am(15 + stelle, 12), false))
            .collect();
        let karten: Vec<usize> = glieder(&faden, None)
            .into_iter()
            .filter_map(|glied| match glied {
                Glied::Karte(stelle) => Some(stelle),
                _ => None,
            })
            .collect();
        assert_eq!(karten, [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn offen_sind_die_neueste_und_die_ungelesenen() {
        let faden = [
            nachricht("1", am(20, 12), false),
            nachricht("2", am(20, 13), true),
            nachricht("3", am(20, 14), false),
            nachricht("4", am(20, 15), false),
        ];
        assert_eq!(
            offen_beim_oeffnen(&faden, &HashSet::new()),
            menge(&["2", "4"])
        );
    }

    /// Was jemand aufgeklappt hat, bleibt offen; was es nicht mehr gibt,
    /// fällt heraus.
    #[test]
    fn aufgeklapptes_bleibt_verschwundenes_faellt_raus() {
        let faden = [
            nachricht("1", am(20, 12), false),
            nachricht("2", am(20, 13), false),
        ];
        assert_eq!(
            offen_beim_oeffnen(&faden, &menge(&["1", "weg"])),
            menge(&["1", "2"])
        );
        assert!(offen_beim_oeffnen(&[], &menge(&["weg"])).is_empty());
    }

    #[test]
    fn gerollt_wird_zur_ersten_ungelesenen_samt_ihrem_tag() {
        let faden = [
            nachricht("1", am(19, 12), false),
            nachricht("2", am(20, 12), true),
            nachricht("3", am(20, 13), true),
        ];
        let glieder = glieder(&faden, None);
        // Tag 19 · 1 · Tag 20 · 2 · 3
        assert_eq!(bildlaufziel(&faden, &glieder), Some(2));
    }

    #[test]
    fn ohne_ungelesene_wird_zur_neuesten_gerollt() {
        let faden = [
            nachricht("1", am(20, 12), false),
            nachricht("2", am(20, 13), false),
            nachricht("3", am(20, 14), false),
        ];
        let glieder = glieder(&faden, None);
        // Am selben Tag steht kein Tag direkt darüber: die Karte selbst.
        assert_eq!(bildlaufziel(&faden, &glieder), Some(3));
        assert_eq!(bildlaufziel(&[], &[]), None);
    }

    #[test]
    fn tage_heissen_wie_man_sie_sagt() {
        let heute = NaiveDate::from_ymd_opt(2026, 12, 22).expect("Datum");
        let tag = |j, m, t| NaiveDate::from_ymd_opt(j, m, t).expect("Datum");
        assert_eq!(tagesname_am(tag(2026, 12, 22), heute), "Heute");
        assert_eq!(tagesname_am(tag(2026, 12, 21), heute), "Gestern");
        assert_eq!(
            tagesname_am(tag(2026, 12, 20), heute),
            "Sonntag, 20. Dezember"
        );
        assert_eq!(tagesname_am(tag(2026, 3, 2), heute), "Montag, 2. März");
        assert_eq!(
            tagesname_am(tag(2025, 12, 31), heute),
            "Mittwoch, 31. Dezember 2025"
        );
    }
}
