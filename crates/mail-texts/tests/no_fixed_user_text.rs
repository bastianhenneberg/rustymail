//! No text a person reads is a literal in the code any more: it comes from
//! `texts/*.toml`.
//!
//! A literal counts as user text if
//! - it has a German mark: an umlaut, ß, „“, or a German function word
//!   ("nicht", "kein", "für" …), or
//! - it reads like text (several words, or one that starts with a capital)
//!   and has a word the German texts of `texts/*.toml` use and the English
//!   ones never do. "Verbindung abgebrochen" has no mark; its words are in
//!   the source. A single lowercase word is not enough: element ids and
//!   stored names look like that ("antworten", "bild"), or
//! - it stands where a UI shows text (`.label("…")`, `Text("…")`,
//!   `contentDescription = "…"` …) and has a letter in it — this catches
//!   English, too.
//!
//! Not looked at: comments, tests, log calls. A literal that must stay — a
//! pattern that recognises foreign mail, a name stored on a server — carries
//! `i18n: keep — <reason>` on its line. A list of such patterns stands
//! between `// i18n: keep-start — <reason>` and `// i18n: keep-end`.
//!
//! Every directory with source code is checked, or it stands in
//! `WITHOUT_USER_TEXT` with the reason why nobody reads its literals. A new
//! crate in neither list fails `every_directory_is_converted`.

mod generator;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Checked: no user text may be a literal here.
const CONVERTED: &[&str] = &[
    "crates/mail-core/src",
    "crates/mail-proto/src",
    "crates/mail-ai/src",
    "crates/mail-assistant/src",
    "crates/mail-tasks/src",
    "crates/mail-html/src",
    "crates/mail-sync/src",
    "crates/mail-store/src",
    "apps/ios/RustyMail",
    "apps/android/app/src/main",
    "apps/desktop/src",
];

/// Not checked, with the reason.
const WITHOUT_USER_TEXT: &[(&str, &str)] = &[
    (
        "crates/mail-crypto/src",
        "no text for a person; nothing calls it yet",
    ),
    (
        "crates/mail-fetcher/src",
        "for nanohive-mail; RustyMail shows none of its errors",
    ),
    (
        "crates/mail-provenance/src",
        "for nanohive-mail; RustyMail does not use it",
    ),
    ("crates/mail-texts/src", "the texts themselves"),
    ("bindings/mail-ffi/src", "only re-exports mail-core"),
];

/// Fewer files than this means the walk has broken (an empty walk finds
/// nothing and passes). mail-core alone has 35 outside its tests.
const AT_LEAST_FILES: usize = 30;

const GERMAN_WORDS: &[&str] = &[
    "nicht", "kein", "keine", "keinen", "ist", "sind", "und", "oder", "mit", "für", "ohne",
    "bitte", "wird", "wurde", "gibt", "noch", "schon", "beim", "zum", "zur", "dem", "den", "eine",
    "einen", "sich", "aus", "von", "der", "das", "dieser", "diese", "neu", "alle",
];

const UI_CALLS: &[&str] = &[
    // Rust (GPUI, gpui-kit)
    ".label(",
    ".child(",
    ".tooltip(",
    ".placeholder(",
    ".title(",
    "Button::new(",
    // Kotlin (Compose)
    "Text(",
    "text = ",
    "label = ",
    "title = ",
    "contentDescription = ",
    "placeholder = ",
    // Swift (SwiftUI)
    "Button(",
    "Label(",
    "Toggle(",
    "Section(",
    "TextField(",
    "SecureField(",
    ".navigationTitle(",
    ".alert(",
    ".confirmationDialog(",
    ".accessibilityLabel(",
];

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The string literals of one line: `"…"` with escapes, Rust raw strings.
fn literals(line: &str) -> Vec<(usize, String)> {
    let bytes: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == '"' {
            let start = i;
            let mut text = String::new();
            i += 1;
            while i < bytes.len() && bytes[i] != '"' {
                if bytes[i] == '\\' && i + 1 < bytes.len() {
                    // Kept as written: `\(` opens a Swift interpolation.
                    text.push(bytes[i]);
                    text.push(bytes[i + 1]);
                    i += 2;
                    continue;
                }
                text.push(bytes[i]);
                i += 1;
            }
            out.push((start, text));
        }
        i += 1;
    }
    out
}

fn german(text: &str) -> bool {
    if text.chars().any(|c| "äöüÄÖÜß„“".contains(c)) {
        return true;
    }
    text.split(|c: char| !c.is_alphabetic())
        .any(|word| GERMAN_WORDS.contains(&word.to_lowercase().as_str()))
        || german_phrase(text)
}

/// Reads like text and has a word only the German texts use. Words are what
/// stands between spaces, so `class="rustymail-signatur"` and SQL's
/// `state = 'beendet'` are none.
fn german_phrase(text: &str) -> bool {
    let text = strip_placeholders(&text.replace("\\n", " "));
    let text = text.trim();
    let several = text.contains(' ');
    let capitalized = text.starts_with(char::is_uppercase) && text.contains(char::is_lowercase);
    (several || capitalized)
        && text.split_whitespace().any(|word| {
            let word = word.trim_matches(|c: char| ".,:;!?()…—".contains(c));
            only_german().contains(&word.to_lowercase())
        })
}

/// The words of the German texts in `texts/*.toml` that no English one uses.
/// They grow with the source, so nobody has to keep a list.
fn only_german() -> &'static BTreeSet<String> {
    static WORDS: OnceLock<BTreeSet<String>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let texts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("texts");
        let entries = generator::read_all(&texts).unwrap_or_else(|e| panic!("{e}"));
        let english = words(entries.iter().map(|e| &e.en));
        words(entries.iter().map(|e| &e.de))
            .difference(&english)
            .cloned()
            .collect()
    })
}

fn words<'a>(all: impl Iterator<Item = &'a generator::Forms>) -> BTreeSet<String> {
    all.flat_map(|forms| match forms {
        generator::Forms::One(text) => vec![text],
        generator::Forms::Plural { one, other } => vec![one, other],
    })
    .flatten()
    .filter_map(|piece| match piece {
        generator::Piece::Text(text) => Some(text),
        generator::Piece::Value { .. } => None,
    })
    .flat_map(|text| text.split(|c: char| !c.is_alphabetic()))
    .filter(|word| word.chars().count() > 1)
    .map(str::to_lowercase)
    .collect()
}

/// Text in a UI call: a letter that is not only part of a placeholder.
fn ui_text(text: &str) -> bool {
    let without = strip_placeholders(text);
    without.chars().filter(|c| c.is_alphabetic()).count() >= 2
}

fn strip_placeholders(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '{' => depth += 1,
            '\\' if chars.get(i + 1) == Some(&'(') => {
                // Swift interpolation \(…), parentheses may nest.
                let mut level = 0;
                i += 1;
                while i < chars.len() {
                    match chars[i] {
                        '(' => level += 1,
                        ')' => {
                            level -= 1;
                            if level == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            '}' if depth > 0 => depth -= 1,
            '$' if chars
                .get(i + 1)
                .is_some_and(|n| n.is_alphabetic() || *n == '{') =>
            {
                // Kotlin template: $name or ${…}
                i += 1;
                if chars.get(i) == Some(&'{') {
                    depth += 1;
                } else {
                    while chars
                        .get(i)
                        .is_some_and(|n| n.is_alphanumeric() || *n == '_' || *n == '.')
                    {
                        i += 1;
                    }
                    continue;
                }
            }
            _ if depth == 0 => out.push(c),
            _ => {}
        }
        i += 1;
    }
    out
}

#[derive(Debug, PartialEq)]
struct Finding {
    file: String,
    line: usize,
    text: String,
}

/// Finds user text in one source file. `name` decides the language.
fn scan(name: &str, source: &str) -> Vec<Finding> {
    let rust = name.ends_with(".rs");
    let mut findings = Vec::new();
    let mut in_block_comment = false;
    let mut in_log = false;
    let mut in_kept_block = false;
    // Rust: a top-level test module is test code, up to its closing brace
    // in the first column. Code may follow it (mail-proto's imap.rs has
    // 500 lines after its tests).
    let mut after_cfg_test = false;
    let mut in_test_module = false;
    for (number, line) in source.lines().enumerate() {
        let trimmed = line.trim_start();
        if rust {
            if in_test_module {
                in_test_module = line != "}";
                continue;
            }
            let module = ["mod ", "pub mod ", "pub(crate) mod "]
                .iter()
                .any(|start| line.starts_with(start));
            if after_cfg_test && module && line.ends_with('{') {
                in_test_module = true;
                continue;
            }
            // `#[cfg(test)]`, and `#[cfg(all(test, unix))]` for tests that
            // need a platform; never `#[cfg(not(test))]`.
            after_cfg_test = line == "#[cfg(test)]" || line.starts_with("#[cfg(all(test");
        }
        if line.contains("i18n: keep-start") {
            in_kept_block = true;
            continue;
        }
        if line.contains("i18n: keep-end") {
            in_kept_block = false;
            continue;
        }
        if in_block_comment {
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("/*") {
            in_block_comment = !trimmed.contains("*/");
            continue;
        }
        if trimmed.starts_with("//") || trimmed.starts_with('*') || trimmed.starts_with("#[doc") {
            continue;
        }
        if in_kept_block || line.contains("i18n: keep") {
            continue;
        }
        let is_log = [
            "tracing::",
            "trace!(",
            "debug!(",
            "info!(",
            "warn!(",
            "error!(",
            "Log.",
            "logger.",
            "Logger(",
            "os_log(",
            "print(",
            "println!(",
            "eprintln!(",
        ]
        .iter()
        .any(|call| trimmed.contains(call))
            && !trimmed.starts_with("#[error");
        if is_log || in_log {
            // A log call may span lines; it ends with `);` or `)`.
            in_log =
                !(trimmed.ends_with(");") || trimmed.ends_with(')') || trimmed.ends_with("),"));
            continue;
        }
        // The code before a trailing comment.
        for (start, text) in literals(line) {
            if let Some(comment) = line.find("//")
                && comment < start
                && !line[..comment].contains('"')
            {
                break;
            }
            let before = &line[..line.char_indices().nth(start).map_or(0, |(i, _)| i)];
            let in_ui_call = UI_CALLS
                .iter()
                .any(|call| before.trim_end().ends_with(call.trim_end()))
                || UI_CALLS.iter().any(|call| before.ends_with(call));
            if german(&text) || (in_ui_call && ui_text(&text)) {
                findings.push(Finding {
                    file: name.to_owned(),
                    line: number + 1,
                    text,
                });
            }
        }
    }
    findings
}

fn is_test_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.contains("/tests/")
        || text.contains("/test/")
        || path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().to_lowercase().contains("test"))
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !path.ends_with("generated") && !path.ends_with("build") {
                walk(&path, files);
            }
        } else if path
            .extension()
            .is_some_and(|ext| ext == "rs" || ext == "kt" || ext == "swift")
            && !is_test_path(&path)
        {
            files.push(path);
        }
    }
}

fn scan_dirs(dirs: &[&str]) -> (usize, Vec<Finding>) {
    let mut files = Vec::new();
    for dir in dirs {
        walk(&repo().join(dir), &mut files);
    }
    let mut findings = Vec::new();
    for file in &files {
        let source = std::fs::read_to_string(file).unwrap_or_default();
        let name = file
            .strip_prefix(repo())
            .unwrap_or(file)
            .to_string_lossy()
            .into_owned();
        findings.extend(scan(&name, &source));
    }
    (files.len(), findings)
}

#[test]
fn converted_directories_have_no_fixed_user_text() {
    let (files, findings) = scan_dirs(CONVERTED);
    assert!(files >= AT_LEAST_FILES, "only {files} files read");
    let list: Vec<String> = findings
        .iter()
        .map(|f| format!("{}:{}: {:?}", f.file, f.line, f.text))
        .collect();
    assert!(
        list.is_empty(),
        "{} fixed user texts — move them to crates/mail-texts/texts/*.toml, \
         or mark the line `// i18n: keep — <reason>`:\n{}",
        list.len(),
        list.join("\n")
    );
}

/// Every directory with source code is checked or says why not.
#[test]
fn every_directory_is_converted() {
    let mut unlisted = Vec::new();
    for parent in ["crates", "bindings", "apps"] {
        let found = std::fs::read_dir(repo().join(parent)).expect("read the repository");
        for dir in found.flatten().filter(|dir| dir.path().is_dir()) {
            let dir = format!("{parent}/{}", dir.file_name().to_string_lossy());
            let listed = CONVERTED
                .iter()
                .chain(WITHOUT_USER_TEXT.iter().map(|(dir, _)| dir))
                .any(|path| path.starts_with(&format!("{dir}/")));
            if !listed {
                unlisted.push(dir);
            }
        }
    }
    assert!(
        unlisted.is_empty(),
        "in neither CONVERTED nor WITHOUT_USER_TEXT: {}",
        unlisted.join(", ")
    );
}

// ---------------------------------------------------------------- counter-proofs

#[test]
fn a_planted_text_is_found_in_every_language() {
    let rust = "fn view() {\n    div().child(\"Speichern\");\n    Button::new(\"x\").label(\"Save\");\n}\n";
    let found = scan("planted.rs", rust);
    assert_eq!(
        found.iter().map(|f| f.text.as_str()).collect::<Vec<_>>(),
        ["Speichern", "Save"]
    );

    let kotlin = "@Composable\nfun Knopf() {\n    Text(\"Save\")\n    val hint = \"Das geht nicht\"\n    Text(\"$count\")\n}\n";
    let found = scan("Planted.kt", kotlin);
    assert_eq!(
        found.iter().map(|f| f.text.as_str()).collect::<Vec<_>>(),
        ["Save", "Das geht nicht"]
    );

    let swift = "var body: some View {\n    Button(\"Löschen\") {}\n    Text(\"\\(count)\")\n}\n";
    let found = scan("Planted.swift", swift);
    assert_eq!(
        found.iter().map(|f| f.text.as_str()).collect::<Vec<_>>(),
        ["Löschen"]
    );
}

#[test]
fn german_without_a_mark_is_found_by_the_words_of_the_source() {
    for word in [
        "abgelehnt",
        "anlegen",
        "auf",
        "bild",
        "nach",
        "unbekannt",
        "unter",
        "verbindung",
        "zu",
    ] {
        assert!(only_german().contains(word), "{word} is not in the source");
    }
    for text in [
        "Verbindung abgebrochen",
        "Bild zu gross",
        "Ordner anlegen",
        "Suche abgelehnt: {reason}",
        "Unbekannt",
    ] {
        let source = format!("fn f() {{\n    fail(\"{text}\");\n}}\n");
        assert_eq!(scan("planted.rs", &source).len(), 1, "{text} not found");
    }
    // Ids, stored names, SQL, markup and English are no German text.
    for text in [
        "antworten",
        "konto-einrichten",
        "leiste {width}\\n",
        "UPDATE drafts SET state = 'beendet', changed_at = ?2",
        "<div class=\\\"rustymail-signatur\\\" id=\\\"x\\\">",
        "Connection closed by the server",
    ] {
        let source = format!("fn f() {{\n    call(\"{text}\");\n}}\n");
        assert_eq!(scan("ok.rs", &source), Vec::new(), "{text}");
    }
}

#[test]
fn comments_logs_tests_and_marked_lines_are_not_user_text() {
    let rust = "\
/// Zeigt „Heute“ an.
// nicht übersetzt
fn f() {
    tracing::warn!(%error, \"Ordner nicht lesbar\");
    tracing::info!(
        \"über mehrere Zeilen\"
    );
    const FOLDER: &str = \"Schlummern\"; // i18n: keep — server name
    // i18n: keep-start — greetings in foreign mail
    let closings = [
        \"viele grüße\",
    ];
    // i18n: keep-end
    let key = \"konto:zugang\";
}

#[cfg(test)]
mod tests {
    fn t() { assert_eq!(x, \"Für dich\"); }
}
";
    assert_eq!(scan("ok.rs", rust), Vec::new());
    // Without its end the block would hide everything after it; with the
    // end, a text after it is found again.
    let after = format!("{rust}fn g() {{ div().child(\"Zurück\"); }}\n");
    assert_eq!(
        scan("after.rs", &after.replace("#[cfg(test)]", "#[cfg(nope)]")).len(),
        2
    );
}

#[test]
fn code_after_a_test_module_is_still_read() {
    let rust = "\
fn f() {}

#[cfg(test)]
mod tests {
    fn t() { assert_eq!(x, \"Für dich\"); }
}

fn g() {
    fail(\"der Server antwortet nicht\");
}
";
    let found = scan("middle.rs", rust);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].line, 9);
}

#[test]
fn a_test_module_with_visibility_or_platform_is_test_code() {
    let rust = "\
#[cfg(test)]
pub(crate) mod tests {
    fn t() { assert_eq!(x, \"Für dich\"); }
}

#[cfg(all(test, unix))]
mod unix_tests {
    fn t() { assert_eq!(x, \"nicht löschbar\"); }
}

#[cfg(not(test))]
mod real {
    fn f() { fail(\"der Server antwortet nicht\"); }
}
";
    let found = scan("forms.rs", rust);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].line, 13);
}

#[test]
fn every_listed_directory_exists() {
    let dirs = WITHOUT_USER_TEXT
        .iter()
        .map(|(dir, _)| *dir)
        .chain(CONVERTED.iter().copied());
    for dir in dirs {
        assert!(repo().join(dir).is_dir(), "{dir} does not exist");
    }
}
