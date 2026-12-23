//! Die Vorgabeschrift wie in Thunderbird: serifenlos.
//!
//! Nennt eine Mail keine Schrift, oder nur Schriften, die es nicht gibt,
//! nimmt ein Browser seine Vorgabeschrift. In Firefox ist das `serif`,
//! Thunderbird stellt sie auf allen Systemen auf `sans-serif`
//! (`font.default` in `all-thunderbird.js`: „Serif fonts look dated“).
//! Blitz nimmt in beiden Fällen `serif` — den Anfangswert von `font-family`
//! und die Gattung, die es jeder Liste ohne Gattung anhängt.
//!
//! So stand das Zitat einer Outlook-Antwort in Times da (#11585): Der
//! zitierte Teil nennt keine Schrift; Thunderbird zeigte ihn serifenlos.
//!
//! Umgesetzt ohne Eingriff in Blitz, in zwei Schritten:
//! 1. Ein UA-Blatt setzt `font-family: sans-serif` auf das Wurzelelement.
//!    Was die Mail selbst sagt, gilt weiter — auch ein ausdrückliches `serif`.
//! 2. Nach dem Stil-Lauf bekommt jedes Element, dessen Liste keine Gattung
//!    nennt, dieselbe Liste mit `sans-serif` dahinter ins Stilattribut.
//!    Gibt es eine der genannten Schriften, ändert das nichts.
//!
//! Gattung und Schrift sind wählbar ([`Vorgabeschrift`], #11585): Wer es
//! wie Firefox will, stellt „Mit Serifen“ ein.

use blitz_dom::{BaseDocument, NodeId, UserAgentStylesheet};
use style::values::computed::font::SingleFontFamily;

use crate::{attr_name, style_with};

/// Die Gattung der Vorgabeschrift.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GenericFamily {
    /// Wie Thunderbird (`font.default`).
    #[default]
    SansSerif,
    /// Wie Firefox und Blitz von sich aus.
    Serif,
}

/// Die Schrift für Mails, die keine nennen — die Wahl aus den Einstellungen,
/// wie in Thunderbird unter „Schriften“: eine Gattung, auf Wunsch eine
/// bestimmte Schrift. Ohne Schrift gilt, was das System für die Gattung
/// meldet (fontconfig).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct DefaultFont {
    pub generic_family: GenericFamily,
    /// Familienname einer installierten Schrift ([`crate::installierte_schriften`]).
    /// Fehlt sie, gilt die Gattung.
    pub font: Option<String>,
}

impl DefaultFont {
    /// Die Liste als CSS, etwa `"Inter", sans-serif`.
    fn css_list(&self) -> String {
        let generic_family = match self.generic_family {
            GenericFamily::SansSerif => "sans-serif",
            GenericFamily::Serif => "serif",
        };
        match self.font.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => format!("{}, {generic_family}", css_string(name)),
            _ => generic_family.to_owned(),
        }
    }
}

/// Schritt 1: die Vorgabeschrift für Elemente, die keine Schrift erben.
pub(crate) fn sheet(preset: &DefaultFont) -> UserAgentStylesheet {
    UserAgentStylesheet::parse(&format!("html {{ font-family: {}; }}", preset.css_list()))
}

/// Schritt 2: Listen ohne Gattung enden auf die Vorgabeschrift. Braucht
/// die Stile, kein Layout. Gibt zurück, ob sich etwas geändert hat — dann
/// müssen die Stile neu berechnet werden.
pub(crate) fn fill_in_generic_family(document: &mut BaseDocument, preset: &DefaultFont) -> bool {
    let preset = preset.css_list();
    let mut node_styles: Vec<(NodeId, String)> = Vec::new();
    for (node, content) in document.tree().iter() {
        if !content.is_element() {
            continue;
        }
        let Some(styles) = content.primary_styles() else {
            continue;
        };
        let css_list = &styles.get_font().font_family.families;
        if css_list
            .iter()
            .any(|family| matches!(family, SingleFontFamily::Generic(_)))
        {
            continue;
        }
        let names: Vec<String> = css_list
            .iter()
            .filter_map(|family| match family {
                SingleFontFamily::FamilyName(name) => Some(css_string(name.name.as_ref())),
                SingleFontFamily::Generic(_) => None,
            })
            .collect();
        // `!important`: Sagt ein Blatt der Mail die Schrift mit
        // `!important`, schlägt nur ein ebenso wichtiges Stilattribut es.
        // Die Liste ist dieselbe, nur mit der Vorgabe am Ende.
        let extra_style = format!("font-family: {}, {preset} !important", names.join(", "));
        node_styles.push((node, style_with(document, node, &extra_style)));
    }
    if node_styles.is_empty() {
        return false;
    }
    node_styles.sort_by_key(|(node, _)| *node);
    let mut mutator = document.mutate();
    for (node, styles) in node_styles {
        mutator.set_attribute(node, attr_name("style"), &styles);
    }
    true
}

/// Ein Schriftname als CSS-Zeichenkette: Gattungsnamen in Anführungszeichen
/// sind Namen, keine Gattung („sans-serif“ in `Calibri, "sans-serif"`).
fn css_string(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    out.push('"');
    for character in name.chars() {
        match character {
            '"' | '\\' => {
                out.push('\\');
                out.push(character);
            }
            // Zeilenumbrüche und Steuerzeichen als Hex-Escape (CSS Syntax 3).
            c if c.is_control() => out.push_str(&format!("\\{:x} ", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::{DefaultFont, GenericFamily, css_string};

    #[test]
    fn default_as_list() {
        assert_eq!(DefaultFont::default().css_list(), "sans-serif");
        let serif = DefaultFont {
            generic_family: GenericFamily::Serif,
            font: Some("Noto Serif".to_owned()),
        };
        assert_eq!(serif.css_list(), r#""Noto Serif", serif"#);
        let empty = DefaultFont {
            generic_family: GenericFamily::SansSerif,
            font: Some(" ".to_owned()),
        };
        assert_eq!(empty.css_list(), "sans-serif");
    }

    #[test]
    fn names_become_css_strings() {
        assert_eq!(css_string("Conti Sans"), r#""Conti Sans""#);
        assert_eq!(css_string("sans-serif"), r#""sans-serif""#);
        assert_eq!(css_string(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(css_string("a\nb"), r#""a\a b""#);
    }
}
