//! Der Weg der App zu nanohive: `rustymail nanohive-einrichten <socket>
//! <schluesseldatei>` und was die App beim Start daraus macht (#11716).
//!
//! nanohive legt den Schlüssel an (`nanohive key add … --to <datei>`). Der
//! Befehl probiert ihn am Socket aus, legt ihn in den Tresor des Systems und
//! vernichtet die Datei. Scheitert etwas vorher, ist nichts geändert und die
//! Datei liegt noch da.
//!
//! **Nur über den Unix-Socket.** Läuft nanohive nicht, kann jedes Programm auf
//! seinem Port lauschen und bekäme den Schlüssel mit der ersten Anfrage. Den
//! Ordner des Sockets dagegen kann nur nanohive beschreiben. Antwortet der
//! Socket nicht, ist nanohive deshalb nicht erreichbar, und dabei bleibt es.
//!
//! Der Pfad des Sockets ist kein Geheimnis und steht in
//! `<Datenverzeichnis>/nanohive`. Der Schlüssel steht nur im Tresor, nie in
//! einer Ausgabe und nie im Protokoll.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::SystemTime;

use mail_core::{Einrichtung, Kern, Nanohiveort, Nanohivezugang, Tresor, Vorschlagsfehler};

use crate::konto_einrichten::{geschuetzt_lesen, ohne_geheimnis};
use crate::{Kanalhoerer, Schluesselbund, datenverzeichnis};

pub(crate) const BEFEHL: &str = "nanohive-einrichten";

/// Unter diesem Namen liegt der Schlüssel im Tresor.
pub(crate) const KENNUNG: &str = "nanohive:zugang";

/// Der ganze Unterbefehl. `argumente` ist, was nach seinem Namen kommt.
pub(crate) fn ausfuehren(
    mut argumente: impl Iterator<Item = std::ffi::OsString>,
    laufzeit: &tokio::runtime::Runtime,
) -> ExitCode {
    let (Some(socket), Some(datei), None) = (argumente.next(), argumente.next(), argumente.next())
    else {
        eprintln!("Aufruf: rustymail {BEFEHL} <socket> <schluesseldatei>");
        return ExitCode::from(2);
    };
    let verzeichnis = datenverzeichnis();
    println!("Datenverzeichnis: {verzeichnis}");
    let ergebnis = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.clone(),
        },
        Arc::new(Schluesselbund),
        Arc::new(Kanalhoerer(tokio::sync::mpsc::unbounded_channel().0)),
    )
    .map_err(|fehler| fehler.to_string())
    .and_then(|kern| {
        laufzeit.block_on(einrichten(
            &kern,
            &Schluesselbund,
            Path::new(&verzeichnis),
            Path::new(&socket),
            Path::new(&datei),
        ))
    });
    match ergebnis {
        Ok(meldung) => {
            println!("{meldung}");
            ExitCode::SUCCESS
        }
        Err(grund) => {
            eprintln!("Fehler: {grund}");
            ExitCode::FAILURE
        }
    }
}

/// Prüfen, übernehmen, Datei vernichten. Der Fehlertext ist frei vom Schlüssel.
async fn einrichten(
    kern: &Kern,
    tresor: &dyn Tresor,
    verzeichnis: &Path,
    socket: &Path,
    datei: &Path,
) -> Result<String, String> {
    let socket = socket
        .to_str()
        .filter(|pfad| pfad.starts_with('/') && !pfad.contains('\n'))
        .ok_or(
            "Der Socket braucht einen vollständigen Pfad, etwa /run/nanohive-app/nanohive.sock.",
        )?;
    // Hinter einem Verweis bliebe die eigentliche Datei womöglich liegen.
    if std::fs::symlink_metadata(datei).is_ok_and(|angaben| angaben.is_symlink()) {
        return Err(format!(
            "{} ist ein Verweis. Nenne die Datei selbst.",
            datei.display()
        ));
    }
    let inhalt = geschuetzt_lesen(datei)?;
    let schluessel = inhalt.trim();

    uebernehmen(kern, tresor, verzeichnis, socket, schluessel)
        .await
        .map_err(|grund| {
            let grund = ohne_geheimnis(&grund, schluessel);
            format!("{grund}\nNichts geändert, die Schlüsseldatei liegt noch da.")
        })?;
    tracing::info!(%socket, "nanohive eingerichtet");

    vernichten(datei).map_err(|fehler| {
        format!(
            "nanohive ist eingerichtet, aber {} ließ sich nicht vernichten: {fehler}. \
             Darin steht noch der Schlüssel, bitte selbst löschen (shred -u).",
            datei.display()
        )
    })?;
    Ok(format!(
        "Verbindung: ok\nnanohive eingerichtet: {socket}\n\
         Der Schlüssel liegt im Schlüsselbund, {} ist vernichtet.",
        datei.display()
    ))
}

async fn uebernehmen(
    kern: &Kern,
    tresor: &dyn Tresor,
    verzeichnis: &Path,
    socket: &str,
    schluessel: &str,
) -> Result<(), String> {
    verbinden(kern, socket, schluessel)
        .await
        .map_err(|fehler| mit_technik(&fehler))?;
    kern.vorschlaege_abgleichen()
        .await
        .map_err(|fehler| match fehler {
            Vorschlagsfehler::NichtErreichbar { .. } => format!(
                "{}\nDarf dieser Benutzer an den Socket? Dafür muss er in der Gruppe \
                 nanohive-app sein; eine neue Gruppe gilt erst nach dem nächsten Anmelden.",
                mit_technik(&fehler)
            ),
            andere => mit_technik(&andere),
        })?;

    let vorher = tresor
        .lies(KENNUNG.to_owned())
        .map_err(|fehler| fehler.to_string())?;
    let abgelegt = ablegen(tresor, schluessel).and_then(|()| {
        ort_schreiben(&ortsdatei(verzeichnis), socket)
            .map_err(|fehler| format!("Der Pfad des Sockets ist nicht speicherbar: {fehler}"))
    });
    if abgelegt.is_err() {
        // Sonst stünde der neue Schlüssel neben dem alten Socket.
        let _ = match vorher {
            Some(vorher) => tresor.schreib(KENNUNG.to_owned(), vorher),
            None => tresor.loesche(KENNUNG.to_owned()),
        };
    }
    abgelegt
}

/// Schreibt und liest zurück: Danach gibt es die Datei nicht mehr.
fn ablegen(tresor: &dyn Tresor, schluessel: &str) -> Result<(), String> {
    let text = |fehler: mail_core::Fehler| fehler.to_string();
    tresor
        .schreib(KENNUNG.to_owned(), schluessel.to_owned())
        .map_err(text)?;
    if tresor.lies(KENNUNG.to_owned()).map_err(text)?.as_deref() != Some(schluessel) {
        return Err("Der Schlüsselbund gibt den Schlüssel nicht wieder heraus.".to_owned());
    }
    Ok(())
}

/// Der einzige Ort, an dem die App nanohive sucht: der Socket.
async fn verbinden(kern: &Kern, socket: &str, schluessel: &str) -> Result<(), Vorschlagsfehler> {
    kern.nanohive_verbinden(Nanohivezugang {
        ort: Nanohiveort::Socket {
            pfad: socket.to_owned(),
        },
        schluessel: schluessel.to_owned(),
    })
    .await
}

pub(crate) fn ortsdatei(verzeichnis: &Path) -> PathBuf {
    verzeichnis.join("nanohive")
}

fn ort_schreiben(ziel: &Path, socket: &str) -> std::io::Result<()> {
    if let Some(ordner) = ziel.parent() {
        std::fs::create_dir_all(ordner)?;
    }
    let zwischen = ziel.with_extension("neu");
    std::fs::write(&zwischen, format!("{socket}\n"))?;
    std::fs::rename(zwischen, ziel)
}

/// Überschreibt die Datei und löscht sie. Auf Dateisystemen, die nie an Ort
/// und Stelle schreiben (btrfs), und auf SSDs kann ein alter Block trotzdem
/// überleben; mehr leistet auch `shred` dort nicht.
fn vernichten(pfad: &Path) -> std::io::Result<()> {
    let mut datei = std::fs::OpenOptions::new().write(true).open(pfad)?;
    let laenge = usize::try_from(datei.metadata()?.len()).unwrap_or(0);
    datei.write_all(&vec![0; laenge])?;
    datei.sync_all()?;
    drop(datei);
    std::fs::remove_file(pfad)
}

/// Wann nanohive zuletzt eingerichtet wurde. `None`: noch nie. Daran merkt die
/// laufende App, dass es etwas Neues zu verbinden gibt.
pub(crate) fn eingerichtet_am(verzeichnis: &Path) -> Option<SystemTime> {
    std::fs::metadata(ortsdatei(verzeichnis))
        .and_then(|angaben| angaben.modified())
        .ok()
}

/// Sagt dem Kern, was der Befehl hinterlassen hat. Verbindet noch nicht.
pub(crate) async fn aus_dem_tresor(
    kern: &Kern,
    tresor: &dyn Tresor,
    verzeichnis: &Path,
) -> Result<(), String> {
    let ort = std::fs::read_to_string(ortsdatei(verzeichnis))
        .map_err(|fehler| format!("Der Pfad des Sockets ist nicht lesbar: {fehler}"))?;
    let schluessel = tresor
        .lies(KENNUNG.to_owned())
        .map_err(|fehler| fehler.to_string())?
        .ok_or("Im Schlüsselbund liegt kein Schlüssel für nanohive.")?;
    verbinden(kern, ort.trim(), &schluessel)
        .await
        .map_err(|fehler| ohne_geheimnis(&mit_technik(&fehler), &schluessel))
}

/// Für das Terminal und das Protokoll: der Satz und dahinter, was die Technik
/// sagt. Die Oberfläche zeigt die Technik nur unter „Details“.
fn mit_technik(fehler: &Vorschlagsfehler) -> String {
    match fehler.technik() {
        Some(technik) => format!("{fehler} ({technik})"),
        None => fehler.to_string(),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;

    use nanohive_zugang::attrappe::{Attrappe, SCHLUESSEL, vorschlag};
    use tracing_subscriber::prelude::*;

    use super::*;
    use crate::konto_einrichten::tests::{Taschentresor, Wegwerf, kern};

    /// nanohives Port. Ein Ausweichen ginge dorthin.
    const PORT: u16 = 7878;

    struct Aufbau {
        verzeichnis: Wegwerf,
        tresor: Arc<Taschentresor>,
        kern: Arc<Kern>,
    }

    impl Aufbau {
        fn neu(name: &str) -> Self {
            let verzeichnis = Wegwerf::neu(&format!("nanohive-{name}"));
            let tresor = Arc::new(Taschentresor::default());
            let kern = kern(&verzeichnis, tresor.clone());
            Self {
                verzeichnis,
                tresor,
                kern,
            }
        }

        fn pfad(&self, name: &str) -> PathBuf {
            self.verzeichnis.0.join(name)
        }

        fn schluesseldatei(&self, schluessel: &str) -> PathBuf {
            let pfad = self.pfad("rustymail.key");
            std::fs::write(&pfad, format!("{schluessel}\n")).expect("schreiben");
            std::fs::set_permissions(&pfad, std::fs::Permissions::from_mode(0o600))
                .expect("rechte");
            pfad
        }

        async fn einrichten(&self, datei: &Path) -> Result<String, String> {
            einrichten(
                &self.kern,
                &*self.tresor,
                &self.verzeichnis.0,
                &self.pfad("n.sock"),
                datei,
            )
            .await
        }

        fn im_tresor(&self) -> Option<String> {
            self.tresor.lies(KENNUNG.to_owned()).expect("Tresor")
        }
    }

    #[derive(Clone, Default)]
    struct Mitschrift(Arc<Mutex<Vec<u8>>>);

    impl Write for Mitschrift {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("sperre").extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Alles im selben Faden, sonst entginge der Mitschrift etwas.
    #[tokio::test]
    async fn der_schluessel_landet_im_tresor_und_sonst_nirgends() {
        let mitschrift = Mitschrift::default();
        let schreiber = mitschrift.clone();
        let _hoert = tracing_subscriber::registry()
            .with(tracing_subscriber::filter::filter_fn(|meldung| {
                mail_core::protokoll_erlaubt(meldung.target(), *meldung.level())
            }))
            .with(tracing_subscriber::fmt::layer().with_writer(move || schreiber.clone()))
            .set_default();

        let aufbau = Aufbau::neu("tresor");
        let nanohive = Attrappe::auf_socket(&aufbau.pfad("n.sock")).await;
        nanohive.vorschlagen(vorschlag("abteilung", "Ja"));
        let datei = aufbau.schluesseldatei(SCHLUESSEL);
        let meldung = aufbau.einrichten(&datei).await.expect("eingerichtet");

        assert_eq!(aufbau.im_tresor().as_deref(), Some(SCHLUESSEL));
        assert!(!datei.exists(), "die Schlüsseldatei liegt noch da");
        assert!(!meldung.contains(SCHLUESSEL));

        // Und so findet ihn die App beim nächsten Start.
        assert!(eingerichtet_am(&aufbau.verzeichnis.0).is_some());
        aufbau.kern.nanohive_trennen().await;
        aus_dem_tresor(&aufbau.kern, &*aufbau.tresor, &aufbau.verzeichnis.0)
            .await
            .expect("verbunden");
        aufbau.kern.vorschlaege_abgleichen().await.expect("gelesen");
        assert_eq!(aufbau.kern.vorschlaege().await.unwrap().wartende.len(), 1);

        let protokoll = String::from_utf8_lossy(&mitschrift.0.lock().unwrap()).into_owned();
        assert!(protokoll.contains("nanohive eingerichtet"), "{protokoll}");
        assert!(!protokoll.contains(SCHLUESSEL), "{protokoll}");
        for eintrag in std::fs::read_dir(&aufbau.verzeichnis.0).expect("Verzeichnis") {
            let pfad = eintrag.expect("Eintrag").path();
            if pfad.is_file() {
                let inhalt = std::fs::read(&pfad).expect("lesen");
                let gesucht = SCHLUESSEL.as_bytes();
                assert!(
                    !inhalt.windows(gesucht.len()).any(|teil| teil == gesucht),
                    "der Schlüssel steht in {}",
                    pfad.display()
                );
            }
        }
    }

    #[tokio::test]
    async fn scheitert_die_probe_bleibt_alles_wie_es_war() {
        let aufbau = Aufbau::neu("probe");
        let unveraendert = |datei: &Path| {
            assert!(datei.exists());
            assert_eq!(aufbau.im_tresor(), None);
            assert_eq!(eingerichtet_am(&aufbau.verzeichnis.0), None);
        };

        let datei = aufbau.schluesseldatei(SCHLUESSEL);
        let grund = aufbau.einrichten(&datei).await.unwrap_err();
        assert!(grund.contains("nicht erreichbar"), "{grund}");
        assert!(grund.contains("Gruppe nanohive-app"), "{grund}");
        unveraendert(&datei);

        let nanohive = Attrappe::auf_socket(&aufbau.pfad("n.sock")).await;
        let datei = aufbau.schluesseldatei("nh_falsch");
        let grund = aufbau.einrichten(&datei).await.unwrap_err();
        assert!(grund.contains("kennt den Schlüssel"), "{grund}");
        assert!(!grund.contains("nh_falsch"), "{grund}");
        unveraendert(&datei);

        nanohive.rechte(&["refuse"]);
        let datei = aufbau.schluesseldatei(SCHLUESSEL);
        let grund = aufbau.einrichten(&datei).await.unwrap_err();
        assert!(grund.contains("darf das nicht"), "{grund}");
        unveraendert(&datei);
    }

    #[tokio::test]
    async fn eine_offene_datei_oder_ein_verweis_wird_nicht_genommen() {
        let aufbau = Aufbau::neu("datei");
        let nanohive = Attrappe::auf_socket(&aufbau.pfad("n.sock")).await;
        let datei = aufbau.schluesseldatei(SCHLUESSEL);
        let verweis = aufbau.pfad("verweis");
        std::os::unix::fs::symlink(&datei, &verweis).expect("Verweis");
        let grund = aufbau.einrichten(&verweis).await.unwrap_err();
        assert!(grund.contains("ist ein Verweis"), "{grund}");

        std::fs::set_permissions(&datei, std::fs::Permissions::from_mode(0o644)).expect("rechte");
        let grund = aufbau.einrichten(&datei).await.unwrap_err();
        assert!(grund.contains("Rechte 644"), "{grund}");
        assert!(datei.exists() && aufbau.im_tresor().is_none());
        assert!(nanohive.anfragen().is_empty());
    }

    /// Auf nanohives Port lauscht ein Programm, das jeden Schlüssel nähme. Die
    /// App darf es nicht einmal ansprechen. Ist der Port hier schon belegt,
    /// antwortete beim Ausweichen jener, und es hieße nicht „nicht erreichbar“.
    #[tokio::test]
    async fn fehlt_der_socket_weicht_die_app_nicht_auf_den_port_aus() {
        let aufbau = Aufbau::neu("port");
        let fremd = Attrappe::auf_port(PORT).await;
        aufbau
            .tresor
            .schreib(KENNUNG.to_owned(), SCHLUESSEL.to_owned())
            .expect("Tresor");
        let socket = aufbau.pfad("gibt-es-nicht.sock");
        ort_schreiben(&ortsdatei(&aufbau.verzeichnis.0), socket.to_str().unwrap()).expect("Ort");

        aus_dem_tresor(&aufbau.kern, &*aufbau.tresor, &aufbau.verzeichnis.0)
            .await
            .expect("eingelesen");
        let weg = aufbau.kern.vorschlaege_abgleichen().await;
        assert!(
            matches!(weg, Err(Vorschlagsfehler::NichtErreichbar { .. })),
            "{weg:?}"
        );
        let liste = aufbau.kern.vorschlaege().await.expect("Liste");
        assert!(
            liste
                .stoerung
                .is_some_and(|text| text.starts_with("nanohive ist nicht erreichbar"))
        );
        if let Some(fremd) = fremd {
            assert_eq!(fremd.anfragen(), Vec::<String>::new());
        }
    }

    #[tokio::test]
    async fn fehlt_der_schluessel_ist_nichts_eingerichtet() {
        let aufbau = Aufbau::neu("ohne");
        assert_eq!(eingerichtet_am(&aufbau.verzeichnis.0), None);
        ort_schreiben(&ortsdatei(&aufbau.verzeichnis.0), "/run/x.sock").expect("Ort");
        let grund = aus_dem_tresor(&aufbau.kern, &*aufbau.tresor, &aufbau.verzeichnis.0)
            .await
            .unwrap_err();
        assert!(grund.contains("kein Schlüssel"), "{grund}");
        assert!(!aufbau.kern.vorschlaege().await.unwrap().eingerichtet);
    }
}
