//! Secrets that do not fit into one entry of the Windows Credential Manager
//! (Bug #1841).
//!
//! An entry there holds at most 2560 bytes (`CRED_MAX_CREDENTIAL_BLOB_SIZE`).
//! `keyring` stores a password as UTF-16 — so only 1280 characters fit, and
//! a refresh token from Microsoft can be longer. If it does not fit, the
//! login fails, or on renewal the old token stays behind until it expires.
//!
//! Hence, here:
//!
//! - **UTF-8 bytes instead of UTF-16** (`set_secret`): twice as much room.
//! - **If even that is not enough, spread over several entries.** The main
//!   entry then says how many parts there are and which version they belong
//!   to. New parts are stored under a new version BEFORE the main entry
//!   points to them; only after that do the old ones go. If it breaks off in
//!   between, the old version stays valid in full.
//! - **Old entries stay readable.** What `set_password` stored as UTF-16 does
//!   not carry the marker below and is read as UTF-16.
//!
//! The logic has no `cfg`, so that it is tested on every system. Only which
//! keyring uses it is under `cfg(windows)` at the end.
#![cfg_attr(not(windows), allow(dead_code))]

/// This is how much an entry in the Windows Credential Manager holds.
pub(crate) const ENTRY_MAX: usize = 2560;

/// Every entry in this format starts with this. Read as UTF-16LE it is
/// U+FFFE, a noncharacter — an old secret stored with `set_password` never
/// starts like that.
const MARKER: [u8; 2] = [0xFE, 0xFF];
const WHOLE: u8 = b'G';
const PARTS: u8 = b'T';

/// The raw store: bytes under a name. On Windows an entry in the Credential
/// Manager, in the test a table.
pub(crate) trait RawStore {
    /// `Ok(None)`: there is no entry of this name.
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String>;
    fn write(&self, name: &str, content: &[u8]) -> Result<(), String>;
    /// Deleting a missing one is not an error.
    fn delete(&self, name: &str) -> Result<(), String>;
}

/// What is in the main entry.
#[derive(Debug, PartialEq, Eq)]
enum Header {
    Whole(Vec<u8>),
    Parts {
        version: String,
        count: usize,
    },
    /// From `set_password`: UTF-16LE.
    Legacy(String),
}

fn read_header(raw: &[u8]) -> Result<Header, String> {
    match raw {
        [0xFE, 0xFF, WHOLE, rest @ ..] => Ok(Header::Whole(rest.to_vec())),
        [0xFE, 0xFF, PARTS, rest @ ..] => {
            let text = std::str::from_utf8(rest)
                .map_err(|_| mail_texts::keyring_header_unreadable().to_owned())?;
            let (version, count) = text
                .split_once(':')
                .ok_or_else(|| mail_texts::keyring_header_without_count().to_owned())?;
            let count = count
                .parse()
                .map_err(|_| mail_texts::keyring_part_count_unreadable().to_owned())?;
            Ok(Header::Parts {
                version: version.to_owned(),
                count,
            })
        }
        alt => {
            if alt.len() % 2 != 0 {
                return Err(mail_texts::keyring_legacy_not_utf16().to_owned());
            }
            let chars: Vec<u16> = alt
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            String::from_utf16(&chars)
                .map(Header::Legacy)
                .map_err(|_| mail_texts::keyring_legacy_not_utf16().to_owned())
        }
    }
}

fn part_name(name: &str, version: &str, position: usize) -> String {
    format!("{name}#teil.{version}.{position}")
}

/// A keyring on top of a `RawStore` that holds secrets of any length.
pub(crate) struct Distributed<S> {
    pub store: S,
    /// How much an entry holds. Only the test sets something else.
    pub max: usize,
}

impl<S: RawStore> Distributed<S> {
    pub(crate) fn new(store: S) -> Self {
        Self {
            store,
            max: ENTRY_MAX,
        }
    }

    pub(crate) fn read(&self, name: &str) -> Result<Option<String>, String> {
        let Some(raw) = self.store.read(name)? else {
            return Ok(None);
        };
        let bytes = match read_header(&raw)? {
            Header::Legacy(text) => return Ok(Some(text)),
            Header::Whole(bytes) => bytes,
            Header::Parts { version, count } => {
                let mut bytes = Vec::new();
                for position in 0..count {
                    let part = self
                        .store
                        .read(&part_name(name, &version, position))?
                        .ok_or_else(|| {
                            mail_texts::keyring_part_missing(position as u64, count as u64)
                        })?;
                    bytes.extend_from_slice(&part);
                }
                bytes
            }
        };
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| mail_texts::keyring_secret_not_utf8().to_owned())
    }

    pub(crate) fn write(&self, name: &str, secret: &str) -> Result<(), String> {
        let old_parts = self.parts(name);
        let bytes = secret.as_bytes();
        let header_whole = MARKER.len() + 1;
        if header_whole + bytes.len() <= self.max {
            let mut entry = Vec::with_capacity(header_whole + bytes.len());
            entry.extend_from_slice(&MARKER);
            entry.push(WHOLE);
            entry.extend_from_slice(bytes);
            self.store.write(name, &entry)?;
        } else {
            // A new version per write: the parts of the old one stay valid
            // until the header points to the new ones.
            let version = format!(
                "{:x}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or_default()
            );
            let pieces: Vec<&[u8]> = bytes.chunks(self.max).collect();
            for (position, piece) in pieces.iter().enumerate() {
                self.store
                    .write(&part_name(name, &version, position), piece)?;
            }
            let mut header = MARKER.to_vec();
            header.push(PARTS);
            header.extend_from_slice(format!("{version}:{}", pieces.len()).as_bytes());
            self.store.write(name, &header)?;
        }
        // Only now: before, the header still pointed to them.
        for part in old_parts {
            if let Err(error) = self.store.delete(&part) {
                tracing::warn!(%error, "old part of a secret left behind");
            }
        }
        Ok(())
    }

    pub(crate) fn delete(&self, name: &str) -> Result<(), String> {
        let parts = self.parts(name);
        self.store.delete(name)?;
        for part in parts {
            self.store.delete(&part)?;
        }
        Ok(())
    }

    /// The names of the parts the header currently points to.
    fn parts(&self, name: &str) -> Vec<String> {
        match self
            .store
            .read(name)
            .ok()
            .flatten()
            .map(|raw| read_header(&raw))
        {
            Some(Ok(Header::Parts { version, count })) => (0..count)
                .map(|position| part_name(name, &version, position))
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// The system's keyring as a `RawStore`, through `set_secret` and
/// `get_secret`. Those exist on every system; it is used on Windows.
pub(crate) struct SystemStore {
    pub service: &'static str,
}

impl RawStore for SystemStore {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        match entry(self.service, name)?.get_secret() {
            Ok(bytes) => Ok(Some(bytes)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn write(&self, name: &str, content: &[u8]) -> Result<(), String> {
        entry(self.service, name)?
            .set_secret(content)
            .map_err(|error| error.to_string())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        match entry(self.service, name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

fn entry(service: &str, name: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(service, name).map_err(|error| mail_texts::keyring_unreachable(error))
}

/// On Windows: the `SystemKeyring` through `Distributed`. Otherwise the
/// implementation in `main.rs` applies — Keychain and Secret
/// Service do not know the limit.
#[cfg(windows)]
impl mail_core::Keyring for crate::SystemKeyring {
    fn read(&self, id: String) -> mail_core::Result<Option<String>> {
        windows()
            .read(&id)
            .map_err(|reason| mail_core::CoreError::Store {
                reason: mail_texts::keyring_unreadable(reason),
            })
    }

    fn write(&self, id: String, secret: String) -> mail_core::Result<()> {
        windows()
            .write(&id, &secret)
            .map_err(|reason| mail_core::CoreError::Store {
                reason: mail_texts::keyring_unwritable(reason),
            })
    }

    fn delete(&self, id: String) -> mail_core::Result<()> {
        windows()
            .delete(&id)
            .map_err(|reason| mail_core::CoreError::Store {
                reason: mail_texts::keyring_entry_undeletable(reason),
            })
    }
}

#[cfg(windows)]
fn windows() -> Distributed<SystemStore> {
    Distributed::new(SystemStore {
        service: crate::SERVICE,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use super::*;

    /// Like the Credential Manager: what goes over the limit is rejected
    /// (`TooLong`), not cut off.
    #[derive(Default)]
    struct Table {
        entries: RefCell<BTreeMap<String, Vec<u8>>>,
        /// From this write on, every one fails — an abort halfway through.
        fails_from: Option<usize>,
        written: RefCell<usize>,
    }

    impl RawStore for Table {
        fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.entries.borrow().get(name).cloned())
        }
        fn write(&self, name: &str, content: &[u8]) -> Result<(), String> {
            if content.len() > ENTRY_MAX {
                return Err(format!("TooLong: {} Byte", content.len()));
            }
            let mut written = self.written.borrow_mut();
            if self
                .fails_from
                .is_some_and(|from_mark| *written >= from_mark)
            {
                return Err("Abbruch".to_owned());
            }
            *written += 1;
            self.entries
                .borrow_mut()
                .insert(name.to_owned(), content.to_vec());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<(), String> {
            self.entries.borrow_mut().remove(name);
            Ok(())
        }
    }

    /// This is how `set_password` of the Windows store stores it.
    fn like_set_password(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn token(length: usize) -> String {
        (0..length)
            .map(|position| char::from(b'A' + (position % 26) as u8))
            .collect()
    }

    #[test]
    fn as_before_only_1280_chars_fit() {
        // The bug from #1841, reproduced: UTF-16 over the limit.
        let table = Table::default();
        assert!(table.write("t", &like_set_password(&token(1280))).is_ok());
        assert!(table.write("t", &like_set_password(&token(1281))).is_err());
    }

    #[test]
    fn a_long_token_fits_and_comes_back_unchanged() {
        let keyring_store = Distributed::new(Table::default());
        for length in [0, 1, 1280, 1281, 2557, 2558, 2560, 2561, 5120, 12_000] {
            let secret = token(length);
            keyring_store.write("t", &secret).expect("write");
            assert_eq!(
                keyring_store.read("t").expect("read").as_deref(),
                Some(secret.as_str()),
                "length {length}"
            );
        }
        // After the last one (12 000 bytes) exactly header + 5 parts — the
        // parts of the earlier versions are gone.
        assert_eq!(keyring_store.store.entries.borrow().len(), 1 + 5);
    }

    #[test]
    fn up_to_2557_bytes_it_stays_one_entry() {
        let keyring_store = Distributed::new(Table::default());
        keyring_store.write("t", &token(2557)).expect("write");
        assert_eq!(keyring_store.store.entries.borrow().len(), 1);
        keyring_store.write("t", &token(2558)).expect("write");
        // Header and one part.
        assert_eq!(keyring_store.store.entries.borrow().len(), 2);
    }

    #[test]
    fn umlauts_across_a_part_boundary() {
        let keyring_store = Distributed {
            store: Table::default(),
            max: 7,
        };
        let secret = "äöüß€😀 Grüße";
        keyring_store.write("t", secret).expect("write");
        assert_eq!(
            keyring_store.read("t").expect("read").as_deref(),
            Some(secret)
        );
    }

    #[test]
    fn an_old_entry_from_set_password_stays_readable() {
        let keyring_store = Distributed::new(Table::default());
        keyring_store
            .store
            .write("t", &like_set_password("geheim-äöü"))
            .expect("old");
        assert_eq!(
            keyring_store.read("t").expect("read").as_deref(),
            Some("geheim-äöü")
        );
        // Whoever writes anew writes in the new format.
        keyring_store.write("t", "neu").expect("write");
        assert_eq!(
            keyring_store.read("t").expect("read").as_deref(),
            Some("neu")
        );
    }

    #[test]
    fn delete_takes_all_parts() {
        let keyring_store = Distributed::new(Table::default());
        keyring_store.write("t", &token(6000)).expect("write");
        keyring_store.write("anderes", "bleibt").expect("write");
        keyring_store.delete("t").expect("delete");
        assert_eq!(keyring_store.read("t").expect("read"), None);
        let names: Vec<String> = keyring_store
            .store
            .entries
            .borrow()
            .keys()
            .cloned()
            .collect();
        assert_eq!(names, ["anderes"]);
    }

    #[test]
    fn an_abort_while_writing_leaves_the_old_version_whole() {
        let alt = token(6000);
        let keyring_store = Distributed::new(Table::default());
        keyring_store.write("t", &alt).expect("write");
        // New version: two parts still go through, then it breaks off.
        let keyring_store = Distributed::new(Table {
            entries: RefCell::new(keyring_store.store.entries.take()),
            fails_from: Some(2),
            written: RefCell::new(0),
        });
        assert!(keyring_store.write("t", &token(7000)).is_err());
        assert_eq!(
            keyring_store.read("t").expect("read").as_deref(),
            Some(alt.as_str())
        );
    }

    /// The same path as on Windows, against the REAL keyring of this system
    /// (Secret Service): `set_secret`, splitting, deleting. By hand:
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop -- --ignored --nocapture keyring_store
    /// ```
    #[test]
    #[ignore = "needs a running keyring service"]
    fn distributed_against_the_real_keyring() {
        let keyring_store = Distributed::new(SystemStore {
            service: crate::SERVICE,
        });
        let name = "probe:rustymail:verteilt";
        keyring_store.delete(name).expect("clean up first");
        let long = token(6000);
        keyring_store.write(name, &long).expect("write");
        assert_eq!(
            keyring_store.read(name).expect("read").as_deref(),
            Some(long.as_str())
        );
        keyring_store.write(name, "kurz").expect("overwrite");
        assert_eq!(
            keyring_store.read(name).expect("read").as_deref(),
            Some("kurz")
        );
        keyring_store.delete(name).expect("delete");
        assert_eq!(keyring_store.read(name).expect("read"), None);
    }
}
