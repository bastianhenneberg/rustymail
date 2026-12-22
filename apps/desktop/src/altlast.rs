//! Räumt beim Start weg, was die frühere Anbindung an ein lokales nanohive
//! hinterlassen hat (#11755).
//!
//! **Stand 22.12.2026.** An diesem Tag hat Bastian entschieden: Auf
//! Arbeitsplätzen läuft RustyMail allein, ohne lokales nanohive. Der Befehl
//! `rustymail nanohive-einrichten` ist seither weg. Was er angelegt hat, liegt
//! auf manchen Rechnern noch: den Schlüssel `nanohive:zugang` im
//! Schlüsselbund und die Datei `<Datenverzeichnis>/nanohive` mit dem Pfad des
//! Sockets. Ein Zugangsschlüssel, den kein Programm mehr benutzt, soll nicht im
//! Schlüsselbund liegen bleiben.
//!
//! **Diese Datei kann weg, sobald keine Installation mehr den Stand vor dem
//! 22.12.2026 hat.**
//!
//! Der Schlüsselbund wird nur gefragt, wenn die Datei da ist. Ohne sie gibt es
//! nichts zu tun, und auf dem Mac fragt dann auch kein Dialog nach. Nichts
//! hier bricht den Start ab: Scheitert etwas, steht es im Protokoll, und der
//! nächste Start versucht es wieder.

use std::path::{Path, PathBuf};

use mail_core::Tresor;

/// Unter diesem Namen lag der Schlüssel im Tresor.
const KENNUNG: &str = "nanohive:zugang";

fn ortsdatei(verzeichnis: &Path) -> PathBuf {
    verzeichnis.join("nanohive")
}

/// Erst der Schlüssel, dann die Datei: Bleibt der Schlüssel stehen, bleibt
/// auch die Datei, und der nächste Start fragt wieder.
pub(crate) fn aufraeumen(tresor: &dyn Tresor, verzeichnis: &Path) {
    let ort = ortsdatei(verzeichnis);
    if std::fs::symlink_metadata(&ort).is_err() {
        return;
    }
    if let Err(fehler) = tresor.loesche(KENNUNG.to_owned()) {
        tracing::warn!(%fehler, "Alter nanohive-Schlüssel nicht gelöscht, nächster Start versucht es wieder");
        return;
    }
    match std::fs::remove_file(&ort) {
        Ok(()) => tracing::info!("Reste der alten nanohive-Anbindung entfernt"),
        Err(fehler) => {
            tracing::warn!(%fehler, datei = %ort.display(), "Alte nanohive-Datei nicht gelöscht")
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::konto_einrichten::tests::{Taschentresor, Wegwerf};

    /// Was sonst im Datenverzeichnis und im Schlüsselbund liegt.
    const KONTO: &str = "konto:1:imap";

    fn alter_stand(name: &str) -> (Wegwerf, Taschentresor) {
        let verzeichnis = Wegwerf::neu(&format!("altlast-{name}"));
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
    fn nimmt_schluessel_und_datei_und_sonst_nichts() {
        let (verzeichnis, tresor) = alter_stand("alles");

        aufraeumen(&tresor, &verzeichnis.0);
        assert_eq!(tresor.lies(KENNUNG.to_owned()).unwrap(), None);
        assert!(!ortsdatei(&verzeichnis.0).exists());
        assert_eq!(
            tresor.lies(KONTO.to_owned()).unwrap().as_deref(),
            Some("geheim")
        );
        assert_eq!(
            std::fs::read_to_string(verzeichnis.0.join("mail.db")).unwrap(),
            "Mails"
        );

        // Beim nächsten Start: nichts mehr da, nichts passiert.
        aufraeumen(&tresor, &verzeichnis.0);
        assert_eq!(
            tresor.lies(KONTO.to_owned()).unwrap().as_deref(),
            Some("geheim")
        );
    }

    /// Ohne Datei bleibt der Schlüsselbund ungefragt.
    #[test]
    fn ohne_datei_kein_griff_in_den_schluesselbund() {
        let (verzeichnis, tresor) = alter_stand("ohne-datei");
        std::fs::remove_file(ortsdatei(&verzeichnis.0)).expect("weg");
        aufraeumen(&Stur(tresor), &verzeichnis.0);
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
            panic!("Der Schlüsselbund wurde gefragt");
        }
    }

    /// Verweigert der Schlüsselbund, bleibt die Datei, und der Start geht weiter.
    #[test]
    fn verweigert_der_schluesselbund_bleibt_die_datei() {
        struct Gesperrt(Taschentresor);
        impl Tresor for Gesperrt {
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
        let (verzeichnis, tresor) = alter_stand("gesperrt");
        let tresor = Gesperrt(tresor);
        aufraeumen(&tresor, &verzeichnis.0);
        assert!(tresor.lies(KENNUNG.to_owned()).unwrap().is_some());
        assert!(ortsdatei(&verzeichnis.0).exists());
    }
}
