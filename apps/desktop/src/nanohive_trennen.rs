//! `rustymail nanohive-trennen`: das Gegenstück zu `nanohive-einrichten`
//! (#11730).
//!
//! Der Befehl löscht genau das, was `nanohive-einrichten` hinterlässt: den
//! Schlüssel `nanohive:zugang` im Schlüsselbund und die Datei
//! `<Datenverzeichnis>/nanohive` mit dem Pfad des Sockets. Konten, Mails und
//! Einstellungen bleiben, wie sie sind. Danach ist RustyMail ein Mailprogramm
//! ohne nanohive und zeigt beim nächsten Start keinen Vorschlagsbereich.
//!
//! Er darf beliebig oft laufen. Ist nichts mehr da, sagt er das und endet
//! ohne Fehler, damit ein Deinstallationsskript ihn bedenkenlos rufen kann.
//!
//! Er braucht den Kern nicht und öffnet deshalb auch die Datenbank nicht.

use std::path::Path;
use std::process::ExitCode;

use mail_core::Tresor;

use crate::nanohive_einrichten::{KENNUNG, ortsdatei};
use crate::{Schluesselbund, datenverzeichnis};

pub(crate) const BEFEHL: &str = "nanohive-trennen";

/// Der ganze Unterbefehl. `argumente` ist, was nach seinem Namen kommt.
pub(crate) fn ausfuehren(mut argumente: impl Iterator<Item = std::ffi::OsString>) -> ExitCode {
    if argumente.next().is_some() {
        eprintln!("Aufruf: rustymail {BEFEHL}");
        return ExitCode::from(2);
    }
    let verzeichnis = datenverzeichnis();
    println!("Datenverzeichnis: {verzeichnis}");
    match trennen(&Schluesselbund, Path::new(&verzeichnis)) {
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

/// Erst der Schlüssel, dann die Datei. Lässt sich der Schlüssel nicht
/// löschen, ist nichts geändert. Bleibt nur die Datei stehen, findet die App
/// keinen Schlüssel mehr und verbindet nicht; ein zweiter Aufruf räumt sie
/// weg.
pub(crate) fn trennen(tresor: &dyn Tresor, verzeichnis: &Path) -> Result<String, String> {
    let ort = ortsdatei(verzeichnis);
    let schluessel_da = tresor
        .lies(KENNUNG.to_owned())
        .map_err(|fehler| fehler.to_string())?
        .is_some();
    let datei_da = std::fs::symlink_metadata(&ort).is_ok();
    if !schluessel_da && !datei_da {
        return Ok("Nichts zu trennen: nanohive ist hier nicht eingerichtet.".to_owned());
    }

    if schluessel_da {
        tresor
            .loesche(KENNUNG.to_owned())
            .map_err(|fehler| format!("{fehler}\nNichts geändert."))?;
    }
    if datei_da {
        std::fs::remove_file(&ort).map_err(|fehler| {
            format!(
                "Der Schlüssel ist gelöscht, aber {} nicht: {fehler}",
                ort.display()
            )
        })?;
    }
    tracing::info!("nanohive getrennt");
    Ok(
        "nanohive getrennt: Der Schlüssel ist aus dem Schlüsselbund gelöscht, \
        der Pfad des Sockets vergessen. Konten und Mails sind unverändert."
            .to_owned(),
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::konto_einrichten::tests::{Taschentresor, Wegwerf};
    use crate::nanohive_einrichten::eingerichtet_am;

    /// Was sonst im Datenverzeichnis und im Schlüsselbund liegt.
    const KONTO: &str = "konto:1:imap";

    fn eingerichtet(name: &str) -> (Wegwerf, Taschentresor) {
        let verzeichnis = Wegwerf::neu(&format!("trennen-{name}"));
        let tresor = Taschentresor::default();
        tresor
            .schreib(KENNUNG.to_owned(), "nh_nur-ein-test".to_owned())
            .expect("Tresor");
        tresor
            .schreib(KONTO.to_owned(), "geheim".to_owned())
            .expect("Tresor");
        std::fs::write(
            ortsdatei(&verzeichnis.0),
            "/run/nanohive-app/nanohive.sock\n",
        )
        .expect("Ort");
        std::fs::write(verzeichnis.0.join("mail.db"), "Mails").expect("Mails");
        (verzeichnis, tresor)
    }

    #[test]
    fn nimmt_schluessel_und_ort_und_sonst_nichts() {
        let (verzeichnis, tresor) = eingerichtet("alles");
        assert!(eingerichtet_am(&verzeichnis.0).is_some());

        let meldung = trennen(&tresor, &verzeichnis.0).expect("getrennt");
        assert!(meldung.starts_with("nanohive getrennt"), "{meldung}");
        assert_eq!(tresor.lies(KENNUNG.to_owned()).unwrap(), None);
        assert!(!ortsdatei(&verzeichnis.0).exists());
        // Daran entscheidet die App beim Start, ob es nanohive gibt.
        assert_eq!(eingerichtet_am(&verzeichnis.0), None);

        assert_eq!(
            tresor.lies(KONTO.to_owned()).unwrap().as_deref(),
            Some("geheim")
        );
        assert_eq!(
            std::fs::read_to_string(verzeichnis.0.join("mail.db")).unwrap(),
            "Mails"
        );

        // Ein zweites Mal: nichts mehr da, kein Fehler.
        let meldung = trennen(&tresor, &verzeichnis.0).expect("zweimal");
        assert!(meldung.starts_with("Nichts zu trennen"), "{meldung}");
    }

    /// Ein halb eingerichtetes oder halb getrenntes nanohive räumt er ebenso.
    #[test]
    fn raeumt_auch_was_nur_halb_da_ist() {
        let (verzeichnis, tresor) = eingerichtet("ohne-datei");
        std::fs::remove_file(ortsdatei(&verzeichnis.0)).expect("weg");
        trennen(&tresor, &verzeichnis.0).expect("getrennt");
        assert_eq!(tresor.lies(KENNUNG.to_owned()).unwrap(), None);

        let (verzeichnis, tresor) = eingerichtet("ohne-schluessel");
        tresor.loesche(KENNUNG.to_owned()).expect("weg");
        trennen(&tresor, &verzeichnis.0).expect("getrennt");
        assert!(!ortsdatei(&verzeichnis.0).exists());
    }

    /// Ein Schlüsselbund, der nichts löschen lässt (gesperrt, abgelehnt).
    struct Stur(Taschentresor);

    impl Tresor for Stur {
        fn lies(&self, kennung: String) -> mail_core::Ergebnis<Option<String>> {
            self.0.lies(kennung)
        }
        fn schreib(&self, kennung: String, geheimnis: String) -> mail_core::Ergebnis<()> {
            self.0.schreib(kennung, geheimnis)
        }
        fn loesche(&self, _: String) -> mail_core::Ergebnis<()> {
            Err(mail_core::Fehler::Speicher {
                grund: "Tresoreintrag nicht löschbar: gesperrt".to_owned(),
            })
        }
    }

    #[test]
    fn verweigert_der_schluesselbund_bleibt_alles_wie_es_war() {
        let (verzeichnis, tresor) = eingerichtet("stur");
        let tresor = Stur(tresor);
        let grund = trennen(&tresor, &verzeichnis.0).unwrap_err();
        assert!(grund.contains("nicht löschbar"), "{grund}");
        assert!(grund.contains("Nichts geändert"), "{grund}");
        assert!(tresor.lies(KENNUNG.to_owned()).unwrap().is_some());
        assert!(eingerichtet_am(&verzeichnis.0).is_some());
    }
}
