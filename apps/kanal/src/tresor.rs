//! Der Tresor des Dienstes: je Geheimnis eine Datei, die nur er lesen darf.
//!
//! Ein Systembenutzer hat keinen Schlüsselbund, denn den schließt die
//! Anmeldung eines Menschen auf. Was hier schützt, sind die Rechte: das
//! Verzeichnis 0700, jede Datei 0600. Steht eine offener da, wird sie nicht
//! gelesen: Dann hat sie womöglich schon jemand anders gelesen.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use mail_core::{Ergebnis, Fehler, Tresor};

pub struct Dateitresor {
    verzeichnis: PathBuf,
}

impl Dateitresor {
    pub fn oeffnen(datenverzeichnis: &Path) -> Ergebnis<Self> {
        let verzeichnis = datenverzeichnis.join("tresor");
        verzeichnis_sicherstellen(&verzeichnis)?;
        Ok(Self { verzeichnis })
    }

    /// Die Kennung vergibt der Kern (`konto:<uuid>:zugang`). Als Dateiname
    /// gilt sie nur, wenn sie aus keinem Verzeichnis hinausführen kann.
    fn pfad(&self, kennung: &str) -> Ergebnis<PathBuf> {
        let erlaubt = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':');
        if kennung.is_empty() || !kennung.bytes().all(erlaubt) {
            return Err(Fehler::Speicher {
                grund: "Diese Kennung taugt nicht für den Tresor.".into(),
            });
        }
        Ok(self.verzeichnis.join(kennung))
    }
}

impl Tresor for Dateitresor {
    fn lies(&self, kennung: String) -> Ergebnis<Option<String>> {
        let pfad = self.pfad(&kennung)?;
        let mut datei = match File::open(&pfad) {
            Ok(datei) => datei,
            Err(fehler) if fehler.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(fehler) => return Err(tresorfehler(&pfad, &fehler)),
        };
        nur_fuer_besitzer(&datei, &pfad)?;
        let mut geheimnis = String::new();
        datei
            .read_to_string(&mut geheimnis)
            .map_err(|fehler| tresorfehler(&pfad, &fehler))?;
        Ok(Some(geheimnis))
    }

    /// Erst daneben schreiben, dann umbenennen: Bricht es ab, gilt das alte
    /// Geheimnis vollständig weiter.
    fn schreib(&self, kennung: String, geheimnis: String) -> Ergebnis<()> {
        let pfad = self.pfad(&kennung)?;
        let neu = self.verzeichnis.join(format!("{kennung}.neu"));
        let schreiben = || -> io::Result<()> {
            // Ein Rest von einem Absturz: Er könnte andere Rechte haben.
            match fs::remove_file(&neu) {
                Err(fehler) if fehler.kind() != io::ErrorKind::NotFound => return Err(fehler),
                _ => {}
            }
            let mut datei = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&neu)?;
            datei.write_all(geheimnis.as_bytes())?;
            datei.sync_all()?;
            fs::rename(&neu, &pfad)?;
            File::open(&self.verzeichnis)?.sync_all()
        };
        schreiben().map_err(|fehler| tresorfehler(&pfad, &fehler))
    }

    fn loesche(&self, kennung: String) -> Ergebnis<()> {
        let pfad = self.pfad(&kennung)?;
        match fs::remove_file(&pfad) {
            Err(fehler) if fehler.kind() != io::ErrorKind::NotFound => {
                Err(tresorfehler(&pfad, &fehler))
            }
            _ => Ok(()),
        }
    }
}

/// Legt `pfad` mit 0700 an. Gibt es ihn schon, darf kein anderer hinein.
pub fn verzeichnis_sicherstellen(pfad: &Path) -> Ergebnis<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(pfad)
        .map_err(|fehler| tresorfehler(pfad, &fehler))?;
    let datei = File::open(pfad).map_err(|fehler| tresorfehler(pfad, &fehler))?;
    nur_fuer_besitzer(&datei, pfad)
}

fn nur_fuer_besitzer(datei: &File, pfad: &Path) -> Ergebnis<()> {
    let rechte = datei
        .metadata()
        .map_err(|fehler| tresorfehler(pfad, &fehler))?
        .mode()
        & 0o777;
    if rechte & 0o077 != 0 {
        return Err(Fehler::Speicher {
            grund: format!(
                "{} hat die Rechte {rechte:o}. Darin liegen Geheimnisse, also darf nur der \
                 Besitzer hinein.",
                pfad.display()
            ),
        });
    }
    Ok(())
}

fn tresorfehler(pfad: &Path, fehler: &io::Error) -> Fehler {
    Fehler::Speicher {
        grund: format!("{}: {fehler}", pfad.display()),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    const KENNUNG: &str = "konto:7f3a:zugang";

    fn rechte(pfad: &Path) -> u32 {
        fs::metadata(pfad).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn ein_geheimnis_liegt_in_einer_datei_nur_fuer_den_besitzer() {
        let ort = tempfile::tempdir().unwrap();
        let tresor = Dateitresor::oeffnen(ort.path()).unwrap();
        assert_eq!(tresor.lies(KENNUNG.into()).unwrap(), None);
        tresor.schreib(KENNUNG.into(), " alt\n".into()).unwrap();
        tresor.schreib(KENNUNG.into(), " neu ".into()).unwrap();
        assert_eq!(tresor.lies(KENNUNG.into()).unwrap().unwrap(), " neu ");

        let verzeichnis = ort.path().join("tresor");
        assert_eq!(rechte(&verzeichnis), 0o700);
        assert_eq!(rechte(&verzeichnis.join(KENNUNG)), 0o600);
        assert_eq!(fs::read_dir(&verzeichnis).unwrap().count(), 1);

        tresor.loesche(KENNUNG.into()).unwrap();
        tresor.loesche(KENNUNG.into()).unwrap();
        assert_eq!(tresor.lies(KENNUNG.into()).unwrap(), None);
    }

    #[test]
    fn was_andere_lesen_duerfen_gilt_nicht() {
        let ort = tempfile::tempdir().unwrap();
        let tresor = Dateitresor::oeffnen(ort.path()).unwrap();
        tresor.schreib(KENNUNG.into(), "streng".into()).unwrap();
        let datei = ort.path().join("tresor").join(KENNUNG);
        fs::set_permissions(&datei, fs::Permissions::from_mode(0o640)).unwrap();
        let grund = tresor.lies(KENNUNG.into()).unwrap_err().to_string();
        assert!(
            grund.contains("640") && !grund.contains("streng"),
            "{grund}"
        );

        fs::set_permissions(ort.path().join("tresor"), fs::Permissions::from_mode(0o750)).unwrap();
        assert!(Dateitresor::oeffnen(ort.path()).is_err());
    }

    #[test]
    fn eine_kennung_fuehrt_nicht_aus_dem_verzeichnis() {
        let ort = tempfile::tempdir().unwrap();
        let tresor = Dateitresor::oeffnen(ort.path()).unwrap();
        for kennung in ["", "../x", "a/b", "."] {
            assert!(
                tresor.schreib(kennung.into(), "x".into()).is_err(),
                "{kennung}"
            );
        }
    }
}
