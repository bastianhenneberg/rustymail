//! The generated files match `texts/*.toml`.
//!
//! `TEXTS_WRITE=1 cargo test -p mail-texts` writes them first. Without it the
//! test fails on the first file that differs and names the command.

mod generator;

use std::path::{Path, PathBuf};

/// Whether Android's `strings.xml` is generated into the app. Off until the
/// Android step (I3) moves the app onto it: Lint builds with
/// `UnusedResources` as an error, so a file the app does not use yet would
/// break the build.
const ANDROID_LIVE: bool = false;

/// Whether `Localizable.xcstrings` and `T.swift` are generated into the iOS
/// app. Off until the iOS step (I4) adds them to the project.
const IOS_LIVE: bool = false;

/// Fewer entries than this means the reader has broken, not that the texts
/// are gone (an empty source would make every check here pass). Raised with
/// each step: I1 ≥ 350, at the end ≥ 1,000.
const AT_LEAST: usize = 380;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn repo() -> PathBuf {
    crate_dir().join("../..")
}

/// Compares or, with `TEXTS_WRITE`, writes. Returns the problem, if any.
fn check(path: &Path, expected: &str) -> Option<String> {
    if std::env::var_os("TEXTS_WRITE").is_some() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).expect("create directory");
        }
        std::fs::write(path, expected).expect("write generated file");
        return None;
    }
    match std::fs::read_to_string(path) {
        Ok(found) if found == expected => None,
        Ok(_) => Some(format!("{} is out of date", path.display())),
        Err(e) => Some(format!("{}: {e}", path.display())),
    }
}

#[test]
fn generated_files_match_the_source() {
    let entries = generator::read_all(&crate_dir().join("texts")).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        entries.len() >= AT_LEAST,
        "only {} entries read, expected at least {AT_LEAST}",
        entries.len()
    );

    let generated = crate_dir().join("src/generated");
    let mut problems = Vec::new();
    let mut files = vec![(generated.join("mod.rs"), generator::rust_mod(&entries))];
    for (file, _) in generator::FILES {
        if entries.iter().any(|e| e.file == file && e.in_rust()) {
            files.push((
                generated.join(format!("{file}_texts.rs")),
                generator::rust_file(file, &entries),
            ));
        }
    }
    if ANDROID_LIVE {
        let res = repo().join("apps/android/app/src/main/res");
        files.push((
            res.join("values/strings.xml"),
            generator::android_strings(&entries, false),
        ));
        files.push((
            res.join("values-en/strings.xml"),
            generator::android_strings(&entries, true),
        ));
    }
    if IOS_LIVE {
        let app = repo().join("apps/ios/RustyMail");
        files.push((
            app.join("Localizable.xcstrings"),
            generator::ios_catalog(&entries),
        ));
        files.push((
            app.join("Oberflaeche/T.swift"),
            generator::ios_accessors(&entries),
        ));
    }
    for (path, content) in &files {
        problems.extend(check(path, content));
    }
    // A generated Rust file whose source file is gone would linger unnoticed.
    if let Ok(dir) = std::fs::read_dir(&generated) {
        for item in dir.flatten() {
            if !files.iter().any(|(path, _)| path == &item.path()) {
                problems.push(format!("{} has no source any more", item.path().display()));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{}\nRegenerate with: TEXTS_WRITE=1 cargo test -p mail-texts",
        problems.join("\n")
    );
}

/// Until the apps use them, the Android and iOS files are only rendered here.
/// That keeps the generator honest for I3 and I4: every key in both
/// languages, in both files.
#[test]
fn android_and_ios_output_has_every_key_in_both_languages() {
    let entries = generator::read_all(&crate_dir().join("texts")).unwrap_or_else(|e| panic!("{e}"));
    let android: Vec<_> = entries.iter().filter(|e| e.on("android")).collect();
    let ios: Vec<_> = entries.iter().filter(|e| e.on("ios")).collect();
    assert!(
        android.len() >= 150,
        "only {} Android entries",
        android.len()
    );
    assert!(ios.len() >= 150, "only {} iOS entries", ios.len());

    for english in [false, true] {
        let xml = generator::android_strings(&entries, english);
        for entry in &android {
            assert!(
                xml.contains(&format!(" name=\"{}\"", entry.key)),
                "{} missing in strings.xml (english: {english})",
                entry.key
            );
        }
    }
    let catalog = generator::ios_catalog(&entries);
    let accessors = generator::ios_accessors(&entries);
    for entry in &ios {
        assert!(
            catalog.contains(&format!("\"{}\" : {{", entry.key)),
            "{}",
            entry.key
        );
    }
    let states = catalog.matches("\"state\" : \"translated\"").count();
    let plurals = ios.iter().filter(|e| e.plural.is_some()).count();
    assert_eq!(
        states,
        2 * (ios.len() + plurals),
        "a localization without state"
    );
    assert_eq!(accessors.matches("NSLocalizedString(").count(), ios.len());
}
