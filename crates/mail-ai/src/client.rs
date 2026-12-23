//! The HTTP client: the same TLS config as for fetching mail
//! (`mail_proto::tls`), so that every platform has only one crypto
//! provider (ring) and one certificate verifier (#1858).

use std::time::Duration;

use mail_proto::tls::{Trust, http_client};

use crate::AssistantError;

pub(crate) fn client(
    client_builder: reqwest::ClientBuilder,
) -> Result<reqwest::Client, AssistantError> {
    http_client(Trust::Platform, client_builder).map_err(|reason| AssistantError::Setup { reason })
}

/// Until the connection is up. Longer means: not reachable.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
