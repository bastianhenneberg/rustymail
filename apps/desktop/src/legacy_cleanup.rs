//! Räumt beim Start weg, was die frühere Anbindung an ein lokales nanohive
//! hinterlassen hat (#11755).
//!
//! **Stand 22.12.2026.** An diesem Tag hat Bastian entschieden: Auf
//! Arbeitsplätzen läuft RustyMail allein, ohne lokales nanohive. Der Befehl
//! `rustymail nanohive-set_up` ist seither weg. Was er angelegt hat, liegt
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

use mail_core::Keyring;

/// Unter diesem Namen lag der Schlüssel im Tresor.
const KEY_ID: &str = "nanohive:zugang";

fn place_file(dir: &Path) -> PathBuf {
    dir.join("nanohive")
}

/// Erst der Schlüssel, dann die Datei: Bleibt der Schlüssel stehen, bleibt
/// auch die Datei, und der nächste Start fragt wieder.
pub(crate) fn clean_up(keyring_store: &dyn Keyring, dir: &Path) {
    let place = place_file(dir);
    if std::fs::symlink_metadata(&place).is_err() {
        return;
    }
    if let Err(error) = keyring_store.delete(KEY_ID.to_owned()) {
        tracing::warn!(%error, "Alter nanohive-Schlüssel nicht gelöscht, nächster Start versucht es wieder");
        return;
    }
    match std::fs::remove_file(&place) {
        Ok(()) => tracing::info!("Reste der alten nanohive-Anbindung entfernt"),
        Err(error) => {
            tracing::warn!(%error, file = %place.display(), "Alte nanohive-Datei nicht gelöscht")
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::account_setup::tests::{Disposable, PocketKeyring};

    /// Was sonst im Datenverzeichnis und im Schlüsselbund liegt.
    const ACCOUNT: &str = "konto:1:imap";

    fn old_state(name: &str) -> (Disposable, PocketKeyring) {
        let dir = Disposable::new(&format!("altlast-{name}"));
        let keyring_store = PocketKeyring::default();
        keyring_store
            .write(KEY_ID.to_owned(), "nh_nur-ein-test".to_owned())
            .expect("Tresor");
        keyring_store
            .write(ACCOUNT.to_owned(), "geheim".to_owned())
            .expect("Tresor");
        std::fs::write(place_file(&dir.0), "/run/nanohive-app/nanohive.sock\n").expect("Ort");
        std::fs::write(dir.0.join("mail.db"), "Mails").expect("Mails");
        (dir, keyring_store)
    }

    #[test]
    fn takes_key_and_file_and_nothing_else() {
        let (dir, keyring_store) = old_state("alles");

        clean_up(&keyring_store, &dir.0);
        assert_eq!(keyring_store.read(KEY_ID.to_owned()).unwrap(), None);
        assert!(!place_file(&dir.0).exists());
        assert_eq!(
            keyring_store.read(ACCOUNT.to_owned()).unwrap().as_deref(),
            Some("geheim")
        );
        assert_eq!(
            std::fs::read_to_string(dir.0.join("mail.db")).unwrap(),
            "Mails"
        );

        // Beim nächsten Start: nichts mehr da, nichts passiert.
        clean_up(&keyring_store, &dir.0);
        assert_eq!(
            keyring_store.read(ACCOUNT.to_owned()).unwrap().as_deref(),
            Some("geheim")
        );
    }

    /// Ohne Datei bleibt der Schlüsselbund ungefragt.
    #[test]
    fn without_file_no_reach_into_the_keyring() {
        let (dir, keyring_store) = old_state("ohne-datei");
        std::fs::remove_file(place_file(&dir.0)).expect("weg");
        clean_up(&Plain(keyring_store), &dir.0);
    }

    /// Ein Schlüsselbund, der nichts löschen lässt (gesperrt, abgelehnt).
    struct Plain(PocketKeyring);

    impl Keyring for Plain {
        fn read(&self, id: String) -> mail_core::Result<Option<String>> {
            self.0.read(id)
        }
        fn write(&self, id: String, secret: String) -> mail_core::Result<()> {
            self.0.write(id, secret)
        }
        fn delete(&self, _: String) -> mail_core::Result<()> {
            panic!("Der Schlüsselbund wurde gefragt");
        }
    }

    /// Verweigert der Schlüsselbund, bleibt die Datei, und der Start geht weiter.
    #[test]
    fn if_the_keyring_refuses_the_file_stays() {
        struct Blocked(PocketKeyring);
        impl Keyring for Blocked {
            fn read(&self, id: String) -> mail_core::Result<Option<String>> {
                self.0.read(id)
            }
            fn write(&self, id: String, secret: String) -> mail_core::Result<()> {
                self.0.write(id, secret)
            }
            fn delete(&self, _: String) -> mail_core::Result<()> {
                Err(mail_core::CoreError::Store {
                    reason: "Tresoreintrag nicht löschbar: gesperrt".to_owned(),
                })
            }
        }
        let (dir, keyring_store) = old_state("gesperrt");
        let keyring_store = Blocked(keyring_store);
        clean_up(&keyring_store, &dir.0);
        assert!(keyring_store.read(KEY_ID.to_owned()).unwrap().is_some());
        assert!(place_file(&dir.0).exists());
    }
}
