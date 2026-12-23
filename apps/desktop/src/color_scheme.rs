//! Das Farbschema der Oberfläche (#11628): „Standard“, die Farben aus
//! [`crate::set_colors`], oder „Bienenstock“, Honig als Akzent. Jedes gibt
//! es hell und dunkel; welches von beiden gilt, entscheidet weiter
//! [`crate::ColorMode`].
//!
//! Die Farben von „Bienenstock“ stehen nur in `colors/beehive.json`, im
//! Theme-Format von gpui-component. Der Desktop liest die Datei selbst; die
//! Werte für iOS und Android erzeugen die Tests
//! `swift_values_match_the_color_table` und `kotlin_values_match_the_color_table`.
//!
//! Wie die Darstellung Sache des Geräts: ein Wort in einer Datei neben der
//! Datenbank, keine Wanderung.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode, ThemeRegistry};
use gpui_kit::{App, Hsla};

const COLOR_TABLE: &str = include_str!("../../../farben/bienenstock.json");
const BEEHIVE_LIGHT: &str = "Bienenstock Hell";
const BEEHIVE_DARK: &str = "Bienenstock Dunkel";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ColorScheme {
    /// Vorgabe: Nach einem Update sieht niemand ungefragt andere Farben.
    #[default]
    Standard,
    Beehive,
}

impl ColorScheme {
    pub(crate) const ALL: [(ColorScheme, &'static str); 2] = [
        (ColorScheme::Standard, "Standard"),
        (ColorScheme::Beehive, "Bienenstock"),
    ];

    fn word(self) -> &'static str {
        match self {
            ColorScheme::Standard => "standard",
            ColorScheme::Beehive => "bienenstock",
        }
    }

    pub(crate) fn file(data_dir: &str) -> PathBuf {
        Path::new(data_dir).join("farbschema")
    }

    /// Keine Datei (erster Start) oder Unbekanntes heisst: „Standard“.
    pub(crate) fn read_from(target: &Path) -> Self {
        match std::fs::read_to_string(target) {
            Ok(content) if content.trim() == "bienenstock" => ColorScheme::Beehive,
            _ => ColorScheme::Standard,
        }
    }

    /// Schreibt über eine Zwischendatei: Bricht das Schreiben ab, bleibt die
    /// alte Wahl stehen statt einer halben.
    pub(crate) fn save_to(self, target: &Path) -> std::io::Result<()> {
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temporary = target.with_extension("neu");
        std::fs::write(&temporary, format!("{}\n", self.word()))?;
        std::fs::rename(temporary, target)
    }

    /// Schaltet die ganze App um, ohne Neustart.
    ///
    /// Immer zuerst die Vorgabe von gpui-kit: `apply_config` trägt ein
    /// Schema als helles oder dunkles Theme ein, und `Theme::change` lüde
    /// beim nächsten Wechsel dieses statt der Vorgabe. Danach, in einem
    /// zweiten Schritt, die eigenen Farben — ein Moduswechsel überschriebe
    /// Farben aus demselben Schritt.
    pub(crate) fn apply(self, mode: ThemeMode, cx: &mut App) {
        let light = ThemeRegistry::global(cx).default_light_theme().clone();
        let dark = ThemeRegistry::global(cx).default_dark_theme().clone();
        let theme = Theme::global_mut(cx);
        theme.light_theme = light;
        theme.dark_theme = dark;
        Theme::change(mode, None, cx);

        let own_model = match self {
            ColorScheme::Standard => None,
            ColorScheme::Beehive => beehive(mode),
        };
        match own_model {
            Some(own_model) => Theme::update(cx, |theme| theme.apply_config(&own_model)),
            None => crate::set_colors(mode, cx),
        }
    }
}

/// Über eine EIGENE `ThemeRegistry`, nicht über die globale: Deren
/// Beobachter ruft nach jeder Änderung `Theme::change` auf und nähme damit
/// die Farben von „Standard“ wieder weg.
fn beehive(mode: ThemeMode) -> Option<Rc<ThemeConfig>> {
    let mut table = ThemeRegistry::default();
    if let Err(error) = table.load_themes_from_str(COLOR_TABLE) {
        tracing::error!(%error, "Farbtabelle „Bienenstock“ nicht lesbar");
        return None;
    }
    let name = match mode {
        ThemeMode::Light => BEEHIVE_LIGHT,
        ThemeMode::Dark => BEEHIVE_DARK,
    };
    table.themes().get(name).cloned()
}

fn is_beehive(theme: &Theme) -> bool {
    matches!(theme.theme_name().as_ref(), BEEHIVE_LIGHT | BEEHIVE_DARK)
}

/// Der Akzent als Schrift oder Symbol: das Symbol des aktiven Ordners, die
/// Uhrzeit ungelesener Mails. In „Standard“ ist das das Blau der Verweise; in
/// „Bienenstock“ sind Verweise blau und der Akzent Honig, im Hellen dunkles
/// Gold — Honig auf Weiss hat nur 1,7:1.
pub(crate) fn accent_text(theme: &Theme) -> Hsla {
    if is_beehive(theme) {
        theme.list_highlight_foreground
    } else {
        theme.link
    }
}

/// Wie viele Mails ungelesen sind: in „Bienenstock“ hervorgehoben, in
/// „Standard“ gedämpft wie bisher.
pub(crate) fn unread_count(theme: &Theme) -> Hsla {
    if is_beehive(theme) {
        theme.list_highlight_foreground
    } else {
        theme.muted_foreground
    }
}

/// Die Schrift eines Suchtreffers auf seiner getönten Fläche. In
/// „Bienenstock“ die volle Schriftfarbe: Im Ausschnitt ist der Text gedämpft,
/// und gedämpft hält er dort den Kontrast nicht. In „Standard“ wie bisher die
/// des umgebenden Textes.
pub(crate) fn hit_font(theme: &Theme) -> Option<Hsla> {
    is_beehive(theme).then_some(theme.foreground)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use gpui_kit::Rgba;

    const MODES: [ThemeMode; 2] = [ThemeMode::Light, ThemeMode::Dark];

    fn theme(mode: ThemeMode) -> Theme {
        let mut theme = Theme::default();
        theme.apply_config(&beehive(mode).expect("Satz in der Farbtabelle"));
        theme
    }

    #[test]
    fn choice_survives_save_and_read() {
        let folder =
            std::env::temp_dir().join(format!("rustymail-farbschema-{}", std::process::id()));
        let file = ColorScheme::file(folder.to_str().unwrap());
        assert_eq!(ColorScheme::read_from(&file), ColorScheme::Standard);
        for (schema, _) in ColorScheme::ALL {
            schema.save_to(&file).unwrap();
            assert_eq!(ColorScheme::read_from(&file), schema);
        }
        std::fs::write(&file, "kaputt").unwrap();
        assert_eq!(ColorScheme::read_from(&file), ColorScheme::Standard);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Beide Sätze nennen dieselben Rollen, und jeder Wert ist eine Farbe.
    /// Eine falsch geschriebene Farbe ersetzte das Kit still durch seine
    /// Vorgabe.
    #[test]
    fn color_table_is_complete_in_both_sets() {
        let mut roles = Vec::new();
        for mode in MODES {
            assert_eq!(theme(mode).mode, mode);
            let sentence = sentence(mode);
            for (role, value) in &sentence {
                assert!(color(value).is_some(), "{mode:?} {role}: {value}");
            }
            roles.push(
                sentence
                    .into_iter()
                    .map(|(role, _)| role)
                    .collect::<Vec<_>>(),
            );
        }
        assert!(roles[0].len() > 40);
        assert_eq!(roles[0], roles[1]);
    }

    /// WCAG AA: Text 4,5:1, Zeichen und Linien der Auswahl 3:1 — auf jeder
    /// Fläche, auf der sie stehen.
    #[test]
    fn beehive_keeps_the_contrast() {
        for mode in MODES {
            let t = theme(mode);
            let active = |reason: Hsla| reason.blend(t.list_active);
            let surfaces = [
                ("Grund", t.background),
                ("Seitenleiste", t.sidebar),
                ("Fläche", t.secondary),
                ("Menü", t.popover),
                ("Zeile unter dem Zeiger", t.list_hover),
                ("aktiv auf Grund", active(t.background)),
                ("aktiv auf Seitenleiste", active(t.sidebar)),
            ];
            let fonts = [
                ("Text", t.foreground),
                ("gedämpft", t.muted_foreground),
                ("Akzent", accent_text(&t)),
                ("Verweis", t.link),
                ("Warnung", t.warning),
                ("Erfolg", t.success),
            ];
            let mut pairs = Vec::new();
            for (font, front) in fonts {
                for (surface, back) in surfaces {
                    pairs.push((format!("{font} auf {surface}"), front, back, 4.5));
                }
            }
            for (surface, back) in [
                ("Grund", t.background),
                ("Fläche", t.secondary),
                ("rotem Grund", t.background.blend(t.danger.opacity(0.12))),
                ("rotem Knopf", t.background.blend(t.button_danger)),
            ] {
                pairs.push((format!("Fehler auf {surface}"), t.danger, back, 4.5));
            }
            for (status, back) in [
                ("", t.primary),
                (" unter dem Zeiger", t.primary_hover),
                (" gedrückt", t.primary_active),
            ] {
                let name = format!("Hauptknopf{status}");
                pairs.push((name, t.primary_foreground, back, 4.5));
            }
            pairs.push((
                "gewählte Einstellung".into(),
                t.secondary_foreground,
                t.secondary_active,
                4.5,
            ));
            // Ohne eigene Farbe stünde der Treffer im Ausschnitt gedämpft da.
            let hits = hit_font(&t).unwrap_or(t.muted_foreground);
            for (line, back) in [("", t.background), (", offene Zeile", active(t.background))] {
                let reason = back.blend(t.warning.opacity(0.28));
                pairs.push((format!("Suchtreffer{line}"), hits, reason, 4.5));
            }
            let flagged = t.background.blend(t.selection);
            pairs.push(("markierter Text".into(), t.foreground, flagged, 4.5));
            for (surface, back) in surfaces {
                let name = format!("Punkt und Rand auf {surface}");
                pairs.push((name, t.list_active_border, back, 3.0));
            }

            for (name, front, back, min) in pairs {
                let value = contrast(front, back);
                println!("{mode:?} | {name} | {value:.2}");
                assert!(value >= min, "{mode:?} {name}: {value:.2}");
            }
        }
    }

    /// Der Kreis vor einer Mailzeile auf allem, worauf er steht, in allen vier
    /// Fassungen. Seine Schrift prüft der Kern; hier geht es um die Fläche
    /// (WCAG 1.4.11, 3:1 auf dem Grund der Liste). Auf der gewählten Zeile
    /// wird nur gemessen: Dort trägt die Schrift die Auskunft.
    #[cfg(target_os = "linux")]
    #[test]
    fn sender_circle_stands_out_in_every_color_scheme() {
        use std::cell::Cell;

        let done = Rc::new(Cell::new(false));
        let ran = done.clone();
        gpui_kit::platform::headless().run(move |cx| {
            gpui_kit::init(cx);
            for (schema, name) in ColorScheme::ALL {
                for mode in MODES {
                    schema.apply(mode, cx);
                    let t = Theme::global(cx);
                    let worst = |reason: Hsla| {
                        mail_core::SenderAvatar::PALETTE
                            .map(|color| contrast(gpui_kit::rgb(color).into(), reason))
                            .into_iter()
                            .fold(f32::MAX, f32::min)
                    };
                    let reason = worst(t.background);
                    let pointer = worst(t.list_hover);
                    let active = worst(t.background.blend(t.list_active));
                    println!(
                        "{name} {mode:?}: Grund {reason:.2}, Zeiger {pointer:.2}, gewählt {active:.2}"
                    );
                    assert!(reason >= 3.0, "{name} {mode:?}: {reason:.2}");
                }
            }
            ran.set(true);
            cx.spawn(async move |cx| cx.update(|cx| cx.quit())).detach();
        });
        assert!(done.get(), "die App lief nicht");
    }

    /// Umschalten in der laufenden App, in jede Richtung: Danach gelten genau
    /// die Farben der Wahl, ohne Rest vom Schema davor. GPUI läuft dafür ohne
    /// Anzeige.
    #[cfg(target_os = "linux")]
    #[test]
    fn toggling_acts_immediately_and_leaves_nothing_behind() {
        use std::cell::Cell;

        let done = Rc::new(Cell::new(false));
        let ran = done.clone();
        gpui_kit::platform::headless().run(move |cx| {
            gpui_kit::init(cx);
            let colors = |cx: &App| {
                let theme = Theme::global(cx);
                format!("{:?}{:?}", theme.colors, theme.tokens)
            };
            let all: Vec<_> = ColorScheme::ALL
                .into_iter()
                .flat_map(|(schema, _)| MODES.map(|mode| (schema, mode)))
                .collect();
            let fresh: Vec<_> = all
                .iter()
                .map(|(schema, mode)| {
                    schema.apply(*mode, cx);
                    let theme = Theme::global(cx);
                    assert_eq!(theme.mode, *mode);
                    assert_eq!(is_beehive(theme), *schema == ColorScheme::Beehive);
                    colors(cx)
                })
                .collect();
            for (position, image) in fresh.iter().enumerate() {
                assert!(!fresh[..position].contains(image), "zwei Schemata gleich");
            }
            for (before, previous_mode) in &all {
                for (position, (schema, mode)) in all.iter().enumerate() {
                    before.apply(*previous_mode, cx);
                    schema.apply(*mode, cx);
                    assert!(
                        colors(cx) == fresh[position],
                        "{before:?} {previous_mode:?} → {schema:?} {mode:?}"
                    );
                }
            }
            ran.set(true);
            // Erst aus der Schleife heraus: Sie läuft hier noch nicht, und
            // ein Beenden davor verhallt.
            cx.spawn(async move |cx| cx.update(|cx| cx.quit())).detach();
        });
        assert!(done.get(), "die App lief nicht");
    }

    /// Die Swift-Werte sind aus der Farbtabelle erzeugt. Neu schreiben:
    /// `FARBEN_SCHREIBEN=1 cargo test -p rustymail-desktop swift_werte`.
    #[test]
    fn swift_values_match_the_color_table() {
        check_generated_file("ios/RustyMail/Oberflaeche/Bienenstock.swift", &swift());
    }

    /// Dasselbe für Android:
    /// `FARBEN_SCHREIBEN=1 cargo test -p rustymail-desktop kotlin_werte`.
    #[test]
    fn kotlin_values_match_the_color_table() {
        check_generated_file(
            "android/app/src/main/java/de/rustymail/app/ui/Bienenstock.kt",
            &kotlin(),
        );
    }

    /// Compose erwartet die Deckkraft vorn, die Farbtabelle hat sie hinten.
    #[test]
    fn kotlin_values_have_the_alpha_first() {
        let text = kotlin();
        assert!(text.contains("honig = Color(0xFFFABE00)"));
        assert!(text.contains("auswahl = Color(0x24FABE00)"));
    }

    /// Vergleicht eine erzeugte Datei unter `apps/` mit dem, was die
    /// Farbtabelle ergibt; mit `FARBEN_SCHREIBEN` schreibt es sie vorher neu.
    fn check_generated_file(file: &str, expected: &str) {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(file);
        if std::env::var_os("FARBEN_SCHREIBEN").is_some() {
            std::fs::write(&target, expected).unwrap();
        }
        let is = std::fs::read_to_string(&target).unwrap_or_default();
        assert!(
            is.replace("\r\n", "\n") == expected,
            "{file} passt nicht zu farben/bienenstock.json — \
             mit FARBEN_SCHREIBEN=1 neu erzeugen"
        );
    }

    /// Die Rollen, die auch eine App auf dem Telefon braucht, mit ihrem
    /// Schlüssel in der Farbtabelle.
    const ROLES: [(&str, &str, &str); 17] = [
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
        let (light, dark) = (sentence(ThemeMode::Light), sentence(ThemeMode::Dark));
        let value = |sentence: &[(String, String)], key: &str| {
            let [r, g, b, a] = value(sentence, key);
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
        for (name, key, purpose) in ROLES {
            text.push_str(&format!(
                "    /// {purpose}.\n    static let {name} = farbe(hell: {}, dunkel: {})\n",
                value(&light, key),
                value(&dark, key)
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
        for (name, _, purpose) in ROLES {
            text.push_str(&format!("    /** {purpose}. */\n    val {name}: Color,\n"));
        }
        text.push_str(") {\n    companion object {\n");
        for (position, (name, mode)) in [("Hell", ThemeMode::Light), ("Dunkel", ThemeMode::Dark)]
            .into_iter()
            .enumerate()
        {
            let sentence = sentence(mode);
            if position > 0 {
                text.push('\n');
            }
            text.push_str(&format!("        val {name} =\n            Bienenstock(\n"));
            for (role, key, _) in ROLES {
                let [r, g, b, a] = value(&sentence, key);
                text.push_str(&format!(
                    "                {role} = Color(0x{a:02X}{r:02X}{g:02X}{b:02X}),\n"
                ));
            }
            text.push_str("            )\n");
        }
        text.push_str("    }\n}\n");
        text
    }

    fn value(sentence: &[(String, String)], key: &str) -> [u8; 4] {
        let (_, value) = sentence
            .iter()
            .find(|(role, _)| role == key)
            .unwrap_or_else(|| panic!("{key} fehlt in der Farbtabelle"));
        color(value).unwrap()
    }

    /// Die Farben eines Satzes, wie sie in der Datei stehen. Von Hand
    /// gelesen: Das Kit gibt seine Schlüssel nicht heraus, und ein
    /// JSON-Leser nur dafür wäre eine Abhängigkeit mehr.
    fn sentence(mode: ThemeMode) -> Vec<(String, String)> {
        let name = match mode {
            ThemeMode::Light => BEEHIVE_LIGHT,
            ThemeMode::Dark => BEEHIVE_DARK,
        };
        let (_, rest) = COLOR_TABLE.split_once(&format!("\"{name}\"")).unwrap();
        let (_, colors) = rest.split_once("\"colors\": {").unwrap();
        let (colors, _) = colors.split_once('}').unwrap();
        colors
            .lines()
            .filter_map(|line| line.trim().trim_end_matches(',').split_once(": "))
            .map(|(role, value)| {
                let without = |text: &str| text.trim_matches('"').to_owned();
                (without(role), without(value))
            })
            .collect()
    }

    /// `#RRGGBB` oder `#RRGGBBAA`.
    fn color(value: &str) -> Option<[u8; 4]> {
        let digits = value.strip_prefix('#')?;
        let num = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some((num << 8 | 0xFF).to_be_bytes()),
            8 => Some(num.to_be_bytes()),
            _ => None,
        }
    }

    fn contrast(front: Hsla, back: Hsla) -> f32 {
        let brightness = |color: Hsla| {
            let Rgba { r, g, b, .. } = color.into();
            let linear = |value: f32| {
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        };
        let (a, b) = (brightness(front), brightness(back));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}
