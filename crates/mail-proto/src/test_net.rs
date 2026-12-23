//! The test net guard: a test build talks to this machine and to nobody else.
//!
//! A test once lost its connection and quietly dialled a new one to an
//! invented host name that turned out to be a real, foreign domain, with a
//! made-up login, on every run (#11844). So a build with `test-support`
//! checks the host **before** any name lookup or connection. Allowed are
//! loopback and what someone named on purpose: [`allow_host`], or the
//! environment variable [`ALLOWED_HOSTS_VARIABLE`].
//!
//! This module only exists with the feature `test-support`; a release build
//! contains none of it.

use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, PoisonError};

use reqwest::Url;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// Further hosts a test build may talk to, separated by commas.
pub const ALLOWED_HOSTS_VARIABLE: &str = "RUSTYMAIL_TEST_HOSTS";

static ALLOWED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// The connection the guard did not let through.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "test build: refused to connect to {host}; only this machine and hosts \
     named in {ALLOWED_HOSTS_VARIABLE} are allowed"
)]
pub struct RefusedHost {
    pub host: String,
}

/// Allows a test server for the rest of this process. Takes a host or a
/// whole address (`https://mail.example.org:8080`). Meant for the ignored
/// tests whose server a person names in the environment.
pub fn allow_host(host_or_url: &str) {
    let host = normalized(host_or_url);
    if !host.is_empty() {
        ALLOWED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(host);
    }
}

/// Must be asked before every connection.
pub fn check(host: &str) -> Result<(), RefusedHost> {
    let from_env = std::env::var(ALLOWED_HOSTS_VARIABLE).unwrap_or_default();
    if is_allowed(host, &from_env) {
        return Ok(());
    }
    let refused = RefusedHost {
        host: normalized(host),
    };
    // Some callers swallow the error or show a generic sentence. The output
    // of a failing test should name the host all the same.
    eprintln!("{refused}");
    Err(refused)
}

/// `from_env` is an argument because tests set no environment.
fn is_allowed(host: &str, from_env: &str) -> bool {
    let host = normalized(host);
    is_loopback(&host)
        // The Android emulator's name for the machine it runs on.
        || (cfg!(target_os = "android") && host == "10.0.2.2")
        || from_env.split(',').any(|entry| !host.is_empty() && normalized(entry) == host)
        || ALLOWED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&host)
}

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.to_canonical().is_loopback())
}

fn normalized(host_or_url: &str) -> String {
    let text = host_or_url.trim();
    let host = if text.contains("://") {
        Url::parse(text)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_default()
    } else {
        text.to_owned()
    };
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

/// The refusal, if that is why a request failed.
pub fn refusal<'a>(error: &'a (dyn std::error::Error + 'static)) -> Option<&'a RefusedHost> {
    let mut current = Some(error);
    while let Some(error) = current {
        if let Some(refused) = error.downcast_ref::<RefusedHost>() {
            return Some(refused);
        }
        current = error.source();
    }
    None
}

/// Puts the guard into an HTTP client, redirects included.
///
/// Names are caught where they are looked up. Addresses in digits are never
/// looked up, so the proxy hook, which sees every request, sends the refused
/// ones to a name that ends at the same place. Setting a proxy also keeps the
/// client away from one in the environment.
pub(crate) fn guarded(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    builder
        .dns_resolver(GuardedResolver)
        .proxy(reqwest::Proxy::custom(|url| {
            let address = normalized(url.host_str()?).parse::<IpAddr>().ok()?;
            let refused = check(&address.to_string()).is_err();
            refused.then(|| format!("http://{}{REFUSED_ADDRESS}", encoded(address)))
        }))
}

/// Never looked up: [`GuardedResolver`] turns it into the refusal.
const REFUSED_ADDRESS: &str = ".refused-address.invalid";

/// An IP address as one label of a host name.
fn encoded(address: IpAddr) -> String {
    match address {
        IpAddr::V4(address) => format!("v4-{}", address.to_bits()),
        IpAddr::V6(address) => format!("v6-{}", address.to_bits()),
    }
}

fn decoded(name: &str) -> Option<IpAddr> {
    let label = name.strip_suffix(REFUSED_ADDRESS)?;
    if let Some(bits) = label.strip_prefix("v4-") {
        return Some(IpAddr::V4(bits.parse::<u32>().ok()?.into()));
    }
    Some(IpAddr::V6(
        label.strip_prefix("v6-")?.parse::<u128>().ok()?.into(),
    ))
}

struct GuardedResolver;

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            if let Some(address) = decoded(&host) {
                return Err(RefusedHost {
                    host: address.to_string(),
                }
                .into());
            }
            check(&host)?;
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host, 0)).await?.collect();
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_machine_is_allowed() {
        for host in [
            "localhost",
            "LOCALHOST.",
            "127.0.0.1",
            "127.8.9.10",
            "::1",
            "[::1]",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_allowed(host, ""), "{host}");
        }
    }

    #[test]
    fn everything_else_is_refused() {
        for host in [
            "",
            "mail.example.org",
            "example.com",
            "server.invalid",
            "localhost.example.org",
            "127.0.0.1.example.org",
            "0.0.0.0",
            "192.0.2.1",
            "192.168.1.20",
            "::",
            "2001:db8::1",
        ] {
            assert!(!is_allowed(host, ""), "{host}");
            assert!(!is_allowed(host, " , "), "{host} with an empty list");
        }
    }

    #[test]
    fn a_named_test_server_is_allowed_and_only_that_one() {
        let named = "stalwart.example.org, http://192.0.2.7:11434";
        assert!(is_allowed("Stalwart.Example.org", named));
        assert!(is_allowed("192.0.2.7", named));
        assert!(!is_allowed("example.org", named));
        assert!(!is_allowed("192.0.2.70", named));

        assert!(!is_allowed("allowed-by-call.example.org", ""));
        allow_host("https://allowed-by-call.example.org:8443/jmap");
        assert!(is_allowed("allowed-by-call.example.org", ""));
    }

    #[test]
    fn a_refused_address_survives_the_detour() {
        for text in ["192.0.2.1", "2001:db8::1"] {
            let address: IpAddr = text.parse().expect("address");
            let name = format!("{}{REFUSED_ADDRESS}", encoded(address));
            assert_eq!(decoded(&name), Some(address));
        }
    }
}
