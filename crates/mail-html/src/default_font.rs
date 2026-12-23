//! The default font as in Thunderbird: sans-serif.
//!
//! If a mail names no font, or only fonts that do not exist, a browser
//! uses its default font. In Firefox that is `serif`; Thunderbird sets it
//! to `sans-serif` on every system
//! (`font.default` in `all-thunderbird.js`: "Serif fonts look dated").
//! Blitz uses `serif` in both cases — the initial value of `font-family`
//! and the generic family it appends to every list without one.
//!
//! That is how the quote of an Outlook reply ended up in Times (#11585): the
//! quoted part names no font; Thunderbird showed it sans-serif.
//!
//! Done without touching Blitz, in two steps:
//! 1. A UA sheet sets `font-family: sans-serif` on the root element.
//!    What the mail itself says still applies — including an explicit `serif`.
//! 2. After the style pass, every element whose list names no generic family
//!    gets the same list with `sans-serif` appended in its style attribute.
//!    If one of the named fonts exists, this changes nothing.
//!
//! Generic family and font are selectable ([`DefaultFont`], #11585): whoever
//! wants it like Firefox picks "With serifs".

use blitz_dom::{BaseDocument, NodeId, UserAgentStylesheet};
use style::values::computed::font::SingleFontFamily;

use crate::{attr_name, style_with};

/// The generic family of the default font.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GenericFamily {
    /// Like Thunderbird (`font.default`).
    #[default]
    SansSerif,
    /// Like Firefox and Blitz on their own.
    Serif,
}

/// The font for mails that name none — the choice from the settings,
/// as in Thunderbird under "Fonts": a generic family, optionally a
/// specific font. Without a font, whatever the system reports for the
/// generic family applies (fontconfig).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct DefaultFont {
    pub generic_family: GenericFamily,
    /// Family name of an installed font ([`crate::installed_fonts`]).
    /// If it is missing, the generic family applies.
    pub font: Option<String>,
}

impl DefaultFont {
    /// The list as CSS, e.g. `"Inter", sans-serif`.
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

/// Step 1: the default font for elements that inherit no font.
pub(crate) fn sheet(preset: &DefaultFont) -> UserAgentStylesheet {
    UserAgentStylesheet::parse(&format!("html {{ font-family: {}; }}", preset.css_list()))
}

/// Step 2: lists without a generic family end with the default font. Needs
/// the styles, no layout. Returns whether anything changed — then the
/// styles have to be recomputed.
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
        // `!important`: if a sheet of the mail sets the font with
        // `!important`, only an equally important style attribute beats it.
        // The list is the same, only with the default at the end.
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

/// A font name as a CSS string: generic family names in quotes
/// are names, not a generic family ("sans-serif" in `Calibri, "sans-serif"`).
fn css_string(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    out.push('"');
    for character in name.chars() {
        match character {
            '"' | '\\' => {
                out.push('\\');
                out.push(character);
            }
            // Line breaks and control characters as hex escapes (CSS Syntax 3).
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
