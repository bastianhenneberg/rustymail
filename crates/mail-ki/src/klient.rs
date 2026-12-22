//! Der HTTP-Klient: dieselbe TLS-Einrichtung wie beim Mailabruf
//! (`mail_proto::tls`), damit es auf jeder Plattform nur einen
//! Krypto-Anbieter (ring) und einen Zertifikatsprüfer gibt (#1858).

use std::time::Duration;

use mail_proto::tls::{Vertrauen, http_klient};

use crate::Assistentfehler;

pub(crate) fn klient(bauer: reqwest::ClientBuilder) -> Result<reqwest::Client, Assistentfehler> {
    http_klient(Vertrauen::Plattform, bauer).map_err(|grund| Assistentfehler::Einrichtung { grund })
}

/// Bis die Verbindung steht. Länger heißt: nicht erreichbar.
pub(crate) const VERBINDEN: Duration = Duration::from_secs(10);
