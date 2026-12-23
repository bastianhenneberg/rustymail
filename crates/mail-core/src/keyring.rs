//! Zugangsdaten gehören nicht in den Kern.
//!
//! Der Kern braucht ein Passwort oder Token für die Dauer einer Verbindung
//! und danach nicht mehr. Wo es zwischen zwei Starts liegt, entscheidet die
//! Plattform: iOS Keychain, Android Keystore, auf dem Linux-Desktop der
//! Secret Service. Hielte der Kern es selbst, läge es in einer Datei, die
//! jede andere App auf dem Rechner lesen kann — und ein Speicherabbild des
//! Prozesses enthielte es im Klartext.

use crate::error::Result;

#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait Keyring: Send + Sync {
    /// `kennung` ist stabil pro Konto und Zweck, etwa `"konto:7:imap"`.
    fn read(&self, id: String) -> Result<Option<String>>;
    fn write(&self, id: String, secret: String) -> Result<()>;
    fn delete(&self, id: String) -> Result<()>;
}
