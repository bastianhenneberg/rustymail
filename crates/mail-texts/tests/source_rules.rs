//! The rules the generator enforces on `texts/*.toml`, each with an input that
//! breaks it. These are the counter-proofs for `generated_is_current.rs`: the
//! real source passes there only because a broken one fails here.

mod generator;

use generator::{Forms, Piece, parse_file, parse_template};

fn error(file: &str, source: &str) -> String {
    match parse_file(file, source) {
        Ok(entries) => panic!("accepted: {entries:?}"),
        Err(e) => e,
    }
}

#[test]
fn a_missing_english_text_is_refused() {
    let e = error("core", "[reply]\nde = \"Antworten\"\n");
    assert!(e.contains("has no `en`"), "{e}");
}

#[test]
fn a_missing_german_text_is_refused() {
    let e = error("core", "[reply]\nen = \"Reply\"\n");
    assert!(e.contains("has no `de`"), "{e}");
}

#[test]
fn an_empty_text_is_refused() {
    let e = error("core", "[reply]\nde = \"Antworten\"\nen = \"  \"\n");
    assert!(e.contains("is empty"), "{e}");
}

#[test]
fn placeholders_must_match_between_the_languages() {
    let e = error(
        "core",
        "[gone]\nde = \"Konto {account} fehlt\"\nen = \"Account {acount} is missing\"\n",
    );
    assert!(e.contains("placeholders"), "{e}");
}

#[test]
fn a_plural_needs_both_forms_in_both_languages() {
    let e = error(
        "core",
        "[n]\nde.one = \"1 Bild\"\nde.other = \"{n:n} Bilder\"\nen = \"{n:n} images\"\n",
    );
    assert!(e.contains("one language has"), "{e}");
    let e = error(
        "core",
        "[n]\nde.other = \"{n:n} Bilder\"\nen.other = \"{n:n} images\"\nen.one = \"1 image\"\n",
    );
    assert!(e.contains("needs both"), "{e}");
    let e = error(
        "core",
        "[n]\nde.one = \"x\"\nde.other = \"{n:n}\"\nde.few = \"y\"\nen.one = \"x\"\nen.other = \"{n:n}\"\n",
    );
    assert!(e.contains("only know"), "{e}");
}

#[test]
fn shared_entries_name_their_platforms_and_others_do_not() {
    let e = error("shared", "[reply]\nde = \"Antworten\"\nen = \"Reply\"\n");
    assert!(e.contains("needs `on`"), "{e}");
    let e = error(
        "shared",
        "[reply]\nde = \"A\"\nen = \"R\"\non = [\"windows\"]\n",
    );
    assert!(e.contains("unknown platform"), "{e}");
    let e = error("core", "[reply]\nde = \"A\"\nen = \"R\"\non = [\"ios\"]\n");
    assert!(e.contains("only in shared"), "{e}");
}

#[test]
fn keys_and_placeholders_are_snake_case() {
    assert!(error("core", "[Reply]\nde = \"A\"\nen = \"R\"\n").contains("snake_case"));
    assert!(
        error(
            "core",
            "[reply]\nde = \"A\"\nen = \"R\"\n[reply_in]\nde = \"A\"\nen = \"R\"\n"
        )
        .contains("clashes")
    );
    assert!(error("core", "[language]\nde = \"A\"\nen = \"R\"\n").contains("clashes"));
    // Ending in `_in` alone is fine: `logged_in` has no `logged` beside it.
    assert!(parse_file("core", "[logged_in]\nde = \"A\"\nen = \"R\"\n").is_ok());
    assert!(parse_template("Hallo {Name}").is_err());
    assert!(parse_template("Hallo {name:x}").is_err());
    assert!(parse_template("offen {").is_err());
}

#[test]
fn doubled_braces_are_text() {
    assert_eq!(
        parse_template("{{x}} {y:n}").unwrap(),
        vec![
            Piece::Text("{x} ".into()),
            Piece::Value {
                name: "y".into(),
                number: true
            }
        ]
    );
}

#[test]
fn an_entry_reads_with_its_placeholders_in_german_order() {
    let entries = parse_file(
        "core",
        "[progress]\nde = \"{done:n} von {total:n} {what}\"\nen = \"{what}: {done:n} of {total:n}\"\n",
    )
    .unwrap();
    let names: Vec<&str> = entries[0].params.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["done", "total", "what"]);
    assert!(matches!(entries[0].de, Forms::One(_)));
}

#[test]
fn the_generated_texts_place_english_placeholders_by_position() {
    let entries = parse_file(
        "shared",
        "[progress]\nde = \"{done:n} von {total:n} {what}\"\nen = \"{what}: {done:n} of {total:n}\"\non = [\"android\", \"ios\", \"desktop\"]\n",
    )
    .unwrap();
    let xml = generator::android_strings(&entries, true);
    assert!(xml.contains(">%3$s: %1$d of %2$d<"), "{xml}");
    let catalog = generator::ios_catalog(&entries);
    assert!(catalog.contains("\"%3$@: %1$lld of %2$lld\""), "{catalog}");
    let rust = generator::rust_file("shared", &entries);
    assert!(
        rust.contains(
            "format!(\"{what}: {done} of {total}\", what = what, done = done, total = total)"
        ),
        "{rust}"
    );
}

#[test]
fn android_text_is_escaped() {
    let entries = parse_file(
        "android",
        "[a]\nde = \"Don't <b> & \\\"x\\\" 100%\"\nen = \"@home\"\n",
    )
    .unwrap();
    let de = generator::android_strings(&entries, false);
    assert!(
        de.contains(
            r#"<string name="a" formatted="false">Don\'t &lt;b&gt; &amp; \"x\" 100%</string>"#
        ),
        "{de}"
    );
    let en = generator::android_strings(&entries, true);
    assert!(en.contains(r#">\@home<"#), "{en}");
}

#[test]
fn a_key_in_two_files_is_refused() {
    let dir = std::env::temp_dir().join(format!("mail-texts-twice-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("core.toml"), "[reply]\nde = \"A\"\nen = \"R\"\n").unwrap();
    std::fs::write(
        dir.join("desktop.toml"),
        "[reply]\nde = \"A\"\nen = \"R\"\n",
    )
    .unwrap();
    let e = generator::read_all(&dir).unwrap_err();
    std::fs::remove_dir_all(&dir).ok();
    assert!(e.contains("is in core.toml and in desktop.toml"), "{e}");
}
