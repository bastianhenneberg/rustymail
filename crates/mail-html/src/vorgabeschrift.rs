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

use crate::{merkmalname, stil_mit};

/// Die Gattung der Vorgabeschrift.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Gattung {
    /// Wie Thunderbird (`font.default`).
    #[default]
    Serifenlos,
    /// Wie Firefox und Blitz von sich aus.
    MitSerifen,
}

/// Die Schrift für Mails, die keine nennen — die Wahl aus den Einstellungen,
/// wie in Thunderbird unter „Schriften“: eine Gattung, auf Wunsch eine
/// bestimmte Schrift. Ohne Schrift gilt, was das System für die Gattung
/// meldet (fontconfig).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Vorgabeschrift {
    pub gattung: Gattung,
    /// Familienname einer installierten Schrift ([`crate::installierte_schriften`]).
    /// Fehlt sie, gilt die Gattung.
    pub schrift: Option<String>,
}

impl Vorgabeschrift {
    /// Die Liste als CSS, etwa `"Inter", sans-serif`.
    fn liste(&self) -> String {
        let gattung = match self.gattung {
            Gattung::Serifenlos => "sans-serif",
            Gattung::MitSerifen => "serif",
        };
        match self.schrift.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => format!("{}, {gattung}", als_zeichenkette(name)),
            _ => gattung.to_owned(),
        }
    }
}

/// Schritt 1: die Vorgabeschrift für Elemente, die keine Schrift erben.
pub(crate) fn blatt(vorgabe: &Vorgabeschrift) -> UserAgentStylesheet {
    UserAgentStylesheet::parse(&format!("html {{ font-family: {}; }}", vorgabe.liste()))
}

/// Schritt 2: Listen ohne Gattung enden auf die Vorgabeschrift. Braucht
/// die Stile, kein Layout. Gibt zurück, ob sich etwas geändert hat — dann
/// müssen die Stile neu berechnet werden.
pub(crate) fn gattung_nachtragen(dokument: &mut BaseDocument, vorgabe: &Vorgabeschrift) -> bool {
    let vorgabe = vorgabe.liste();
    let mut stile: Vec<(NodeId, String)> = Vec::new();
    for (knoten, inhalt) in dokument.tree().iter() {
        if !inhalt.is_element() {
            continue;
        }
        let Some(stil) = inhalt.primary_styles() else {
            continue;
        };
        let liste = &stil.get_font().font_family.families;
        if liste
            .iter()
            .any(|familie| matches!(familie, SingleFontFamily::Generic(_)))
        {
            continue;
        }
        let namen: Vec<String> = liste
            .iter()
            .filter_map(|familie| match familie {
                SingleFontFamily::FamilyName(name) => Some(als_zeichenkette(name.name.as_ref())),
                SingleFontFamily::Generic(_) => None,
            })
            .collect();
        // `!important`: Sagt ein Blatt der Mail die Schrift mit
        // `!important`, schlägt nur ein ebenso wichtiges Stilattribut es.
        // Die Liste ist dieselbe, nur mit der Vorgabe am Ende.
        let zusatz = format!("font-family: {}, {vorgabe} !important", namen.join(", "));
        stile.push((knoten, stil_mit(dokument, knoten, &zusatz)));
    }
    if stile.is_empty() {
        return false;
    }
    stile.sort_by_key(|(knoten, _)| *knoten);
    let mut aenderung = dokument.mutate();
    for (knoten, stil) in stile {
        aenderung.set_attribute(knoten, merkmalname("style"), &stil);
    }
    true
}

/// Ein Schriftname als CSS-Zeichenkette: Gattungsnamen in Anführungszeichen
/// sind Namen, keine Gattung („sans-serif“ in `Calibri, "sans-serif"`).
fn als_zeichenkette(name: &str) -> String {
    let mut aus = String::with_capacity(name.len() + 2);
    aus.push('"');
    for zeichen in name.chars() {
        match zeichen {
            '"' | '\\' => {
                aus.push('\\');
                aus.push(zeichen);
            }
            // Zeilenumbrüche und Steuerzeichen als Hex-Escape (CSS Syntax 3).
            c if c.is_control() => aus.push_str(&format!("\\{:x} ", u32::from(c))),
            c => aus.push(c),
        }
    }
    aus.push('"');
    aus
}

#[cfg(test)]
mod tests {
    use super::{Gattung, Vorgabeschrift, als_zeichenkette};

    #[test]
    fn vorgabe_als_liste() {
        assert_eq!(Vorgabeschrift::default().liste(), "sans-serif");
        let serif = Vorgabeschrift {
            gattung: Gattung::MitSerifen,
            schrift: Some("Noto Serif".to_owned()),
        };
        assert_eq!(serif.liste(), r#""Noto Serif", serif"#);
        let leer = Vorgabeschrift {
            gattung: Gattung::Serifenlos,
            schrift: Some(" ".to_owned()),
        };
        assert_eq!(leer.liste(), "sans-serif");
    }

    #[test]
    fn namen_werden_zu_zeichenketten() {
        assert_eq!(als_zeichenkette("Conti Sans"), r#""Conti Sans""#);
        assert_eq!(als_zeichenkette("sans-serif"), r#""sans-serif""#);
        assert_eq!(als_zeichenkette(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(als_zeichenkette("a\nb"), r#""a\a b""#);
    }
}
