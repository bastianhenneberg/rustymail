//! Credentials do not belong in the core.
//!
//! The core needs a password or token for the duration of a connection
//! and not afterwards. Where it lives between two launches is up to the
//! platform: iOS Keychain, Android Keystore, the Secret Service on the Linux
//! desktop. If the core held it itself, it would sit in a file that any
//! other app on the machine can read — and a memory dump of the process
//! would contain it in plain text.

use crate::error::Result;

#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait Keyring: Send + Sync {
    /// `id` is stable per account and purpose, e.g. `"konto:7:imap"`.
    fn read(&self, id: String) -> Result<Option<String>>;
    fn write(&self, id: String, secret: String) -> Result<()>;
    fn delete(&self, id: String) -> Result<()>;
}
