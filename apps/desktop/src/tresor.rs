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
pub(crate) const EINTRAG_HOECHSTENS: usize = 2560;

/// Damit beginnt jeder Eintrag in diesem Format. Als UTF-16LE gelesen ist es
/// U+FFFE, ein Nicht-Zeichen — ein altes, mit `set_password` abgelegtes
/// Geheimnis beginnt nie so.
const KENNUNG: [u8; 2] = [0xFE, 0xFF];
const GANZ: u8 = b'G';
const TEILE: u8 = b'T';

/// Der rohe Speicher: Bytes unter einem Namen. Auf Windows ein Eintrag im
/// Credential Manager, im Test eine Tabelle.
pub(crate) trait Rohspeicher {
    /// `Ok(None)`: Es gibt keinen Eintrag dieses Namens.
    fn lies(&self, name: &str) -> Result<Option<Vec<u8>>, String>;
    fn schreib(&self, name: &str, inhalt: &[u8]) -> Result<(), String>;
    /// Einen fehlenden zu löschen, ist kein Fehler.
    fn loesche(&self, name: &str) -> Result<(), String>;
}

/// Was im Haupteintrag steht.
#[derive(Debug, PartialEq, Eq)]
enum Kopf {
    Ganz(Vec<u8>),
    Teile {
        fassung: String,
        anzahl: usize,
    },
    /// Von `set_password`: UTF-16LE.
    Alt(String),
}

fn kopf_lesen(roh: &[u8]) -> Result<Kopf, String> {
    match roh {
        [0xFE, 0xFF, GANZ, rest @ ..] => Ok(Kopf::Ganz(rest.to_vec())),
        [0xFE, 0xFF, TEILE, rest @ ..] => {
            let text = std::str::from_utf8(rest).map_err(|_| "Kopf nicht lesbar".to_owned())?;
            let (fassung, anzahl) = text
                .split_once(':')
                .ok_or_else(|| "Kopf ohne Anzahl".to_owned())?;
            let anzahl = anzahl
                .parse()
                .map_err(|_| "Anzahl der Teile nicht lesbar".to_owned())?;
            Ok(Kopf::Teile {
                fassung: fassung.to_owned(),
                anzahl,
            })
        }
        alt => {
            if alt.len() % 2 != 0 {
                return Err("alter Eintrag ist kein UTF-16".to_owned());
            }
            let zeichen: Vec<u16> = alt
                .as_chunks::<2>()
                .0
                .iter()
                .map(|paar| u16::from_le_bytes(*paar))
                .collect();
            String::from_utf16(&zeichen)
                .map(Kopf::Alt)
                .map_err(|_| "alter Eintrag ist kein UTF-16".to_owned())
        }
    }
}

fn teil_name(name: &str, fassung: &str, stelle: usize) -> String {
    format!("{name}#teil.{fassung}.{stelle}")
}

/// Ein Tresor über einem `Rohspeicher`, der Geheimnisse beliebiger Länge
/// fasst.
pub(crate) struct Verteilt<S> {
    pub speicher: S,
    /// Wie viel ein Eintrag fasst. Nur der Test setzt etwas anderes.
    pub hoechstens: usize,
}

impl<S: Rohspeicher> Verteilt<S> {
    pub(crate) fn neu(speicher: S) -> Self {
        Self {
            speicher,
            hoechstens: EINTRAG_HOECHSTENS,
        }
    }

    pub(crate) fn lies(&self, name: &str) -> Result<Option<String>, String> {
        let Some(roh) = self.speicher.lies(name)? else {
            return Ok(None);
        };
        let bytes = match kopf_lesen(&roh)? {
            Kopf::Alt(text) => return Ok(Some(text)),
            Kopf::Ganz(bytes) => bytes,
            Kopf::Teile { fassung, anzahl } => {
                let mut bytes = Vec::new();
                for stelle in 0..anzahl {
                    let teil = self
                        .speicher
                        .lies(&teil_name(name, &fassung, stelle))?
                        .ok_or_else(|| format!("Teil {stelle} von {anzahl} fehlt"))?;
                    bytes.extend_from_slice(&teil);
                }
                bytes
            }
        };
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| "Geheimnis ist kein UTF-8".to_owned())
    }

    pub(crate) fn schreib(&self, name: &str, geheimnis: &str) -> Result<(), String> {
        let alte_teile = self.teile(name);
        let bytes = geheimnis.as_bytes();
        let kopf_ganz = KENNUNG.len() + 1;
        if kopf_ganz + bytes.len() <= self.hoechstens {
            let mut eintrag = Vec::with_capacity(kopf_ganz + bytes.len());
            eintrag.extend_from_slice(&KENNUNG);
            eintrag.push(GANZ);
            eintrag.extend_from_slice(bytes);
            self.speicher.schreib(name, &eintrag)?;
        } else {
            // Eine neue Fassung je Schreiben: Die Teile der alten bleiben
            // gültig, bis der Kopf auf die neuen zeigt.
            let fassung = format!(
                "{:x}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|dauer| dauer.as_nanos())
                    .unwrap_or_default()
            );
            let stuecke: Vec<&[u8]> = bytes.chunks(self.hoechstens).collect();
            for (stelle, stueck) in stuecke.iter().enumerate() {
                self.speicher
                    .schreib(&teil_name(name, &fassung, stelle), stueck)?;
            }
            let mut kopf = KENNUNG.to_vec();
            kopf.push(TEILE);
            kopf.extend_from_slice(format!("{fassung}:{}", stuecke.len()).as_bytes());
            self.speicher.schreib(name, &kopf)?;
        }
        // Erst jetzt: Vorher zeigte der Kopf noch auf sie.
        for teil in alte_teile {
            if let Err(fehler) = self.speicher.loesche(&teil) {
                tracing::warn!(%fehler, "alter Teil eines Geheimnisses blieb liegen");
            }
        }
        Ok(())
    }

    pub(crate) fn loesche(&self, name: &str) -> Result<(), String> {
        let teile = self.teile(name);
        self.speicher.loesche(name)?;
        for teil in teile {
            self.speicher.loesche(&teil)?;
        }
        Ok(())
    }

    /// Die Namen der Teile, auf die der Kopf gerade zeigt.
    fn teile(&self, name: &str) -> Vec<String> {
        match self
            .speicher
            .lies(name)
            .ok()
            .flatten()
            .map(|roh| kopf_lesen(&roh))
        {
            Some(Ok(Kopf::Teile { fassung, anzahl })) => (0..anzahl)
                .map(|stelle| teil_name(name, &fassung, stelle))
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// Der Tresor des Systems als `Rohspeicher`, über `set_secret` und
/// `get_secret`. Die gibt es auf jedem System; benutzt wird er auf Windows.
pub(crate) struct Systemspeicher {
    pub dienst: &'static str,
}

impl Rohspeicher for Systemspeicher {
    fn lies(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        match eintrag(self.dienst, name)?.get_secret() {
            Ok(bytes) => Ok(Some(bytes)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(fehler) => Err(fehler.to_string()),
        }
    }

    fn schreib(&self, name: &str, inhalt: &[u8]) -> Result<(), String> {
        eintrag(self.dienst, name)?
            .set_secret(inhalt)
            .map_err(|fehler| fehler.to_string())
    }

    fn loesche(&self, name: &str) -> Result<(), String> {
        match eintrag(self.dienst, name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(fehler) => Err(fehler.to_string()),
        }
    }
}

fn eintrag(dienst: &str, name: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(dienst, name).map_err(|fehler| format!("kein Tresor erreichbar: {fehler}"))
}

/// Auf Windows: der `Schluesselbund` über `Verteilt`. Sonst gilt die
/// Umsetzung in `main.rs` — Schlüsselbund und Secret Service kennen die
/// Grenze nicht.
#[cfg(windows)]
impl mail_core::Tresor for crate::Schluesselbund {
    fn lies(&self, kennung: String) -> mail_core::Ergebnis<Option<String>> {
        windows()
            .lies(&kennung)
            .map_err(|grund| mail_core::Fehler::Speicher {
                grund: format!("Tresor nicht lesbar: {grund}"),
            })
    }

    fn schreib(&self, kennung: String, geheimnis: String) -> mail_core::Ergebnis<()> {
        windows()
            .schreib(&kennung, &geheimnis)
            .map_err(|grund| mail_core::Fehler::Speicher {
                grund: format!("Tresor nicht beschreibbar: {grund}"),
            })
    }

    fn loesche(&self, kennung: String) -> mail_core::Ergebnis<()> {
        windows()
            .loesche(&kennung)
            .map_err(|grund| mail_core::Fehler::Speicher {
                grund: format!("Tresoreintrag nicht löschbar: {grund}"),
            })
    }
}

#[cfg(windows)]
fn windows() -> Verteilt<Systemspeicher> {
    Verteilt::neu(Systemspeicher {
        dienst: crate::DIENST,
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
    struct Tabelle {
        eintraege: RefCell<BTreeMap<String, Vec<u8>>>,
        /// Ab diesem Schreibvorgang scheitert jeder — ein Abbruch mittendrin.
        scheitert_ab: Option<usize>,
        geschrieben: RefCell<usize>,
    }

    impl Rohspeicher for Tabelle {
        fn lies(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.eintraege.borrow().get(name).cloned())
        }
        fn schreib(&self, name: &str, inhalt: &[u8]) -> Result<(), String> {
            if inhalt.len() > EINTRAG_HOECHSTENS {
                return Err(format!("TooLong: {} Byte", inhalt.len()));
            }
            let mut geschrieben = self.geschrieben.borrow_mut();
            if self.scheitert_ab.is_some_and(|ab| *geschrieben >= ab) {
                return Err("Abbruch".to_owned());
            }
            *geschrieben += 1;
            self.eintraege
                .borrow_mut()
                .insert(name.to_owned(), inhalt.to_vec());
            Ok(())
        }
        fn loesche(&self, name: &str) -> Result<(), String> {
            self.eintraege.borrow_mut().remove(name);
            Ok(())
        }
    }

    /// So legt `set_password` des Windows-Speichers ab.
    fn wie_set_password(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn token(laenge: usize) -> String {
        (0..laenge)
            .map(|stelle| char::from(b'A' + (stelle % 26) as u8))
            .collect()
    }

    #[test]
    fn so_wie_bisher_passen_nur_1280_zeichen() {
        // Der Fehler aus #1841, nachgestellt: UTF-16 über der Grenze.
        let tabelle = Tabelle::default();
        assert!(
            tabelle
                .schreib("t", &wie_set_password(&token(1280)))
                .is_ok()
        );
        assert!(
            tabelle
                .schreib("t", &wie_set_password(&token(1281)))
                .is_err()
        );
    }

    #[test]
    fn ein_langes_token_passt_und_kommt_unveraendert_wieder() {
        let tresor = Verteilt::neu(Tabelle::default());
        for laenge in [0, 1, 1280, 1281, 2557, 2558, 2560, 2561, 5120, 12_000] {
            let geheimnis = token(laenge);
            tresor.schreib("t", &geheimnis).expect("schreiben");
            assert_eq!(
                tresor.lies("t").expect("lesen").as_deref(),
                Some(geheimnis.as_str()),
                "Länge {laenge}"
            );
        }
        // Nach dem letzten (12 000 Byte) genau Kopf + 5 Teile — die Teile
        // der früheren Fassungen sind weg.
        assert_eq!(tresor.speicher.eintraege.borrow().len(), 1 + 5);
    }

    #[test]
    fn bis_2557_byte_bleibt_es_ein_eintrag() {
        let tresor = Verteilt::neu(Tabelle::default());
        tresor.schreib("t", &token(2557)).expect("schreiben");
        assert_eq!(tresor.speicher.eintraege.borrow().len(), 1);
        tresor.schreib("t", &token(2558)).expect("schreiben");
        // Kopf und ein Teil.
        assert_eq!(tresor.speicher.eintraege.borrow().len(), 2);
    }

    #[test]
    fn umlaute_ueber_eine_teilgrenze_hinweg() {
        let tresor = Verteilt {
            speicher: Tabelle::default(),
            hoechstens: 7,
        };
        let geheimnis = "äöüß€😀 Grüße";
        tresor.schreib("t", geheimnis).expect("schreiben");
        assert_eq!(tresor.lies("t").expect("lesen").as_deref(), Some(geheimnis));
    }

    #[test]
    fn ein_alter_eintrag_von_set_password_bleibt_lesbar() {
        let tresor = Verteilt::neu(Tabelle::default());
        tresor
            .speicher
            .schreib("t", &wie_set_password("geheim-äöü"))
            .expect("alt");
        assert_eq!(
            tresor.lies("t").expect("lesen").as_deref(),
            Some("geheim-äöü")
        );
        // Wer neu schreibt, schreibt im neuen Format.
        tresor.schreib("t", "neu").expect("schreiben");
        assert_eq!(tresor.lies("t").expect("lesen").as_deref(), Some("neu"));
    }

    #[test]
    fn loeschen_nimmt_alle_teile_mit() {
        let tresor = Verteilt::neu(Tabelle::default());
        tresor.schreib("t", &token(6000)).expect("schreiben");
        tresor.schreib("anderes", "bleibt").expect("schreiben");
        tresor.loesche("t").expect("löschen");
        assert_eq!(tresor.lies("t").expect("lesen"), None);
        let namen: Vec<String> = tresor.speicher.eintraege.borrow().keys().cloned().collect();
        assert_eq!(namen, ["anderes"]);
    }

    #[test]
    fn ein_abbruch_beim_schreiben_laesst_die_alte_fassung_ganz() {
        let alt = token(6000);
        let tresor = Verteilt::neu(Tabelle::default());
        tresor.schreib("t", &alt).expect("schreiben");
        // Neue Fassung: zwei Teile gehen noch, dann bricht es ab.
        let tresor = Verteilt::neu(Tabelle {
            eintraege: RefCell::new(tresor.speicher.eintraege.take()),
            scheitert_ab: Some(2),
            geschrieben: RefCell::new(0),
        });
        assert!(tresor.schreib("t", &token(7000)).is_err());
        assert_eq!(
            tresor.lies("t").expect("lesen").as_deref(),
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
    fn verteilt_gegen_den_echten_tresor() {
        let tresor = Verteilt::neu(Systemspeicher {
            dienst: crate::DIENST,
        });
        let name = "probe:rustymail:verteilt";
        tresor.loesche(name).expect("vorher aufräumen");
        let lang = token(6000);
        tresor.schreib(name, &lang).expect("schreiben");
        assert_eq!(
            tresor.lies(name).expect("lesen").as_deref(),
            Some(lang.as_str())
        );
        tresor.schreib(name, "kurz").expect("überschreiben");
        assert_eq!(tresor.lies(name).expect("lesen").as_deref(), Some("kurz"));
        tresor.loesche(name).expect("löschen");
        assert_eq!(tresor.lies(name).expect("lesen"), None);
    }
}
