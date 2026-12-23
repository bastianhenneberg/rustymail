//! Geheimnisse, die nicht in einen Eintrag des Windows Credential Manager
//! passen (Bug #1841).
//!
//! Ein Eintrag dort fasst höchstens 2560 Byte (`CRED_MAX_CREDENTIAL_BLOB_SIZE`).
//! `keyring` legt ein Passwort als UTF-16 ab — damit passen nur 1280 Zeichen,
//! und ein Refresh-Token von Microsoft kann länger sein. Passt es nicht,
//! scheitert die Anmeldung, oder beim Erneuern bleibt das alte Token liegen,
//! bis es abläuft.
//!
//! Deshalb hier:
//!
//! - **UTF-8-Bytes statt UTF-16** (`set_secret`): doppelt so viel Platz.
//! - **Reicht auch das nicht, auf mehrere Einträge verteilt.** Der Haupteintrag
//!   sagt dann, wie viele Teile es sind und zu welcher Fassung sie gehören.
//!   Neue Teile werden unter einer neuen Fassung abgelegt, BEVOR der
//!   Haupteintrag auf sie zeigt; erst danach gehen die alten. Bricht es
//!   dazwischen ab, gilt die alte Fassung vollständig weiter.
//! - **Alte Einträge bleiben lesbar.** Was `set_password` als UTF-16 abgelegt
//!   hat, trägt die Kennung unten nicht und wird als UTF-16 gelesen.
//!
//! Die Logik steht ohne `cfg`, damit sie auf jedem System getestet wird. Nur
//! welcher Tresor sie benutzt, steht unter `cfg(windows)` am Ende.
#![cfg_attr(not(windows), allow(dead_code))]

/// So viel fasst ein Eintrag im Windows Credential Manager.
pub(crate) const ENTRY_MAX: usize = 2560;

/// Damit beginnt jeder Eintrag in diesem Format. Als UTF-16LE gelesen ist es
/// U+FFFE, ein Nicht-Zeichen — ein altes, mit `set_password` abgelegtes
/// Geheimnis beginnt nie so.
const MARKER: [u8; 2] = [0xFE, 0xFF];
const WHOLE: u8 = b'G';
const PARTS: u8 = b'T';

/// Der rohe Speicher: Bytes unter einem Namen. Auf Windows ein Eintrag im
/// Credential Manager, im Test eine Tabelle.
pub(crate) trait RawStore {
    /// `Ok(None)`: Es gibt keinen Eintrag dieses Namens.
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String>;
    fn write(&self, name: &str, content: &[u8]) -> Result<(), String>;
    /// Einen fehlenden zu löschen, ist kein Fehler.
    fn delete(&self, name: &str) -> Result<(), String>;
}

/// Was im Haupteintrag steht.
#[derive(Debug, PartialEq, Eq)]
enum Header {
    Whole(Vec<u8>),
    Parts {
        version: String,
        count: usize,
    },
    /// Von `set_password`: UTF-16LE.
    Legacy(String),
}

fn read_header(raw: &[u8]) -> Result<Header, String> {
    match raw {
        [0xFE, 0xFF, WHOLE, rest @ ..] => Ok(Header::Whole(rest.to_vec())),
        [0xFE, 0xFF, PARTS, rest @ ..] => {
            let text = std::str::from_utf8(rest).map_err(|_| "Kopf nicht lesbar".to_owned())?;
            let (version, count) = text
                .split_once(':')
                .ok_or_else(|| "Kopf ohne Anzahl".to_owned())?;
            let count = count
                .parse()
                .map_err(|_| "Anzahl der Teile nicht lesbar".to_owned())?;
            Ok(Header::Parts {
                version: version.to_owned(),
                count,
            })
        }
        alt => {
            if alt.len() % 2 != 0 {
                return Err("alter Eintrag ist kein UTF-16".to_owned());
            }
            let chars: Vec<u16> = alt
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            String::from_utf16(&chars)
                .map(Header::Legacy)
                .map_err(|_| "alter Eintrag ist kein UTF-16".to_owned())
        }
    }
}

fn part_name(name: &str, version: &str, position: usize) -> String {
    format!("{name}#teil.{version}.{position}")
}

/// Ein Tresor über einem `RawStore`, der Geheimnisse beliebiger Länge
/// fasst.
pub(crate) struct Distributed<S> {
    pub store: S,
    /// Wie viel ein Eintrag fasst. Nur der Test setzt etwas anderes.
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
                        .ok_or_else(|| format!("Teil {position} von {count} fehlt"))?;
                    bytes.extend_from_slice(&part);
                }
                bytes
            }
        };
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| "Geheimnis ist kein UTF-8".to_owned())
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
            // Eine neue Fassung je Schreiben: Die Teile der alten bleiben
            // gültig, bis der Kopf auf die neuen zeigt.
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
        // Erst jetzt: Vorher zeigte der Kopf noch auf sie.
        for part in old_parts {
            if let Err(error) = self.store.delete(&part) {
                tracing::warn!(%error, "alter Teil eines Geheimnisses blieb liegen");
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

    /// Die Namen der Teile, auf die der Kopf gerade zeigt.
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

/// Der Tresor des Systems als `RawStore`, über `set_secret` und
/// `get_secret`. Die gibt es auf jedem System; benutzt wird er auf Windows.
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
    keyring::Entry::new(service, name).map_err(|error| format!("kein Tresor erreichbar: {error}"))
}

/// Auf Windows: der `SystemKeyring` über `Distributed`. Sonst gilt die
/// Umsetzung in `main.rs` — Schlüsselbund und Secret Service kennen die
/// Grenze nicht.
#[cfg(windows)]
impl mail_core::Keyring for crate::SystemKeyring {
    fn read(&self, id: String) -> mail_core::Result<Option<String>> {
        windows()
            .read(&id)
            .map_err(|reason| mail_core::CoreError::Store {
                reason: format!("Tresor nicht lesbar: {reason}"),
            })
    }

    fn write(&self, id: String, secret: String) -> mail_core::Result<()> {
        windows()
            .write(&id, &secret)
            .map_err(|reason| mail_core::CoreError::Store {
                reason: format!("Tresor nicht beschreibbar: {reason}"),
            })
    }

    fn delete(&self, id: String) -> mail_core::Result<()> {
        windows()
            .delete(&id)
            .map_err(|reason| mail_core::CoreError::Store {
                reason: format!("Tresoreintrag nicht löschbar: {reason}"),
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

    /// Wie der Credential Manager: Was über die Grenze geht, wird abgelehnt
    /// (`TooLong`), nicht abgeschnitten.
    #[derive(Default)]
    struct Table {
        entries: RefCell<BTreeMap<String, Vec<u8>>>,
        /// Ab diesem Schreibvorgang scheitert jeder — ein Abbruch mittendrin.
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

    /// So legt `set_password` des Windows-Speichers ab.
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
        // Der Fehler aus #1841, nachgestellt: UTF-16 über der Grenze.
        let table = Table::default();
        assert!(table.write("t", &like_set_password(&token(1280))).is_ok());
        assert!(table.write("t", &like_set_password(&token(1281))).is_err());
    }

    #[test]
    fn a_long_token_fits_and_comes_back_unchanged() {
        let keyring_store = Distributed::new(Table::default());
        for length in [0, 1, 1280, 1281, 2557, 2558, 2560, 2561, 5120, 12_000] {
            let secret = token(length);
            keyring_store.write("t", &secret).expect("schreiben");
            assert_eq!(
                keyring_store.read("t").expect("lesen").as_deref(),
                Some(secret.as_str()),
                "Länge {length}"
            );
        }
        // Nach dem letzten (12 000 Byte) genau Kopf + 5 Teile — die Teile
        // der früheren Fassungen sind weg.
        assert_eq!(keyring_store.store.entries.borrow().len(), 1 + 5);
    }

    #[test]
    fn up_to_2557_bytes_it_stays_one_entry() {
        let keyring_store = Distributed::new(Table::default());
        keyring_store.write("t", &token(2557)).expect("schreiben");
        assert_eq!(keyring_store.store.entries.borrow().len(), 1);
        keyring_store.write("t", &token(2558)).expect("schreiben");
        // Kopf und ein Teil.
        assert_eq!(keyring_store.store.entries.borrow().len(), 2);
    }

    #[test]
    fn umlauts_across_a_part_boundary() {
        let keyring_store = Distributed {
            store: Table::default(),
            max: 7,
        };
        let secret = "äöüß€😀 Grüße";
        keyring_store.write("t", secret).expect("schreiben");
        assert_eq!(
            keyring_store.read("t").expect("lesen").as_deref(),
            Some(secret)
        );
    }

    #[test]
    fn an_old_entry_from_set_password_stays_readable() {
        let keyring_store = Distributed::new(Table::default());
        keyring_store
            .store
            .write("t", &like_set_password("geheim-äöü"))
            .expect("alt");
        assert_eq!(
            keyring_store.read("t").expect("lesen").as_deref(),
            Some("geheim-äöü")
        );
        // Wer neu schreibt, schreibt im neuen Format.
        keyring_store.write("t", "neu").expect("schreiben");
        assert_eq!(
            keyring_store.read("t").expect("lesen").as_deref(),
            Some("neu")
        );
    }

    #[test]
    fn delete_takes_all_parts() {
        let keyring_store = Distributed::new(Table::default());
        keyring_store.write("t", &token(6000)).expect("schreiben");
        keyring_store.write("anderes", "bleibt").expect("schreiben");
        keyring_store.delete("t").expect("löschen");
        assert_eq!(keyring_store.read("t").expect("lesen"), None);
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
        keyring_store.write("t", &alt).expect("schreiben");
        // Neue Fassung: zwei Teile gehen noch, dann bricht es ab.
        let keyring_store = Distributed::new(Table {
            entries: RefCell::new(keyring_store.store.entries.take()),
            fails_from: Some(2),
            written: RefCell::new(0),
        });
        assert!(keyring_store.write("t", &token(7000)).is_err());
        assert_eq!(
            keyring_store.read("t").expect("lesen").as_deref(),
            Some(alt.as_str())
        );
    }

    /// Derselbe Weg wie auf Windows, gegen den ECHTEN Tresor dieses Systems
    /// (Secret Service): `set_secret`, Aufteilen, Löschen. Von Hand:
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop -- --ignored --nocapture tresor
    /// ```
    #[test]
    #[ignore = "braucht einen laufenden Schlüsselbund-Dienst"]
    fn distributed_against_the_real_keyring() {
        let keyring_store = Distributed::new(SystemStore {
            service: crate::SERVICE,
        });
        let name = "probe:rustymail:verteilt";
        keyring_store.delete(name).expect("vorher aufräumen");
        let long = token(6000);
        keyring_store.write(name, &long).expect("schreiben");
        assert_eq!(
            keyring_store.read(name).expect("lesen").as_deref(),
            Some(long.as_str())
        );
        keyring_store.write(name, "kurz").expect("überschreiben");
        assert_eq!(
            keyring_store.read(name).expect("lesen").as_deref(),
            Some("kurz")
        );
        keyring_store.delete(name).expect("löschen");
        assert_eq!(keyring_store.read(name).expect("lesen"), None);
    }
}
