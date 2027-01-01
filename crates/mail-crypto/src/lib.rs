//! Signatures and encryption. Still empty.
//!
//! **The decision already made here:** `sequoia-openpgp` with the RustCrypto
//! backend (`crypto-rust`), not with Nettle. Nettle pulls in GMP as a C
//! library, which then has to be cross-compiled for aarch64-apple-ios,
//! aarch64-apple-ios-sim, aarch64-linux-android and x86_64-linux-android.
//! That is the point where mobile builds break — and it only shows once the
//! core has long been built against Nettle.
//!
//! S/MIME is the more important of the two: in business mail it is more
//! common than OpenPGP.

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("noch nicht gebaut: {0}")]
    NotYetBuilt(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verification {
    /// Validly signed, and the key belongs to the sender.
    Valid {
        signer: String,
    },
    /// Signature mathematically valid, but the key is not trusted.
    UnknownKey {
        signer: String,
    },
    Invalid {
        reason: String,
    },
    /// No signature present — the normal case, and not a finding.
    Unsigned,
}
