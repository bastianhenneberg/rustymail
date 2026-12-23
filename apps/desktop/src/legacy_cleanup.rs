//! On start, clears away what the former link to a local nanohive left behind
//! (#11755).
//!
//! **As of 22.12.2026.** On that day Bastian decided: on workstations RustyMail
//! runs alone, without a local nanohive. The command `rustymail nanohive-einrichten`
//! has been gone since. What it created is still on some machines: the key
//! `nanohive:zugang` in the keyring and the file `<data directory>/nanohive`
//! with the path of the socket. An access key that no program uses any more
//! should not stay in the keyring.
//!
//! **This file can go once no installation is still at the state before
//! 22.12.2026.**
//!
//! The keyring is only asked if the file is there. Without it there is nothing
//! to do, and on the Mac no dialog asks either. Nothing here aborts the start:
//! if something fails, it is in the log, and the next start tries again.

use std::path::{Path, PathBuf};

use mail_core::Keyring;

/// The key was stored in the keyring under this name.
const KEY_ID: &str = "nanohive:zugang";

fn place_file(dir: &Path) -> PathBuf {
    dir.join("nanohive")
}

/// First the key, then the file: if the key stays, the file stays too, and
/// the next start asks again.
pub(crate) fn clean_up(keyring_store: &dyn Keyring, dir: &Path) {
    let place = place_file(dir);
    if std::fs::symlink_metadata(&place).is_err() {
        return;
    }
    if let Err(error) = keyring_store.delete(KEY_ID.to_owned()) {
        tracing::warn!(%error, "old nanohive key not deleted, next start tries again");
        return;
    }
    match std::fs::remove_file(&place) {
        Ok(()) => tracing::info!("leftovers of the old nanohive link removed"),
        Err(error) => {
            tracing::warn!(%error, file = %place.display(), "old nanohive file not deleted")
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::account_setup::tests::{Disposable, PocketKeyring};

    /// What else is in the data directory and the keyring.
    const ACCOUNT: &str = "konto:1:imap";

    fn old_state(name: &str) -> (Disposable, PocketKeyring) {
        let dir = Disposable::new(&format!("altlast-{name}"));
        let keyring_store = PocketKeyring::default();
        keyring_store
            .write(KEY_ID.to_owned(), "nh_nur-ein-test".to_owned())
            .expect("keyring");
        keyring_store
            .write(ACCOUNT.to_owned(), "geheim".to_owned())
            .expect("keyring");
        std::fs::write(place_file(&dir.0), "/run/nanohive-app/nanohive.sock\n")
            .expect("place file");
        std::fs::write(dir.0.join("mail.db"), "Mails").expect("mails");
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

        // On the next start: nothing left, nothing happens.
        clean_up(&keyring_store, &dir.0);
        assert_eq!(
            keyring_store.read(ACCOUNT.to_owned()).unwrap().as_deref(),
            Some("geheim")
        );
    }

    /// Without the file the keyring is not asked.
    #[test]
    fn without_file_no_reach_into_the_keyring() {
        let (dir, keyring_store) = old_state("ohne-datei");
        std::fs::remove_file(place_file(&dir.0)).expect("remove");
        clean_up(&Plain(keyring_store), &dir.0);
    }

    /// A keyring that lets nothing be deleted (locked, refused).
    struct Plain(PocketKeyring);

    impl Keyring for Plain {
        fn read(&self, id: String) -> mail_core::Result<Option<String>> {
            self.0.read(id)
        }
        fn write(&self, id: String, secret: String) -> mail_core::Result<()> {
            self.0.write(id, secret)
        }
        fn delete(&self, _: String) -> mail_core::Result<()> {
            panic!("the keyring was asked");
        }
    }

    /// If the keyring refuses, the file stays and the start goes on.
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
