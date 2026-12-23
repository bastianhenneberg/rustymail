//! Reads `texts/*.toml`, checks it and writes the Rust, Android and iOS files.
//!
//! A test module and not a build script: the generated files are checked in,
//! so that neither cargo nor Gradle nor Xcode needs TOML to build, and a
//! change to them shows up in review. See `tests/generated_is_current.rs`.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

/// The platforms an entry of `shared.toml` can name in `on`.
pub const PLATFORMS: [&str; 3] = ["desktop", "android", "ios"];

/// The source files, in the order their entries are generated, and where the
/// entries of each go: `None` means `on` decides (only `shared.toml`).
pub const FILES: [(&str, Option<&[&str]>); 6] = [
    ("core", Some(&["rust"])),
    ("details", Some(&["rust"])),
    ("shared", None),
    ("desktop", Some(&["desktop"])),
    ("android", Some(&["android"])),
    ("ios", Some(&["ios"])),
];

/// Keys that would clash with what `lib.rs` defines itself.
const RESERVED: [&str; 4] = ["language", "set_language", "generated", "tests"];

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Text(String),
    Value { name: String, number: bool },
}

pub type Template = Vec<Piece>;

#[derive(Debug, Clone, PartialEq)]
pub enum Forms {
    One(Template),
    Plural { one: Template, other: Template },
}

impl Forms {
    fn templates(&self) -> Vec<&Template> {
        match self {
            Forms::One(t) => vec![t],
            Forms::Plural { one, other } => vec![other, one],
        }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub file: String,
    pub key: String,
    /// `rust` for core and details, otherwise `desktop`/`android`/`ios`.
    pub targets: Vec<String>,
    pub de: Forms,
    pub en: Forms,
    /// The number that chooses between `one` and `other`.
    pub plural: Option<String>,
    /// For whoever translates: where the text stands.
    pub note: Option<String>,
    /// Placeholders in the order they first appear in German, with whether
    /// each is a number.
    pub params: Vec<(String, bool)>,
}

impl Entry {
    pub fn in_rust(&self) -> bool {
        self.targets.iter().any(|t| t == "rust" || t == "desktop")
    }
    pub fn on(&self, platform: &str) -> bool {
        self.targets.iter().any(|t| t == platform)
    }
}

/// Splits `Das Modell „{model}“ hat {count:n} …` into text and placeholders.
/// `{{` and `}}` stand for a brace.
pub fn parse_template(text: &str) -> Result<Template, String> {
    let mut pieces = Vec::new();
    let mut literal = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                literal.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                literal.push('}');
            }
            '{' => {
                let mut inner = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(c) => inner.push(c),
                        None => return Err(format!("unclosed placeholder in {text:?}")),
                    }
                }
                let (name, number) = match inner.split_once(':') {
                    Some((name, "n")) => (name, true),
                    Some((_, kind)) => {
                        return Err(format!("unknown placeholder kind {kind:?} in {text:?}"));
                    }
                    None => (inner.as_str(), false),
                };
                if !is_snake(name) {
                    return Err(format!(
                        "placeholder {name:?} is not snake_case in {text:?}"
                    ));
                }
                if !literal.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut literal)));
                }
                pieces.push(Piece::Value {
                    name: name.to_owned(),
                    number,
                });
            }
            '}' => return Err(format!("single '}}' in {text:?}; write '}}}}'")),
            c => literal.push(c),
        }
    }
    if !literal.is_empty() {
        pieces.push(Piece::Text(literal));
    }
    Ok(pieces)
}

fn is_snake(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some('a'..='z'))
        && chars.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_'))
        && !name.ends_with('_')
        && !name.contains("__")
}

fn forms(value: &toml::Value, what: &str) -> Result<Forms, String> {
    match value {
        toml::Value::String(text) => {
            if text.trim().is_empty() {
                return Err(format!("{what} is empty"));
            }
            Ok(Forms::One(parse_template(text)?))
        }
        toml::Value::Table(table) => {
            let mut one = None;
            let mut other = None;
            for (form, text) in table {
                let text = text
                    .as_str()
                    .ok_or_else(|| format!("{what}.{form} is not text"))?;
                if text.trim().is_empty() {
                    return Err(format!("{what}.{form} is empty"));
                }
                match form.as_str() {
                    "one" => one = Some(parse_template(text)?),
                    "other" => other = Some(parse_template(text)?),
                    _ => {
                        return Err(format!(
                            "{what}.{form}: German and English only know `one` and `other`"
                        ));
                    }
                }
            }
            match (one, other) {
                (Some(one), Some(other)) => Ok(Forms::Plural { one, other }),
                _ => Err(format!("{what} needs both `one` and `other`")),
            }
        }
        _ => Err(format!("{what} is neither text nor `one`/`other`")),
    }
}

/// Every placeholder of a set of forms, with whether it is a number.
fn placeholders(forms: &Forms) -> Result<Vec<(String, bool)>, String> {
    let mut seen: Vec<(String, bool)> = Vec::new();
    for template in forms.templates() {
        for piece in template {
            if let Piece::Value { name, number } = piece {
                match seen.iter().find(|(n, _)| n == name) {
                    Some((_, kind)) if kind != number => {
                        return Err(format!(
                            "{{{name}}} is a number in one place and text in another"
                        ));
                    }
                    Some(_) => {}
                    None => seen.push((name.clone(), *number)),
                }
            }
        }
    }
    Ok(seen)
}

/// Reads and checks one source file. `file` is its name without `.toml`.
pub fn parse_file(file: &str, source: &str) -> Result<Vec<Entry>, String> {
    let table: toml::Table = source.parse().map_err(|e| format!("{file}.toml: {e}"))?;
    let fixed = FILES
        .iter()
        .find(|(name, _)| *name == file)
        .ok_or_else(|| format!("{file}.toml is not a known source file"))?
        .1;
    let mut entries = Vec::new();
    for (key, value) in table {
        let at = format!("{file}.toml [{key}]");
        let entry = value
            .as_table()
            .ok_or_else(|| format!("{at} is not a table"))?;
        if !is_snake(&key) {
            return Err(format!("{at}: key is not snake_case"));
        }
        if RESERVED.contains(&key.as_str()) {
            return Err(format!("{at}: key clashes with a generated or own name"));
        }
        for field in entry.keys() {
            if !["de", "en", "on", "plural", "note"].contains(&field.as_str()) {
                return Err(format!("{at}: unknown field `{field}`"));
            }
        }
        let de = forms(
            entry.get("de").ok_or_else(|| format!("{at} has no `de`"))?,
            &format!("{at} de"),
        )?;
        let en = forms(
            entry.get("en").ok_or_else(|| format!("{at} has no `en`"))?,
            &format!("{at} en"),
        )?;
        let targets: Vec<String> = match (fixed, entry.get("on")) {
            (Some(fixed), None) => fixed.iter().map(|s| (*s).to_owned()).collect(),
            (Some(_), Some(_)) => return Err(format!("{at}: `on` belongs only in shared.toml")),
            (None, None) => return Err(format!("{at} needs `on`")),
            (None, Some(on)) => {
                let on = on
                    .as_array()
                    .ok_or_else(|| format!("{at}: `on` is not a list"))?;
                let mut targets = Vec::new();
                for platform in on {
                    let platform = platform.as_str().unwrap_or_default();
                    if !PLATFORMS.contains(&platform) {
                        return Err(format!("{at}: unknown platform {platform:?} in `on`"));
                    }
                    targets.push(platform.to_owned());
                }
                if targets.is_empty() {
                    return Err(format!("{at}: `on` is empty"));
                }
                targets
            }
        };
        let params = placeholders(&de).map_err(|e| format!("{at} de: {e}"))?;
        let english = placeholders(&en).map_err(|e| format!("{at} en: {e}"))?;
        let names = |list: &[(String, bool)]| list.iter().cloned().collect::<BTreeSet<_>>();
        if names(&params) != names(&english) {
            return Err(format!(
                "{at}: German has the placeholders {:?}, English {:?}",
                names(&params),
                names(&english)
            ));
        }
        let plural = match (&de, &en) {
            (Forms::One(_), Forms::One(_)) => {
                if entry.contains_key("plural") {
                    return Err(format!("{at}: `plural` without `one`/`other`"));
                }
                None
            }
            (Forms::Plural { .. }, Forms::Plural { .. }) => {
                let numbers: Vec<&String> =
                    params.iter().filter(|(_, n)| *n).map(|(n, _)| n).collect();
                let chosen = match entry.get("plural").and_then(|p| p.as_str()) {
                    Some(name) => name.to_owned(),
                    None if numbers.len() == 1 => numbers[0].clone(),
                    None => {
                        return Err(format!(
                            "{at}: say with `plural` which number chooses the form"
                        ));
                    }
                };
                if !numbers.contains(&&chosen) {
                    return Err(format!(
                        "{at}: `plural` names {chosen:?}, not a number placeholder"
                    ));
                }
                Some(chosen)
            }
            _ => {
                return Err(format!(
                    "{at}: one language has `one`/`other`, the other not"
                ));
            }
        };
        let note = entry
            .get("note")
            .and_then(|n| n.as_str())
            .map(str::to_owned);
        entries.push(Entry {
            file: file.to_owned(),
            key,
            targets,
            de,
            en,
            plural,
            note,
            params,
        });
    }
    check_in_suffix(&entries)?;
    Ok(entries)
}

/// `reply` generates `reply_in`; a key of that name would clash with it.
fn check_in_suffix(entries: &[Entry]) -> Result<(), String> {
    for entry in entries {
        if let Some(base) = entry.key.strip_suffix("_in")
            && entries.iter().any(|other| other.key == base)
        {
            return Err(format!(
                "[{}] clashes with the generated {base}_in of [{base}]",
                entry.key
            ));
        }
    }
    Ok(())
}

/// Reads every source file in `dir` and checks that keys are unique.
pub fn read_all(dir: &Path) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    for (file, _) in FILES {
        let path = dir.join(format!("{file}.toml"));
        let source = match std::fs::read_to_string(&path) {
            Ok(source) => source,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        entries.extend(parse_file(file, &source)?);
    }
    check_in_suffix(&entries)?;
    let mut seen = BTreeMap::new();
    for entry in &entries {
        if let Some(first) = seen.insert(entry.key.clone(), entry.file.clone()) {
            return Err(format!(
                "key [{}] is in {first}.toml and in {}.toml",
                entry.key, entry.file
            ));
        }
    }
    Ok(entries)
}

// ---------------------------------------------------------------- Rust

const HEADER: &str = "Generated from crates/mail-texts/texts/*.toml by \
`TEXTS_WRITE=1 cargo test -p mail-texts`. Do not edit.";

fn rust_literal(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A `format!` call for one template, naming only the arguments it uses.
fn rust_format(template: &Template) -> String {
    let mut pattern = String::new();
    let mut used: Vec<&str> = Vec::new();
    for piece in template {
        match piece {
            Piece::Text(text) => pattern.push_str(&text.replace('{', "{{").replace('}', "}}")),
            Piece::Value { name, .. } => {
                pattern.push('{');
                pattern.push_str(name);
                pattern.push('}');
                if !used.contains(&name.as_str()) {
                    used.push(name);
                }
            }
        }
    }
    if used.is_empty() {
        return format!("{}.to_owned()", rust_literal(&plain(template)));
    }
    let args: Vec<String> = used.iter().map(|n| format!("{n} = {n}")).collect();
    format!("format!({}, {})", rust_literal(&pattern), args.join(", "))
}

/// The text of a template without placeholders (escaped braces resolved).
fn plain(template: &Template) -> String {
    template
        .iter()
        .map(|piece| match piece {
            Piece::Text(text) => text.clone(),
            Piece::Value { name, .. } => format!("{{{name}}}"),
        })
        .collect()
}

fn doc_line(forms: &Forms) -> String {
    let text = match forms {
        Forms::One(t) => plain(t),
        Forms::Plural { one, other } => format!("{} / {}", plain(one), plain(other)),
    };
    text.replace('\n', "⏎")
}

pub fn rust_file(file: &str, entries: &[Entry]) -> String {
    let mut out = format!("// {HEADER}\n// Source: texts/{file}.toml\n\nuse crate::Language;\n");
    for entry in entries.iter().filter(|e| e.file == file && e.in_rust()) {
        let key = &entry.key;
        let params: Vec<String> = entry
            .params
            .iter()
            .map(|(name, number)| {
                if *number {
                    format!("{name}: u64")
                } else {
                    format!("{name}: impl std::fmt::Display")
                }
            })
            .collect();
        let names: Vec<&str> = entry.params.iter().map(|(n, _)| n.as_str()).collect();
        let returns = if entry.params.is_empty() {
            "&'static str"
        } else {
            "String"
        };
        let _ = write!(out, "\n/// {}\n", doc_line(&entry.de));
        if let Some(note) = &entry.note {
            let _ = writeln!(out, "///\n/// {note}");
        }
        let mut call = vec!["crate::language()".to_owned()];
        call.extend(names.iter().map(|n| (*n).to_owned()));
        let _ = writeln!(
            out,
            "pub fn {key}({}) -> {returns} {{\n    {key}_in({})\n}}",
            params.join(", "),
            call.join(", ")
        );
        let mut in_params = vec!["language: Language".to_owned()];
        in_params.extend(params.iter().cloned());
        let _ = writeln!(
            out,
            "\n/// [`{key}`] in a given language.\npub fn {key}_in({}) -> {returns} {{",
            in_params.join(", ")
        );
        match (&entry.de, &entry.en) {
            (Forms::One(de), Forms::One(en)) => {
                let arm = |t: &Template| {
                    if entry.params.is_empty() {
                        rust_literal(&plain(t))
                    } else {
                        rust_format(t)
                    }
                };
                let _ = writeln!(
                    out,
                    "    match language {{\n        Language::German => {},\n        Language::English => {},\n    }}",
                    arm(de),
                    arm(en)
                );
            }
            (
                Forms::Plural {
                    one: de1,
                    other: de2,
                },
                Forms::Plural {
                    one: en1,
                    other: en2,
                },
            ) => {
                let selector = entry.plural.as_deref().unwrap_or_default();
                let _ = writeln!(
                    out,
                    "    match (language, {selector} == 1) {{\n        (Language::German, true) => {},\n        (Language::German, false) => {},\n        (Language::English, true) => {},\n        (Language::English, false) => {},\n    }}",
                    rust_format(de1),
                    rust_format(de2),
                    rust_format(en1),
                    rust_format(en2)
                );
            }
            _ => unreachable!("checked in parse_file"),
        }
        out.push_str("}\n");
    }
    out
}

pub fn rust_mod(entries: &[Entry]) -> String {
    let mut out = format!("// {HEADER}\n");
    for (file, _) in FILES {
        if entries.iter().any(|e| e.file == file && e.in_rust()) {
            let _ = writeln!(out, "\nmod {file}_texts;\npub use {file}_texts::*;");
        }
    }
    out
}

// ---------------------------------------------------------------- Android

fn android_escape(text: &str, formatted: bool) -> String {
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '@' | '?' if i == 0 => {
                out.push('\\');
                out.push(c);
            }
            '%' if formatted => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out
}

fn android_text(template: &Template, params: &[(String, bool)]) -> String {
    let formatted = !params.is_empty();
    let mut out = String::new();
    for piece in template {
        match piece {
            Piece::Text(text) => out.push_str(&android_escape(text, formatted)),
            Piece::Value { name, number } => {
                let position = params.iter().position(|(n, _)| n == name).unwrap_or(0) + 1;
                let _ = write!(out, "%{position}${}", if *number { "d" } else { "s" });
            }
        }
    }
    // A leading or trailing space would otherwise be trimmed by aapt.
    if out.starts_with(' ') || out.ends_with(' ') {
        out = format!("\"{out}\"");
    }
    out
}

pub fn android_strings(entries: &[Entry], english: bool) -> String {
    let mut out =
        format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- {HEADER} -->\n<resources>\n");
    let mut list: Vec<&Entry> = entries.iter().filter(|e| e.on("android")).collect();
    list.sort_by(|a, b| a.key.cmp(&b.key));
    for entry in list {
        let forms = if english { &entry.en } else { &entry.de };
        match forms {
            Forms::One(t) => {
                let attribute = if entry.params.is_empty() && plain(t).contains('%') {
                    " formatted=\"false\""
                } else {
                    ""
                };
                let _ = writeln!(
                    out,
                    "    <string name=\"{}\"{attribute}>{}</string>",
                    entry.key,
                    android_text(t, &entry.params)
                );
            }
            Forms::Plural { one, other } => {
                let _ = writeln!(
                    out,
                    "    <plurals name=\"{}\">\n        <item quantity=\"one\">{}</item>\n        <item quantity=\"other\">{}</item>\n    </plurals>",
                    entry.key,
                    android_text(one, &entry.params),
                    android_text(other, &entry.params)
                );
            }
        }
    }
    out.push_str("</resources>\n");
    out
}

// ---------------------------------------------------------------- iOS

fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn ios_text(template: &Template, params: &[(String, bool)]) -> String {
    let formatted = !params.is_empty();
    let mut out = String::new();
    for piece in template {
        match piece {
            Piece::Text(text) if formatted => out.push_str(&text.replace('%', "%%")),
            Piece::Text(text) => out.push_str(text),
            Piece::Value { name, number } => {
                let position = params.iter().position(|(n, _)| n == name).unwrap_or(0) + 1;
                let _ = write!(out, "%{position}${}", if *number { "lld" } else { "@" });
            }
        }
    }
    out
}

fn ios_unit(text: &str, indent: &str) -> String {
    format!(
        "{{\n{indent}  \"stringUnit\" : {{\n{indent}    \"state\" : \"translated\",\n{indent}    \"value\" : {}\n{indent}  }}\n{indent}}}",
        json_string(text)
    )
}

fn ios_localization(forms: &Forms, params: &[(String, bool)], indent: &str) -> String {
    match forms {
        Forms::One(t) => ios_unit(&ios_text(t, params), indent),
        Forms::Plural { one, other } => {
            let inner = format!("{indent}      ");
            format!(
                "{{\n{indent}  \"variations\" : {{\n{indent}    \"plural\" : {{\n{indent}      \"one\" : {},\n{indent}      \"other\" : {}\n{indent}    }}\n{indent}  }}\n{indent}}}",
                ios_unit(&ios_text(one, params), &inner),
                ios_unit(&ios_text(other, params), &inner)
            )
        }
    }
}

/// `Localizable.xcstrings`: German is the source language, every key has
/// both languages marked as translated.
pub fn ios_catalog(entries: &[Entry]) -> String {
    let mut list: Vec<&Entry> = entries.iter().filter(|e| e.on("ios")).collect();
    list.sort_by(|a, b| a.key.cmp(&b.key));
    let mut items = Vec::new();
    for entry in list {
        let indent = "        ";
        let mut item = format!("    {} : {{\n", json_string(&entry.key));
        if let Some(note) = &entry.note {
            let _ = writeln!(item, "      \"comment\" : {},", json_string(note));
        }
        let _ = write!(
            item,
            "      \"extractionState\" : \"manual\",\n      \"localizations\" : {{\n        \"de\" : {},\n        \"en\" : {}\n      }}\n    }}",
            ios_localization(&entry.de, &entry.params, indent),
            ios_localization(&entry.en, &entry.params, indent)
        );
        items.push(item);
    }
    format!(
        "{{\n  \"sourceLanguage\" : \"de\",\n  \"strings\" : {{\n{}\n  }},\n  \"version\" : \"1.0\"\n}}\n",
        items.join(",\n")
    )
}

fn camel(key: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in key.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// Swift's reserved words: as a declared name they need backticks
/// (`static var protocol` does not compile; `protocol` is a shared key).
const SWIFT_KEYWORDS: [&str; 49] = [
    "associatedtype",
    "class",
    "deinit",
    "enum",
    "extension",
    "fileprivate",
    "func",
    "import",
    "init",
    "inout",
    "internal",
    "let",
    "open",
    "operator",
    "private",
    "precedencegroup",
    "protocol",
    "public",
    "rethrows",
    "static",
    "struct",
    "subscript",
    "typealias",
    "var",
    "break",
    "case",
    "catch",
    "continue",
    "default",
    "defer",
    "do",
    "else",
    "fallthrough",
    "for",
    "guard",
    "if",
    "in",
    "repeat",
    "return",
    "throw",
    "switch",
    "where",
    "while",
    "as",
    "is",
    "nil",
    "self",
    "true",
    "false",
];

fn swift_name(key: &str) -> String {
    let name = camel(key);
    if SWIFT_KEYWORDS.contains(&name.as_str()) {
        format!("`{name}`")
    } else {
        name
    }
}

/// `T.swift`: one accessor per key, so that a missing key is a build error and
/// not the bare key on the screen (`String(localized:)` does not check).
pub fn ios_accessors(entries: &[Entry]) -> String {
    let mut list: Vec<&Entry> = entries.iter().filter(|e| e.on("ios")).collect();
    list.sort_by(|a, b| a.key.cmp(&b.key));
    let mut out = format!(
        "// {HEADER}\n\nimport Foundation\n\n/// The texts of `Localizable.xcstrings`.\nenum T {{\n"
    );
    for entry in list {
        let _ = writeln!(out, "    /// {}", doc_line(&entry.de));
        let lookup = format!(
            "NSLocalizedString({}, comment: \"\")",
            json_string(&entry.key)
        );
        if entry.params.is_empty() {
            let _ = writeln!(
                out,
                "    static var {}: String {{ {lookup} }}",
                swift_name(&entry.key)
            );
        } else {
            let params: Vec<String> = entry
                .params
                .iter()
                .map(|(name, number)| {
                    format!(
                        "_ {}: {}",
                        camel(name),
                        if *number { "Int" } else { "String" }
                    )
                })
                .collect();
            let args: Vec<String> = entry.params.iter().map(|(n, _)| camel(n)).collect();
            let _ = writeln!(
                out,
                "    static func {}({}) -> String {{\n        String.localizedStringWithFormat({lookup}, {})\n    }}",
                swift_name(&entry.key),
                params.join(", "),
                args.join(", ")
            );
        }
    }
    out.push_str("}\n");
    out
}
