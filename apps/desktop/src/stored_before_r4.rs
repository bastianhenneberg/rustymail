//! What the desktop app wrote before the English rename (#11774, R4, at
//! 4eb9e3f) must still read the same, and writing it again must give the
//! same bytes.
//!
//! `tests/fixtures/before_r4/data` was written once by that old code: dark
//! mode, the Beehive color scheme, both pane widths, a serif mail font with
//! a named font, newest first, three collapsed or open accounts,
//! notifications off. `tresor.hex` holds the Windows keyring entries the
//! old `Verteilt` store wrote, one whole and one split into parts, as
//! `name<TAB>hex` lines.

// i18n: keep-start — test code only: `#[cfg(test)] mod stored_before_r4;` in main.rs

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mail_html::{DefaultFont, GenericFamily};

use crate::color_scheme::ColorScheme;
use crate::keyring_store::{Distributed, RawStore};
use crate::notification::Notifications;
use crate::pane_widths::PaneWidths;
use crate::sidebar_collapse::CollapseState;
use crate::timeline::TimeOrder;
use crate::{ColorMode, mail_font, pane_widths};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/before_r4/data")
}

/// The data directory as `file()` takes it: the stored names come from the
/// code under test, not from this test.
fn fixture_dir() -> String {
    fixture().to_str().expect("utf8 path").to_owned()
}

fn empty_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("rustymail-before-r4-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Writes with today's code into `dir` and compares with the old file of
/// the same name, byte for byte.
fn same_bytes(stored: &Path, dir: &Path, write: impl FnOnce(&Path) -> std::io::Result<()>) {
    let name = stored.file_name().expect("file name");
    let target = dir.join(name);
    write(&target).expect("write");
    assert_eq!(
        String::from_utf8_lossy(&bytes(&target)),
        String::from_utf8_lossy(&bytes(stored)),
        "{name:?} is written differently than before R4"
    );
}

#[test]
fn every_setting_from_before_r4_reads_the_same() {
    let dir = fixture_dir();

    assert_eq!(
        ColorMode::file().file_name().and_then(|n| n.to_str()),
        Some("darstellung")
    );
    assert_eq!(
        ColorMode::read_from(&fixture().join("darstellung")),
        ColorMode::Dark
    );
    assert_eq!(
        ColorScheme::read_from(&ColorScheme::file(&dir)),
        ColorScheme::Beehive
    );
    assert_eq!(
        pane_widths::read_from(&pane_widths::file(&dir)),
        PaneWidths {
            sidebar: Some(212.5),
            list: Some(431.0),
        }
    );
    assert_eq!(
        mail_font::read_from(&mail_font::file(&dir)),
        DefaultFont {
            generic_family: GenericFamily::Serif,
            font: Some("DejaVu Serif".to_owned()),
        }
    );
    assert_eq!(
        TimeOrder::read_from(&TimeOrder::file(&dir)),
        TimeOrder::NewestFirst
    );
    let collapse = CollapseState::read_from(&CollapseState::file(&dir));
    assert!(collapse.is_open("konto-a"));
    assert!(!collapse.is_open("konto-b"));
    assert!(collapse.is_open("konto-c"));
    assert_eq!(
        Notifications::read_from(&Notifications::file(&dir)),
        Notifications { on: false }
    );
}

#[test]
fn every_setting_is_written_back_as_before_r4() {
    let dir = fixture_dir();
    let out = empty_dir("written");

    same_bytes(&fixture().join("darstellung"), &out, |target| {
        ColorMode::read_from(&fixture().join("darstellung")).save_to(target)
    });
    same_bytes(&ColorScheme::file(&dir), &out, |target| {
        ColorScheme::read_from(&ColorScheme::file(&dir)).save_to(target)
    });
    same_bytes(&pane_widths::file(&dir), &out, |target| {
        pane_widths::save_to(&pane_widths::read_from(&pane_widths::file(&dir)), target)
    });
    same_bytes(&mail_font::file(&dir), &out, |target| {
        mail_font::save_to(&mail_font::read_from(&mail_font::file(&dir)), target)
    });
    same_bytes(&TimeOrder::file(&dir), &out, |target| {
        TimeOrder::read_from(&TimeOrder::file(&dir)).save_to(target)
    });
    same_bytes(&CollapseState::file(&dir), &out, |target| {
        CollapseState::read_from(&CollapseState::file(&dir)).save_to(target)
    });
    same_bytes(&Notifications::file(&dir), &out, |target| {
        Notifications::read_from(&Notifications::file(&dir)).save_to(target)
    });

    std::fs::remove_dir_all(out).expect("clean up");
}

/// The raw Windows store, as a table of what the old code wrote.
struct Table(RefCell<BTreeMap<String, Vec<u8>>>);

impl RawStore for Table {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.borrow().get(name).cloned())
    }

    fn write(&self, name: &str, content: &[u8]) -> Result<(), String> {
        self.0
            .borrow_mut()
            .insert(name.to_owned(), content.to_vec());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        self.0.borrow_mut().remove(name);
        Ok(())
    }
}

fn old_keyring() -> BTreeMap<String, Vec<u8>> {
    std::fs::read_to_string(fixture().join("tresor.hex"))
        .expect("read tresor.hex")
        .lines()
        .map(|line| {
            let (name, hex) = line.split_once('\t').expect("name<TAB>hex");
            let content = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
                .collect();
            (name.to_owned(), content)
        })
        .collect()
}

#[test]
fn the_windows_keyring_from_before_r4_reads_the_same() {
    let old = old_keyring();
    let keyring = Distributed::new(Table(RefCell::new(old.clone())));

    assert_eq!(
        keyring.read("assistent:anthropic").expect("read"),
        Some("kurz-äöü".to_owned())
    );
    assert_eq!(
        keyring.read("konto:konto-a:zugang").expect("read"),
        Some("ein-langes-refresh-token-0123456789-ÄÖÜ".to_owned())
    );

    // A whole entry is written as before. A split one is not compared: its
    // version comes from the clock.
    let again = Distributed::new(Table(RefCell::default()));
    again
        .write("assistent:anthropic", "kurz-äöü")
        .expect("write");
    assert_eq!(
        again.store.0.borrow().get("assistent:anthropic"),
        old.get("assistent:anthropic")
    );
}

#[derive(Default)]
struct Deleted(Mutex<Vec<String>>);

impl mail_core::Keyring for Deleted {
    fn read(&self, _id: String) -> mail_core::Result<Option<String>> {
        Ok(None)
    }

    fn write(&self, _id: String, _secret: String) -> mail_core::Result<()> {
        Ok(())
    }

    fn delete(&self, id: String) -> mail_core::Result<()> {
        self.0.lock().expect("lock").push(id);
        Ok(())
    }
}

#[test]
fn the_names_outside_the_settings_stay() {
    assert_eq!(crate::SERVICE, "rustymail");
    assert_eq!(
        crate::cache().file_name().and_then(|n| n.to_str()),
        Some("anhaenge")
    );

    // The leftover of the old nanohive link: the file `nanohive` in the
    // data directory and the key `nanohive:zugang`.
    let dir = empty_dir("legacy");
    std::fs::write(dir.join("nanohive"), "").expect("write");
    let keyring = Deleted::default();
    crate::legacy_cleanup::clean_up(&keyring, &dir);
    assert_eq!(*keyring.0.lock().expect("lock"), ["nanohive:zugang"]);
    assert!(!dir.join("nanohive").exists());
    std::fs::remove_dir_all(dir).expect("clean up");
}

// i18n: keep-end
