//! Anmeldung im Browser: OAuth 2.0 Authorization Code mit PKCE (RFC 6749,
//! RFC 7636, RFC 8252).
//!
//! Hier steht das Protokoll und sonst nichts: die Anmelde-Adresse bauen, die
//! Rückkehr-Adresse lesen, den Code gegen Token tauschen, ein abgelaufenes
//! Token erneuern. Wer die Anbieter sind, wo die Token liegen und wer den
//! Browser öffnet, weiss dieses Modul nicht.
//!
//! **Von Hand statt über die `oauth2`-Kiste**, aus demselben Grund wie bei
//! JMAP: Es sind zwei POST-Anfragen und ein Hash, und `reqwest` ist schon da.
//!
//! **Kein Token in einer Fehlermeldung.** Aus den Antworten des Anbieters
//! gehen nur `error` und `error_description` nach oben, nie der Körper.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use ring::rand::SecureRandom;

use crate::{ProtocolError, Result};

/// Wie ein Anbieter angesprochen wird.
#[derive(Debug, Clone)]
pub struct ProviderConfig {
    /// Die Client-ID aus der Registrierung.
    pub id: String,
    /// Nur Google vergibt auch für Desktop-Apps ein „Secret" und verlangt es
    /// beim Tausch. Es steckt in jedem ausgelieferten Programm und ist laut
    /// Google ausdrücklich kein Geheimnis; die Sicherheit kommt von PKCE.
    pub secret: Option<String>,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    /// Mit Leerzeichen getrennt, wie sie in die Adresse gehören.
    pub scopes: String,
    /// Der Bereich, ohne den die Anmeldung nutzlos ist. Google lässt den
    /// Nutzer einzelne Haken wegnehmen — dann kommt ein gültiges Token, mit
    /// dem sich nichts lesen lässt.
    pub required_scope: Option<String>,
    /// Was der Anbieter zusätzlich in der Anmelde-Adresse braucht.
    pub extra_params: Vec<(String, String)>,
}

/// Der Beweis, dass Anfang und Ende der Anmeldung vom selben Programm kommen.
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

    /// `BASE64URL(SHA256(verifizierer))` ohne Auffüllung (RFC 7636 §4.2).
    pub fn challenge(&self) -> String {
        let hash = ring::digest::digest(&ring::digest::SHA256, self.verifier.as_bytes());
        URL_SAFE_NO_PAD.encode(hash)
    }
}

/// 32 zufällige Bytes als 43 Zeichen — für den Verifizierer und für `state`.
pub fn random_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| ProtocolError::Unexpected("das System liefert keinen Zufall".to_owned()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Die Adresse, die der Browser öffnet. `adresse_vorschlag` belegt beim
/// erneuten Anmelden das Konto vor.
pub fn authorization_url(
    provider: &ProviderConfig,
    redirect_uri: &str,
    state: &str,
    pkce: &Pkce,
    login_hint: Option<&str>,
) -> Result<String> {
    let mut url = reqwest::Url::parse(&provider.authorization_endpoint)
        .map_err(|error| ProtocolError::Unexpected(format!("Anmelde-Adresse: {error}")))?;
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

/// Womit der Browser zurückkommt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callback {
    pub state: String,
    pub response: AuthorizationResponse,
}

#[derive(Clone, PartialEq, Eq)]
pub enum AuthorizationResponse {
    Code(String),
    /// Der Nutzer hat auf „Abbrechen" oder „Ablehnen" gedrückt.
    Cancelled,
    Error(String),
}

/// Von Hand, damit der Code nicht über `{:?}` ins Protokoll gerät.
impl std::fmt::Debug for AuthorizationResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(_) => f.write_str("Code(…)"),
            Self::Cancelled => f.write_str("Abgebrochen"),
            Self::Error(reason) => write!(f, "Fehler({reason:?})"),
        }
    }
}

/// Liest `?code=…&state=…` oder `?error=…&state=…`. `None`, wenn die Adresse
/// keins von beidem ist — etwa die Frage des Browsers nach einem Symbol.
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

/// Was der Token-Endpunkt geliefert hat. Ohne `Debug`: Es stehen Token darin.
pub struct TokenResponse {
    pub access_token: String,
    /// Fehlt bei einer Erneuerung oft — dann gilt das bisherige weiter.
    pub refresh_token: Option<String>,
    pub expires_in: Duration,
    /// Nur bei der ersten Anmeldung.
    pub person: Option<Person>,
}

/// Wer sich angemeldet hat, aus dem `id_token`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub address: String,
    /// Der Anmeldename fürs Postfach. Bei Microsoft 365 kann er (UPN) von der
    /// Adresse abweichen, und anmelden muss man sich mit ihm.
    pub username: String,
    /// Der Mandant bei Microsoft (`tid`).
    pub tenant: Option<String>,
}

/// So lange darf der Token-Endpunkt brauchen. Auf ihn wartet jede Anmeldung
/// des Kontos, also lieber ein Fehler als ein stehender Abgleich.
const TOKEN_TIMEOUT: Duration = Duration::from_secs(30);

/// Tauscht den Code aus der Rückkehr gegen Token. `umleitung` muss dieselbe
/// Zeichenkette sein wie in der Anmelde-Adresse.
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

    // Fehlt `scope`, gilt laut RFC 6749 §5.1, was angefragt wurde.
    if let (Some(required), Some(granted)) = (&provider.required_scope, response["scope"].as_str())
        && !granted.split(' ').any(|scope| scope == required)
    {
        return Err(ProtocolError::LoginRejected(
            "Der Zugriff auf die E-Mails wurde nicht erlaubt. Bitte noch einmal anmelden und \
             den Haken für E-Mails setzen."
                .to_owned(),
        ));
    }

    let person = response["id_token"]
        .as_str()
        .ok_or_else(|| ProtocolError::Unexpected("der Anbieter nennt kein Konto".to_owned()))
        .and_then(|id_token| read_person(id_token, &provider.id))?;
    let mut finished = token_response(&response)?;
    finished.person = Some(person);
    Ok(finished)
}

/// Holt ein neues Zugriffstoken. `AnmeldungAbgelehnt` heisst hier: Der
/// Zugriff ist widerrufen oder verfallen, und nur der Nutzer kann ihn im
/// Browser erneuern. Alles andere (Netz, Schluckauf des Anbieters) ist
/// vorübergehend oder ein Fehler der Registrierung.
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
        // `without_url`: Die Adresse trägt hier kein Token, aber sie hilft
        // dem Leser der Meldung auch nicht.
        ProtocolError::Unreachable(format!("Anmeldedienst: {}", error.without_url()))
    };
    let client = crate::tls::http_client(
        crate::tls::Trust::Platform,
        reqwest::Client::builder()
            .timeout(TOKEN_TIMEOUT)
            // Ein Token-Endpunkt leitet nicht weiter. Täte er es, ginge das
            // Refresh-Token an eine Adresse, die niemand geprüft hat.
            .redirect(reqwest::redirect::Policy::none()),
    )
    .map_err(|reason| ProtocolError::Unreachable(format!("Anmeldedienst: {reason}")))?;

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
            ProtocolError::Unexpected("der Anmeldedienst antwortet nicht mit JSON".to_owned())
        });
    }
    Err(token_error(status.as_u16(), json.as_ref()))
}

fn token_error(status: u16, json: Option<&serde_json::Value>) -> ProtocolError {
    let kind = json.and_then(|json| json["error"].as_str()).unwrap_or("");
    let reason = json
        .and_then(|json| json["error_description"].as_str())
        // Microsoft hängt Spur-Nummern und Zeitstempel in eigenen Zeilen an.
        .and_then(|text| text.lines().next())
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| match kind {
            "" => format!("Status {status}"),
            kind => kind.to_owned(),
        });
    match kind {
        // Widerrufen, verfallen, Passwort geändert — oder der Anbieter will
        // den Menschen noch einmal sehen (zweiter Faktor, neue Zustimmung).
        "invalid_grant" | "interaction_required" | "consent_required" | "login_required" => {
            ProtocolError::LoginRejected(reason)
        }
        "temporarily_unavailable" | "server_error" => {
            ProtocolError::Unreachable(format!("Anmeldedienst: {reason}"))
        }
        _ if status >= 500 || status == 429 || status == 408 => {
            ProtocolError::Unreachable(format!("Anmeldedienst: {reason}"))
        }
        _ => ProtocolError::Unexpected(format!("Anmeldedienst: {reason}")),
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
            ProtocolError::Unexpected("der Anmeldedienst liefert kein Token".to_owned())
        })?,
        refresh_token: text("refresh_token"),
        // Eine Stunde ist bei beiden Anbietern üblich, wenn die Angabe fehlt.
        expires_in: Duration::from_secs(json["expires_in"].as_u64().unwrap_or(3600)),
        person: None,
    })
}

/// Liest den mittleren Teil des `id_token`.
///
/// Die Unterschrift wird NICHT geprüft, und das ist erlaubt: Das Token kommt
/// über TLS geradewegs vom Token-Endpunkt (OpenID Connect Core §3.1.3.7,
/// Punkt 6). Wer es je aus anderer Hand annimmt, muss sie prüfen.
fn read_person(id_token: &str, id: &str) -> Result<Person> {
    let unreadable = || ProtocolError::Unexpected("die Angaben zum Konto sind unlesbar".to_owned());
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
            "die Anmeldung gilt einem anderen Programm".to_owned(),
        ));
    }

    let with_at = |field: &str| {
        details[field]
            .as_str()
            .filter(|value| value.contains('@'))
            .map(str::to_owned)
    };
    // `preferred_username` ist bei Microsoft der Anmeldename; er kann auch
    // eine Telefonnummer sein, und die taugt hier für nichts.
    let name = with_at("preferred_username");
    let address = with_at("email").or_else(|| name.clone()).ok_or_else(|| {
        ProtocolError::Unexpected("der Anbieter nennt keine E-Mail-Adresse".to_owned())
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
        // Das Beispiel aus RFC 7636, Anhang B — nicht selbst ausgerechnet.
        let pkce = Pkce::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert_eq!(
            pkce.challenge(),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn every_verifier_is_new_and_long_enough() {
        let (a, b) = (Pkce::new().expect("Zufall"), Pkce::new().expect("Zufall"));
        assert_ne!(a.verifier(), b.verifier());
        // RFC 7636: 43 bis 128 Zeichen.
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
            Some("ich+post@example.de"),
        )
        .expect("Adresse");
        let url = reqwest::Url::parse(&url).expect("gültig");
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
            ("login_hint", "ich+post@example.de".to_owned()),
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
        let google = id_token(serde_json::json!({"aud": "kennung-1", "email": "a@gmail.com"}));
        assert_eq!(
            read_person(&google, "kennung-1").expect("lesbar"),
            Person {
                address: "a@gmail.com".into(),
                username: "a@gmail.com".into(),
                tenant: None
            }
        );
        let company = id_token(serde_json::json!({
            "aud": "kennung-1", "email": "vorname.name@firma.de",
            "preferred_username": "vn@firma.onmicrosoft.com", "tid": "t-1"
        }));
        let person = read_person(&company, "kennung-1").expect("lesbar");
        assert_eq!(person.address, "vorname.name@firma.de");
        assert_eq!(person.username, "vn@firma.onmicrosoft.com");
        assert_eq!(person.tenant.as_deref(), Some("t-1"));
        // Eine Telefonnummer als Anmeldename zählt nicht.
        let phone = id_token(serde_json::json!({
            "aud": "kennung-1", "email": "a@outlook.com", "preferred_username": "+49170"
        }));
        assert_eq!(
            read_person(&phone, "kennung-1").expect("lesbar").username,
            "a@outlook.com"
        );
    }

    #[test]
    fn an_id_token_for_another_program_is_rejected() {
        let foreign = id_token(serde_json::json!({"aud": "andere", "email": "a@gmail.com"}));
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
        // Eine falsche Registrierung behebt der Nutzer nicht durch Anmelden.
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
