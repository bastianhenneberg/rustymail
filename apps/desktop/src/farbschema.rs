//! Das Farbschema der Oberfläche (#11628): „Standard“, die Farben aus
//! [`crate::farben_setzen`], oder „Bienenstock“, Honig als Akzent. Jedes gibt
//! es hell und dunkel; welches von beiden gilt, entscheidet weiter
//! [`crate::Farbmodus`].
//!
//! Die Farben von „Bienenstock“ stehen nur in `farben/bienenstock.json`, im
//! Theme-Format von gpui-component. Der Desktop liest die Datei selbst; die
//! Werte für iOS und Android erzeugen die Tests
//! `swift_werte_passen_zur_farbtabelle` und `kotlin_werte_passen_zur_farbtabelle`.
//!
//! Wie die Darstellung Sache des Geräts: ein Wort in einer Datei neben der
//! Datenbank, keine Wanderung.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode, ThemeRegistry};
use gpui_kit::{App, Hsla};

const FARBTABELLE: &str = include_str!("../../../farben/bienenstock.json");
const BIENENSTOCK_HELL: &str = "Bienenstock Hell";
const BIENENSTOCK_DUNKEL: &str = "Bienenstock Dunkel";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Farbschema {
    /// Vorgabe: Nach einem Update sieht niemand ungefragt andere Farben.
    #[default]
    Standard,
    Bienenstock,
}

impl Farbschema {
    pub(crate) const ALLE: [(Farbschema, &'static str); 2] = [
        (Farbschema::Standard, "Standard"),
        (Farbschema::Bienenstock, "Bienenstock"),
    ];

    fn wort(self) -> &'static str {
        match self {
            Farbschema::Standard => "standard",
            Farbschema::Bienenstock => "bienenstock",
        }
    }

    pub(crate) fn datei(datenverzeichnis: &str) -> PathBuf {
        Path::new(datenverzeichnis).join("farbschema")
    }

    /// Keine Datei (erster Start) oder Unbekanntes heisst: „Standard“.
    pub(crate) fn lesen_aus(ziel: &Path) -> Self {
        match std::fs::read_to_string(ziel) {
            Ok(inhalt) if inhalt.trim() == "bienenstock" => Farbschema::Bienenstock,
            _ => Farbschema::Standard,
        }
    }

    /// Schreibt über eine Zwischendatei: Bricht das Schreiben ab, bleibt die
    /// alte Wahl stehen statt einer halben.
    pub(crate) fn speichern_in(self, ziel: &Path) -> std::io::Result<()> {
        if let Some(ordner) = ziel.parent() {
            std::fs::create_dir_all(ordner)?;
        }
        let zwischen = ziel.with_extension("neu");
        std::fs::write(&zwischen, format!("{}\n", self.wort()))?;
        std::fs::rename(zwischen, ziel)
    }

    /// Schaltet die ganze App um, ohne Neustart.
    ///
    /// Immer zuerst die Vorgabe von gpui-kit: `apply_config` trägt ein
    /// Schema als helles oder dunkles Theme ein, und `Theme::change` lüde
    /// beim nächsten Wechsel dieses statt der Vorgabe. Danach, in einem
    /// zweiten Schritt, die eigenen Farben — ein Moduswechsel überschriebe
    /// Farben aus demselben Schritt.
    pub(crate) fn anwenden(self, modus: ThemeMode, cx: &mut App) {
        let hell = ThemeRegistry::global(cx).default_light_theme().clone();
        let dunkel = ThemeRegistry::global(cx).default_dark_theme().clone();
        let theme = Theme::global_mut(cx);
        theme.light_theme = hell;
        theme.dark_theme = dunkel;
        Theme::change(modus, None, cx);

        let eigenes = match self {
            Farbschema::Standard => None,
            Farbschema::Bienenstock => bienenstock(modus),
        };
        match eigenes {
            Some(eigenes) => Theme::update(cx, |theme| theme.apply_config(&eigenes)),
            None => crate::farben_setzen(modus, cx),
        }
    }
}

/// Über eine EIGENE `ThemeRegistry`, nicht über die globale: Deren
/// Beobachter ruft nach jeder Änderung `Theme::change` auf und nähme damit
/// die Farben von „Standard“ wieder weg.
fn bienenstock(modus: ThemeMode) -> Option<Rc<ThemeConfig>> {
    let mut tabelle = ThemeRegistry::default();
    if let Err(fehler) = tabelle.load_themes_from_str(FARBTABELLE) {
        tracing::error!(%fehler, "Farbtabelle „Bienenstock“ nicht lesbar");
        return None;
    }
    let name = match modus {
        ThemeMode::Light => BIENENSTOCK_HELL,
        ThemeMode::Dark => BIENENSTOCK_DUNKEL,
    };
    tabelle.themes().get(name).cloned()
}

fn ist_bienenstock(theme: &Theme) -> bool {
    matches!(
        theme.theme_name().as_ref(),
        BIENENSTOCK_HELL | BIENENSTOCK_DUNKEL
    )
}

/// Der Akzent als Schrift oder Symbol: das Symbol des aktiven Ordners, die
/// Uhrzeit ungelesener Mails. In „Standard“ ist das das Blau der Verweise; in
/// „Bienenstock“ sind Verweise blau und der Akzent Honig, im Hellen dunkles
/// Gold — Honig auf Weiss hat nur 1,7:1.
pub(crate) fn akzentschrift(theme: &Theme) -> Hsla {
    if ist_bienenstock(theme) {
        theme.list_highlight_foreground
    } else {
        theme.link
    }
}

/// Wie viele Mails ungelesen sind: in „Bienenstock“ hervorgehoben, in
/// „Standard“ gedämpft wie bisher.
pub(crate) fn zahl_ungelesen(theme: &Theme) -> Hsla {
    if ist_bienenstock(theme) {
        theme.list_highlight_foreground
    } else {
        theme.muted_foreground
    }
}

/// Die Schrift eines Suchtreffers auf seiner getönten Fläche. In
/// „Bienenstock“ die volle Schriftfarbe: Im Ausschnitt ist der Text gedämpft,
/// und gedämpft hält er dort den Kontrast nicht. In „Standard“ wie bisher die
/// des umgebenden Textes.
pub(crate) fn trefferschrift(theme: &Theme) -> Option<Hsla> {
    ist_bienenstock(theme).then_some(theme.foreground)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use gpui_kit::Rgba;

    const MODI: [ThemeMode; 2] = [ThemeMode::Light, ThemeMode::Dark];

    fn theme(modus: ThemeMode) -> Theme {
        let mut theme = Theme::default();
        theme.apply_config(&bienenstock(modus).expect("Satz in der Farbtabelle"));
        theme
    }

    #[test]
    fn wahl_uebersteht_speichern_und_lesen() {
        let ordner =
            std::env::temp_dir().join(format!("rustymail-farbschema-{}", std::process::id()));
        let datei = Farbschema::datei(ordner.to_str().unwrap());
        assert_eq!(Farbschema::lesen_aus(&datei), Farbschema::Standard);
        for (schema, _) in Farbschema::ALLE {
            schema.speichern_in(&datei).unwrap();
            assert_eq!(Farbschema::lesen_aus(&datei), schema);
        }
        std::fs::write(&datei, "kaputt").unwrap();
        assert_eq!(Farbschema::lesen_aus(&datei), Farbschema::Standard);
        std::fs::remove_dir_all(&ordner).unwrap();
    }

    /// Beide Sätze nennen dieselben Rollen, und jeder Wert ist eine Farbe.
    /// Eine falsch geschriebene Farbe ersetzte das Kit still durch seine
    /// Vorgabe.
    #[test]
    fn farbtabelle_ist_in_beiden_saetzen_vollstaendig() {
        let mut rollen = Vec::new();
        for modus in MODI {
            assert_eq!(theme(modus).mode, modus);
            let satz = satz(modus);
            for (rolle, wert) in &satz {
                assert!(farbe(wert).is_some(), "{modus:?} {rolle}: {wert}");
            }
            rollen.push(satz.into_iter().map(|(rolle, _)| rolle).collect::<Vec<_>>());
        }
        assert!(rollen[0].len() > 40);
        assert_eq!(rollen[0], rollen[1]);
    }

    /// WCAG AA: Text 4,5:1, Zeichen und Linien der Auswahl 3:1 — auf jeder
    /// Fläche, auf der sie stehen.
    #[test]
    fn bienenstock_haelt_den_kontrast() {
        for modus in MODI {
            let t = theme(modus);
            let aktiv = |grund: Hsla| grund.blend(t.list_active);
            let flaechen = [
                ("Grund", t.background),
                ("Seitenleiste", t.sidebar),
                ("Fläche", t.secondary),
                ("Menü", t.popover),
                ("Zeile unter dem Zeiger", t.list_hover),
                ("aktiv auf Grund", aktiv(t.background)),
                ("aktiv auf Seitenleiste", aktiv(t.sidebar)),
            ];
            let schriften = [
                ("Text", t.foreground),
                ("gedämpft", t.muted_foreground),
                ("Akzent", akzentschrift(&t)),
                ("Verweis", t.link),
                ("Warnung", t.warning),
                ("Erfolg", t.success),
            ];
            let mut paare = Vec::new();
            for (schrift, vorn) in schriften {
                for (flaeche, hinten) in flaechen {
                    paare.push((format!("{schrift} auf {flaeche}"), vorn, hinten, 4.5));
                }
            }
            for (flaeche, hinten) in [
                ("Grund", t.background),
                ("Fläche", t.secondary),
                ("rotem Grund", t.background.blend(t.danger.opacity(0.12))),
                ("rotem Knopf", t.background.blend(t.button_danger)),
            ] {
                paare.push((format!("Fehler auf {flaeche}"), t.danger, hinten, 4.5));
            }
            for (zustand, hinten) in [
                ("", t.primary),
                (" unter dem Zeiger", t.primary_hover),
                (" gedrückt", t.primary_active),
            ] {
                let name = format!("Hauptknopf{zustand}");
                paare.push((name, t.primary_foreground, hinten, 4.5));
            }
            paare.push((
                "gewählte Einstellung".into(),
                t.secondary_foreground,
                t.secondary_active,
                4.5,
            ));
            // Ohne eigene Farbe stünde der Treffer im Ausschnitt gedämpft da.
            let treffer = trefferschrift(&t).unwrap_or(t.muted_foreground);
            for (zeile, hinten) in [("", t.background), (", offene Zeile", aktiv(t.background))] {
                let grund = hinten.blend(t.warning.opacity(0.28));
                paare.push((format!("Suchtreffer{zeile}"), treffer, grund, 4.5));
            }
            let markiert = t.background.blend(t.selection);
            paare.push(("markierter Text".into(), t.foreground, markiert, 4.5));
            for (flaeche, hinten) in flaechen {
                let name = format!("Punkt und Rand auf {flaeche}");
                paare.push((name, t.list_active_border, hinten, 3.0));
            }

            for (name, vorn, hinten, mindestens) in paare {
                let wert = kontrast(vorn, hinten);
                println!("{modus:?} | {name} | {wert:.2}");
                assert!(wert >= mindestens, "{modus:?} {name}: {wert:.2}");
            }
        }
    }

    /// Der Kreis vor einer Mailzeile auf allem, worauf er steht, in allen vier
    /// Fassungen. Seine Schrift prüft der Kern; hier geht es um die Fläche
    /// (WCAG 1.4.11, 3:1 auf dem Grund der Liste). Auf der gewählten Zeile
    /// wird nur gemessen: Dort trägt die Schrift die Auskunft.
    #[cfg(target_os = "linux")]
    #[test]
    fn absenderkreis_hebt_sich_in_jedem_farbschema_ab() {
        use std::cell::Cell;

        let fertig = Rc::new(Cell::new(false));
        let gelaufen = fertig.clone();
        gpui_kit::platform::headless().run(move |cx| {
            gpui_kit::init(cx);
            for (schema, name) in Farbschema::ALLE {
                for modus in MODI {
                    schema.anwenden(modus, cx);
                    let t = Theme::global(cx);
                    let schlechtester = |grund: Hsla| {
                        mail_core::SenderAvatar::PALETTE
                            .map(|farbe| kontrast(gpui_kit::rgb(farbe).into(), grund))
                            .into_iter()
                            .fold(f32::MAX, f32::min)
                    };
                    let grund = schlechtester(t.background);
                    let zeiger = schlechtester(t.list_hover);
                    let aktiv = schlechtester(t.background.blend(t.list_active));
                    println!(
                        "{name} {modus:?}: Grund {grund:.2}, Zeiger {zeiger:.2}, gewählt {aktiv:.2}"
                    );
                    assert!(grund >= 3.0, "{name} {modus:?}: {grund:.2}");
                }
            }
            gelaufen.set(true);
            cx.spawn(async move |cx| cx.update(|cx| cx.quit())).detach();
        });
        assert!(fertig.get(), "die App lief nicht");
    }

    /// Umschalten in der laufenden App, in jede Richtung: Danach gelten genau
    /// die Farben der Wahl, ohne Rest vom Schema davor. GPUI läuft dafür ohne
    /// Anzeige.
    #[cfg(target_os = "linux")]
    #[test]
    fn umschalten_wirkt_sofort_und_laesst_nichts_zurueck() {
        use std::cell::Cell;

        let fertig = Rc::new(Cell::new(false));
        let gelaufen = fertig.clone();
        gpui_kit::platform::headless().run(move |cx| {
            gpui_kit::init(cx);
            let farben = |cx: &App| {
                let theme = Theme::global(cx);
                format!("{:?}{:?}", theme.colors, theme.tokens)
            };
            let alle: Vec<_> = Farbschema::ALLE
                .into_iter()
                .flat_map(|(schema, _)| MODI.map(|modus| (schema, modus)))
                .collect();
            let frisch: Vec<_> = alle
                .iter()
                .map(|(schema, modus)| {
                    schema.anwenden(*modus, cx);
                    let theme = Theme::global(cx);
                    assert_eq!(theme.mode, *modus);
                    assert_eq!(ist_bienenstock(theme), *schema == Farbschema::Bienenstock);
                    farben(cx)
                })
                .collect();
            for (stelle, bild) in frisch.iter().enumerate() {
                assert!(!frisch[..stelle].contains(bild), "zwei Schemata gleich");
            }
            for (vorher, vorher_modus) in &alle {
                for (stelle, (schema, modus)) in alle.iter().enumerate() {
                    vorher.anwenden(*vorher_modus, cx);
                    schema.anwenden(*modus, cx);
                    assert!(
                        farben(cx) == frisch[stelle],
                        "{vorher:?} {vorher_modus:?} → {schema:?} {modus:?}"
                    );
                }
            }
            gelaufen.set(true);
            // Erst aus der Schleife heraus: Sie läuft hier noch nicht, und
            // ein Beenden davor verhallt.
            cx.spawn(async move |cx| cx.update(|cx| cx.quit())).detach();
        });
        assert!(fertig.get(), "die App lief nicht");
    }

    /// Die Swift-Werte sind aus der Farbtabelle erzeugt. Neu schreiben:
    /// `FARBEN_SCHREIBEN=1 cargo test -p rustymail-desktop swift_werte`.
    #[test]
    fn swift_werte_passen_zur_farbtabelle() {
        erzeugte_datei_pruefen("ios/RustyMail/Oberflaeche/Bienenstock.swift", &swift());
    }

    /// Dasselbe für Android:
    /// `FARBEN_SCHREIBEN=1 cargo test -p rustymail-desktop kotlin_werte`.
    #[test]
    fn kotlin_werte_passen_zur_farbtabelle() {
        erzeugte_datei_pruefen(
            "android/app/src/main/java/de/rustymail/app/ui/Bienenstock.kt",
            &kotlin(),
        );
    }

    /// Compose erwartet die Deckkraft vorn, die Farbtabelle hat sie hinten.
    #[test]
    fn kotlin_werte_haben_die_deckkraft_vorn() {
        let text = kotlin();
        assert!(text.contains("honig = Color(0xFFFABE00)"));
        assert!(text.contains("auswahl = Color(0x24FABE00)"));
    }

    /// Vergleicht eine erzeugte Datei unter `apps/` mit dem, was die
    /// Farbtabelle ergibt; mit `FARBEN_SCHREIBEN` schreibt es sie vorher neu.
    fn erzeugte_datei_pruefen(datei: &str, soll: &str) {
        let ziel = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(datei);
        if std::env::var_os("FARBEN_SCHREIBEN").is_some() {
            std::fs::write(&ziel, soll).unwrap();
        }
        let ist = std::fs::read_to_string(&ziel).unwrap_or_default();
        assert!(
            ist.replace("\r\n", "\n") == soll,
            "{datei} passt nicht zu farben/bienenstock.json — \
             mit FARBEN_SCHREIBEN=1 neu erzeugen"
        );
    }

    /// Die Rollen, die auch eine App auf dem Telefon braucht, mit ihrem
    /// Schlüssel in der Farbtabelle.
    const ROLLEN: [(&str, &str, &str); 17] = [
        ("grund", "background", "Hintergrund der Listen und der Mail"),
        ("flaeche", "secondary.background", "Abgesetzte Flächen"),
        ("text", "foreground", "Text"),
        (
            "gedaempft",
            "muted.foreground",
            "Nebensächliches: Zeiten, Hinweise",
        ),
        ("linie", "border", "Trennlinien"),
        (
            "honig",
            "primary.background",
            "Hauptknöpfe — nur als Fläche",
        ),
        ("aufHonig", "primary.foreground", "Schrift auf Honig"),
        (
            "akzentschrift",
            "list.highlight.foreground",
            "Akzent als Schrift oder Symbol",
        ),
        ("ungelesen", "list.active.border", "Punkt ungelesener Mails"),
        ("auswahl", "list.active.background", "Gewählte Zeile"),
        ("verweis", "link", "Verweise"),
        ("fehler", "danger.background", "Fehler, als Schrift"),
        (
            "warnung",
            "warning.background",
            "Stern, Schlummern, Warnung",
        ),
        ("erfolg", "success.background", "Erfolg, als Schrift"),
        ("markierung", "selection.background", "Markierter Text"),
        ("marke", "caret", "Schreibmarke"),
        (
            "unterZeiger",
            "list.hover.background",
            "Zeile unter dem Finger",
        ),
    ];

    fn swift() -> String {
        let (hell, dunkel) = (satz(ThemeMode::Light), satz(ThemeMode::Dark));
        let wert = |satz: &[(String, String)], schluessel: &str| {
            let [r, g, b, a] = wert(satz, schluessel);
            format!("0x{r:02X}{g:02X}{b:02X}{a:02X}")
        };
        let mut text = String::from(
            "// Erzeugt aus farben/bienenstock.json — nicht von Hand ändern.\n\
             // Neu: FARBEN_SCHREIBEN=1 cargo test -p rustymail-desktop swift_werte\n\n\
             import SwiftUI\n\
             import UIKit\n\n\
             /// Das Farbschema „Bienenstock“, hell und dunkel.\n\
             enum Bienenstock {\n",
        );
        for (name, schluessel, zweck) in ROLLEN {
            text.push_str(&format!(
                "    /// {zweck}.\n    static let {name} = farbe(hell: {}, dunkel: {})\n",
                wert(&hell, schluessel),
                wert(&dunkel, schluessel)
            ));
        }
        text.push_str(
            "\n    /// Werte als RRGGBBAA. Folgt hell und dunkel von selbst.\n\
             \x20   private static func farbe(hell: UInt32, dunkel: UInt32) -> Color {\n\
             \x20       Color(uiColor: UIColor { merkmale in\n\
             \x20           let wert = merkmale.userInterfaceStyle == .dark ? dunkel : hell\n\
             \x20           return UIColor(\n\
             \x20               red: CGFloat((wert >> 24) & 0xFF) / 255,\n\
             \x20               green: CGFloat((wert >> 16) & 0xFF) / 255,\n\
             \x20               blue: CGFloat((wert >> 8) & 0xFF) / 255,\n\
             \x20               alpha: CGFloat(wert & 0xFF) / 255\n\
             \x20           )\n\
             \x20       })\n\
             \x20   }\n\
             }\n",
        );
        text
    }

    fn kotlin() -> String {
        let mut text = String::from(
            "// Erzeugt aus farben/bienenstock.json — nicht von Hand ändern.\n\
             // Neu: FARBEN_SCHREIBEN=1 cargo test -p rustymail-desktop kotlin_werte\n\n\
             package de.rustymail.app.ui\n\n\
             import androidx.compose.ui.graphics.Color\n\n\
             /** Die Farben des Farbschemas „Bienenstock“, hell oder dunkel. */\n\
             internal data class Bienenstock(\n",
        );
        for (name, _, zweck) in ROLLEN {
            text.push_str(&format!("    /** {zweck}. */\n    val {name}: Color,\n"));
        }
        text.push_str(") {\n    companion object {\n");
        for (stelle, (name, modus)) in [("Hell", ThemeMode::Light), ("Dunkel", ThemeMode::Dark)]
            .into_iter()
            .enumerate()
        {
            let satz = satz(modus);
            if stelle > 0 {
                text.push('\n');
            }
            text.push_str(&format!("        val {name} =\n            Bienenstock(\n"));
            for (rolle, schluessel, _) in ROLLEN {
                let [r, g, b, a] = wert(&satz, schluessel);
                text.push_str(&format!(
                    "                {rolle} = Color(0x{a:02X}{r:02X}{g:02X}{b:02X}),\n"
                ));
            }
            text.push_str("            )\n");
        }
        text.push_str("    }\n}\n");
        text
    }

    fn wert(satz: &[(String, String)], schluessel: &str) -> [u8; 4] {
        let (_, wert) = satz
            .iter()
            .find(|(rolle, _)| rolle == schluessel)
            .unwrap_or_else(|| panic!("{schluessel} fehlt in der Farbtabelle"));
        farbe(wert).unwrap()
    }

    /// Die Farben eines Satzes, wie sie in der Datei stehen. Von Hand
    /// gelesen: Das Kit gibt seine Schlüssel nicht heraus, und ein
    /// JSON-Leser nur dafür wäre eine Abhängigkeit mehr.
    fn satz(modus: ThemeMode) -> Vec<(String, String)> {
        let name = match modus {
            ThemeMode::Light => BIENENSTOCK_HELL,
            ThemeMode::Dark => BIENENSTOCK_DUNKEL,
        };
        let (_, rest) = FARBTABELLE.split_once(&format!("\"{name}\"")).unwrap();
        let (_, farben) = rest.split_once("\"colors\": {").unwrap();
        let (farben, _) = farben.split_once('}').unwrap();
        farben
            .lines()
            .filter_map(|zeile| zeile.trim().trim_end_matches(',').split_once(": "))
            .map(|(rolle, wert)| {
                let ohne = |text: &str| text.trim_matches('"').to_owned();
                (ohne(rolle), ohne(wert))
            })
            .collect()
    }

    /// `#RRGGBB` oder `#RRGGBBAA`.
    fn farbe(wert: &str) -> Option<[u8; 4]> {
        let ziffern = wert.strip_prefix('#')?;
        let zahl = u32::from_str_radix(ziffern, 16).ok()?;
        match ziffern.len() {
            6 => Some((zahl << 8 | 0xFF).to_be_bytes()),
            8 => Some(zahl.to_be_bytes()),
            _ => None,
        }
    }

    fn kontrast(vorn: Hsla, hinten: Hsla) -> f32 {
        let helligkeit = |farbe: Hsla| {
            let Rgba { r, g, b, .. } = farbe.into();
            let linear = |wert: f32| {
                if wert <= 0.04045 {
                    wert / 12.92
                } else {
                    ((wert + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        };
        let (a, b) = (helligkeit(vorn), helligkeit(hinten));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}
