//! Login in the browser: OAuth 2.0 Authorization Code with PKCE (RFC 6749,
//! RFC 7636, RFC 8252).
//!
//! This holds the protocol and nothing else: build the authorization URL,
//! read the callback URL, exchange the code for tokens, refresh an expired
//! token. Who the providers are, where the tokens are kept and who opens the
//! browser, this module does not know.
//!
//! **By hand instead of via the `oauth2` crate**, for the same reason as
//! with JMAP: it is two POST requests and a hash, and `reqwest` is already
//! there.
//!
//! **No token in an error message.** From the provider's responses only
//! `error` and `error_description` go upwards, never the body.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use ring::rand::SecureRandom;

use crate::{ProtocolError, Result};

/// How a provider is addressed.
#[derive(Debug, Clone)]
pub struct ProviderConfig {
    /// The client ID from the registration.
    pub id: String,
    /// Only Google issues a "secret" for desktop apps too and requires it
    /// for the exchange. It is in every shipped program and, according to
    /// Google, explicitly not a secret; the security comes from PKCE.
    pub secret: Option<String>,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    /// Space-separated, as they go into the URL.
    pub scopes: String,
    /// The scope without which the login is useless. Google lets the user
    /// untick individual boxes — then a valid token arrives with which
    /// nothing can be read.
    pub required_scope: Option<String>,
    /// What else the provider needs in the authorization URL.
    pub extra_params: Vec<(String, String)>,
}

/// The proof that start and end of the login come from the same program.
pub struct Pkce {
    verifier: String,
}

impl Pkce {
    pub fn new() -> Result<Self> {
        Ok(Self {
            verifier: random_token()?,
        })
    }

    pub fn from_verifier(verifier: impl Into<String>) -> Self {
        Self {
            verifier: verifier.into(),
        }
    }

    pub fn verifier(&self) -> &str {
        &self.verifier
    }

    /// `BASE64URL(SHA256(verifier))` without padding (RFC 7636 §4.2).
    pub fn challenge(&self) -> String {
        let hash = ring::digest::digest(&ring::digest::SHA256, self.verifier.as_bytes());
        URL_SAFE_NO_PAD.encode(hash)
    }
}

/// 32 random bytes as 43 characters — for the verifier and for `state`.
pub fn random_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| ProtocolError::Unexpected(mail_texts::proto_no_randomness().to_owned()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The URL the browser opens. `login_hint` prefills the account when
/// logging in again.
pub fn authorization_url(
    provider: &ProviderConfig,
    redirect_uri: &str,
    state: &str,
    pkce: &Pkce,
    login_hint: Option<&str>,
) -> Result<String> {
    let mut url = reqwest::Url::parse(&provider.authorization_endpoint)
        .map_err(|error| ProtocolError::Unexpected(mail_texts::proto_login_address(error)))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("response_type", "code")
            .append_pair("client_id", &provider.id)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("scope", &provider.scopes)
            .append_pair("state", state)
            .append_pair("code_challenge", &pkce.challenge())
            .append_pair("code_challenge_method", "S256");
        for (name, value) in &provider.extra_params {
            pairs.append_pair(name, value);
        }
        if let Some(address) = login_hint {
            pairs.append_pair("login_hint", address);
        }
    }
    Ok(url.into())
}

/// What the browser comes back with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callback {
    pub state: String,
    pub response: AuthorizationResponse,
}

#[derive(Clone, PartialEq, Eq)]
pub enum AuthorizationResponse {
    Code(String),
    /// The user pressed "Cancel" or "Deny".
    Cancelled,
    Error(String),
}

/// By hand, so that the code does not end up in the log via `{:?}`.
impl std::fmt::Debug for AuthorizationResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(_) => f.write_str("Code(…)"),
            Self::Cancelled => f.write_str("Cancelled"),
            Self::Error(reason) => write!(f, "Error({reason:?})"),
        }
    }
}

/// Reads `?code=…&state=…` or `?error=…&state=…`. `None` if the URL is
/// neither — such as the browser asking for a favicon.
pub fn parse_callback(address: &str) -> Option<Callback> {
    let url = reqwest::Url::parse(address).ok()?;
    let value = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    let state = value("state")?;
    let response = match (value("error"), value("code")) {
        (Some(error), _) if error == "access_denied" => AuthorizationResponse::Cancelled,
        (Some(error), _) => {
            AuthorizationResponse::Error(value("error_description").unwrap_or(error))
        }
        (None, Some(code)) => AuthorizationResponse::Code(code),
        (None, None) => return None,
    };
    Some(Callback { state, response })
}

/// What the token endpoint delivered. No `Debug`: it contains tokens.
pub struct TokenResponse {
    pub access_token: String,
    /// Often missing on a refresh — then the previous one stays valid.
    pub refresh_token: Option<String>,
    pub expires_in: Duration,
    /// Only on the first login.
    pub person: Option<Person>,
}

/// Who logged in, from the `id_token`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub address: String,
    /// The login name for the mailbox. With Microsoft 365 it (the UPN) can
    /// differ from the address, and the login has to use it.
    pub username: String,
    /// The tenant at Microsoft (`tid`).
    pub tenant: Option<String>,
}

/// How long the token endpoint may take. Every login of the account waits
/// for it, so better an error than a stalled sync.
const TOKEN_TIMEOUT: Duration = Duration::from_secs(30);

/// Exchanges the code from the callback for tokens. `redirect_uri` must be
/// the same string as in the authorization URL.
pub async fn exchange_code(
    provider: &ProviderConfig,
    code: &str,
    redirect_uri: &str,
    pkce: &Pkce,
) -> Result<TokenResponse> {
    let response = fetch_token(
        provider,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", pkce.verifier()),
        ],
    )
    .await?;

    // If `scope` is missing, per RFC 6749 §5.1 what was requested applies.
    if let (Some(required), Some(granted)) = (&provider.required_scope, response["scope"].as_str())
        && !granted.split(' ').any(|scope| scope == required)
    {
        return Err(ProtocolError::LoginRejected(
            mail_texts::proto_mail_access_not_granted().to_owned(),
        ));
    }

    let person = response["id_token"]
        .as_str()
        .ok_or_else(|| {
            ProtocolError::Unexpected(mail_texts::proto_provider_names_no_account().to_owned())
        })
        .and_then(|id_token| read_person(id_token, &provider.id))?;
    let mut finished = token_response(&response)?;
    finished.person = Some(person);
    Ok(finished)
}

/// Fetches a new access token. `LoginRejected` means here: access has been
/// revoked or has expired, and only the user can renew it in the browser.
/// Everything else (network, a hiccup at the provider) is temporary or an
/// error in the registration.
pub async fn refresh(provider: &ProviderConfig, refresh_token: &str) -> Result<TokenResponse> {
    let response = fetch_token(
        provider,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ],
    )
    .await?;
    token_response(&response)
}

async fn fetch_token(
    provider: &ProviderConfig,
    fields: &[(&str, &str)],
) -> Result<serde_json::Value> {
    crate::tls::ensure_crypto_provider();
    let unreachable_error = |error: reqwest::Error| {
        #[cfg(feature = "test-support")]
        if let Some(refused) = crate::test_net::refusal(&error) {
            return ProtocolError::Unreachable(refused.to_string());
        }
        // `without_url`: the URL carries no token here, but it does not help
        // the reader of the message either.
        ProtocolError::Unreachable(mail_texts::proto_login_service(error.without_url()))
    };
    let client = crate::tls::http_client(
        crate::tls::Trust::Platform,
        reqwest::Client::builder()
            .timeout(TOKEN_TIMEOUT)
            // A token endpoint does not redirect. If it did, the refresh
            // token would go to an address nobody has checked.
            .redirect(reqwest::redirect::Policy::none()),
    )
    .map_err(|reason| ProtocolError::Unreachable(mail_texts::proto_login_service(reason)))?;

    let mut form = reqwest::Url::parse("http://formular.invalid")
        .map_err(|error| ProtocolError::Unexpected(error.to_string()))?;
    {
        let mut pairs = form.query_pairs_mut();
        pairs.append_pair("client_id", &provider.id);
        if let Some(secret) = &provider.secret {
            pairs.append_pair("client_secret", secret);
        }
        pairs.extend_pairs(fields);
    }

    let response = client
        .post(&provider.token_endpoint)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .body(form.query().unwrap_or_default().to_owned())
        .send()
        .await
        .map_err(unreachable_error)?;
    let status = response.status();
    let body_bytes = response.bytes().await.map_err(unreachable_error)?;
    let json: Option<serde_json::Value> = serde_json::from_slice(&body_bytes).ok();

    if status.is_success() {
        return json.ok_or_else(|| {
            ProtocolError::Unexpected(mail_texts::proto_login_service_not_json().to_owned())
        });
    }
    Err(token_error(status.as_u16(), json.as_ref()))
}

fn token_error(status: u16, json: Option<&serde_json::Value>) -> ProtocolError {
    let kind = json.and_then(|json| json["error"].as_str()).unwrap_or("");
    let reason = json
        .and_then(|json| json["error_description"].as_str())
        // Microsoft appends trace ids and timestamps on lines of their own.
        .and_then(|text| text.lines().next())
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| match kind {
            "" => format!("Status {status}"),
            kind => kind.to_owned(),
        });
    match kind {
        // Revoked, expired, password changed — or the provider wants to see
        // the human again (second factor, new consent).
        "invalid_grant" | "interaction_required" | "consent_required" | "login_required" => {
            ProtocolError::LoginRejected(reason)
        }
        "temporarily_unavailable" | "server_error" => {
            ProtocolError::Unreachable(mail_texts::proto_login_service(reason))
        }
        _ if status >= 500 || status == 429 || status == 408 => {
            ProtocolError::Unreachable(mail_texts::proto_login_service(reason))
        }
        _ => ProtocolError::Unexpected(mail_texts::proto_login_service(reason)),
    }
}

fn token_response(json: &serde_json::Value) -> Result<TokenResponse> {
    let text = |field: &str| {
        json[field]
            .as_str()
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    Ok(TokenResponse {
        access_token: text("access_token").ok_or_else(|| {
            ProtocolError::Unexpected(mail_texts::proto_login_service_no_token().to_owned())
        })?,
        refresh_token: text("refresh_token"),
        // One hour is usual at both providers when the value is missing.
        expires_in: Duration::from_secs(json["expires_in"].as_u64().unwrap_or(3600)),
        person: None,
    })
}

/// Reads the middle part of the `id_token`.
///
/// The signature is NOT checked, and that is allowed: the token comes
/// straight from the token endpoint over TLS (OpenID Connect Core §3.1.3.7,
/// item 6). Whoever ever accepts it from other hands must check it.
fn read_person(id_token: &str, id: &str) -> Result<Person> {
    let unreadable =
        || ProtocolError::Unexpected(mail_texts::proto_account_details_unreadable().to_owned());
    let payload = id_token.split('.').nth(1).ok_or_else(unreadable)?;
    let raw = URL_SAFE_NO_PAD
        .decode(payload)
        .or_else(|_| URL_SAFE.decode(payload))
        .map_err(|_| unreadable())?;
    let details: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| unreadable())?;

    let for_us = match &details["aud"] {
        serde_json::Value::Array(all) => all.iter().any(|entry| entry == id),
        single => single == id,
    };
    if !for_us {
        return Err(ProtocolError::Unexpected(
            mail_texts::proto_login_for_other_program().to_owned(),
        ));
    }

    let with_at = |field: &str| {
        details[field]
            .as_str()
            .filter(|value| value.contains('@'))
            .map(str::to_owned)
    };
    // `preferred_username` is the login name at Microsoft; it can also be a
    // phone number, and that is no use here.
    let name = with_at("preferred_username");
    let address = with_at("email").or_else(|| name.clone()).ok_or_else(|| {
        ProtocolError::Unexpected(mail_texts::proto_provider_names_no_address().to_owned())
    })?;
    Ok(Person {
        username: name.unwrap_or_else(|| address.clone()),
        address,
        tenant: details["tid"].as_str().map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider() -> ProviderConfig {
        ProviderConfig {
            id: "kennung-1".into(),
            secret: None,
            authorization_endpoint: "https://anbieter.example/anmelden".into(),
            token_endpoint: "https://anbieter.example/token".into(),
            scopes: "post openid".into(),
            required_scope: None,
            extra_params: vec![("prompt".into(), "consent".into())],
        }
    }

    fn id_token(details: serde_json::Value) -> String {
        format!("e30.{}.x", URL_SAFE_NO_PAD.encode(details.to_string()))
    }

    #[test]
    fn the_challenge_is_s256_of_the_verifier() {
        // The example from RFC 7636, appendix B — not computed by ourselves.
        let pkce = Pkce::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert_eq!(
            pkce.challenge(),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn every_verifier_is_new_and_long_enough() {
        let (a, b) = (
            Pkce::new().expect("randomness"),
            Pkce::new().expect("randomness"),
        );
        assert_ne!(a.verifier(), b.verifier());
        // RFC 7636: 43 to 128 characters.
        assert_eq!(a.verifier().len(), 43);
    }

    #[test]
    fn the_authorization_url_is_complete() {
        let pkce = Pkce::from_verifier("v");
        let url = authorization_url(
            &provider(),
            "http://127.0.0.1:4711",
            "zustand",
            &pkce,
            Some("ich+post@example.com"),
        )
        .expect("URL");
        let url = reqwest::Url::parse(&url).expect("valid");
        let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        let expected = [
            ("response_type", "code".to_owned()),
            ("client_id", "kennung-1".to_owned()),
            ("redirect_uri", "http://127.0.0.1:4711".to_owned()),
            ("scope", "post openid".to_owned()),
            ("state", "zustand".to_owned()),
            ("code_challenge", pkce.challenge()),
            ("code_challenge_method", "S256".to_owned()),
            ("prompt", "consent".to_owned()),
            ("login_hint", "ich+post@example.com".to_owned()),
        ]
        .map(|(name, value)| (name.to_owned(), value));
        assert_eq!(pairs, expected);
    }

    #[test]
    fn the_callback_is_parsed() {
        let read_from = |question: &str| parse_callback(&format!("http://127.0.0.1:1/{question}"));
        assert_eq!(
            read_from("?code=4%2F0A&state=s"),
            Some(Callback {
                state: "s".into(),
                response: AuthorizationResponse::Code("4/0A".into())
            })
        );
        assert_eq!(
            read_from("?error=access_denied&state=s").map(|r| r.response),
            Some(AuthorizationResponse::Cancelled)
        );
        assert_eq!(
            read_from("?error=invalid_scope&error_description=Nein&state=s").map(|r| r.response),
            Some(AuthorizationResponse::Error("Nein".into()))
        );
        assert_eq!(read_from("favicon.ico"), None);
        assert_eq!(read_from("?code=ohne-state"), None);
    }

    #[test]
    fn the_person_comes_from_the_id_token() {
        let google = id_token(serde_json::json!({"aud": "kennung-1", "email": "a@example.com"}));
        assert_eq!(
            read_person(&google, "kennung-1").expect("readable"),
            Person {
                address: "a@example.com".into(),
                username: "a@example.com".into(),
                tenant: None
            }
        );
        let company = id_token(serde_json::json!({
            "aud": "kennung-1", "email": "vorname.name@firma.example",
            "preferred_username": "vn@tenant.example", "tid": "t-1"
        }));
        let person = read_person(&company, "kennung-1").expect("readable");
        assert_eq!(person.address, "vorname.name@firma.example");
        assert_eq!(person.username, "vn@tenant.example");
        assert_eq!(person.tenant.as_deref(), Some("t-1"));
        // A phone number as login name does not count.
        let phone = id_token(serde_json::json!({
            "aud": "kennung-1", "email": "a@example.net", "preferred_username": "+49170"
        }));
        assert_eq!(
            read_person(&phone, "kennung-1").expect("readable").username,
            "a@example.net"
        );
    }

    #[test]
    fn an_id_token_for_another_program_is_rejected() {
        let foreign = id_token(serde_json::json!({"aud": "andere", "email": "a@example.com"}));
        assert!(read_person(&foreign, "kennung-1").is_err());
    }

    #[test]
    fn only_a_revocation_means_log_in_again() {
        let error =
            |status, kind: &str| token_error(status, Some(&serde_json::json!({ "error": kind })));
        assert!(matches!(
            error(400, "invalid_grant"),
            ProtocolError::LoginRejected(_)
        ));
        assert!(matches!(
            error(400, "interaction_required"),
            ProtocolError::LoginRejected(_)
        ));
        // A wrong registration is not fixed by the user logging in.
        assert!(matches!(
            error(401, "invalid_client"),
            ProtocolError::Unexpected(_)
        ));
        assert!(matches!(
            token_error(503, None),
            ProtocolError::Unreachable(_)
        ));
        assert!(matches!(
            error(429, "rate_limited"),
            ProtocolError::Unreachable(_)
        ));
    }
}
