//! Der HTTP-Klient: dieselbe TLS-Einrichtung wie beim Mailabruf
//! (`mail_proto::tls`), damit es auf jeder Plattform nur einen
//! Krypto-Anbieter (ring) und einen Zertifikatsprüfer gibt (#1858).

use std::time::Duration;

use mail_proto::tls::{Trust, http_client};

use crate::AssistantError;

pub(crate) fn client(
    client_builder: reqwest::ClientBuilder,
) -> Result<reqwest::Client, AssistantError> {
    http_client(Trust::Platform, client_builder).map_err(|reason| AssistantError::Setup { reason })
}

/// Bis die Verbindung steht. Länger heißt: nicht erreichbar.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
