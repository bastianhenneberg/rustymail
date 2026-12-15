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

use crate::{Ergebnis, Protokollfehler};

/// Wie ein Anbieter angesprochen wird.
#[derive(Debug, Clone)]
pub struct Anbieterdaten {
    /// Die Client-ID aus der Registrierung.
    pub kennung: String,
    /// Nur Google vergibt auch für Desktop-Apps ein „Secret" und verlangt es
    /// beim Tausch. Es steckt in jedem ausgelieferten Programm und ist laut
    /// Google ausdrücklich kein Geheimnis; die Sicherheit kommt von PKCE.
    pub geheimnis: Option<String>,
    pub anmelde_adresse: String,
    pub token_adresse: String,
    /// Mit Leerzeichen getrennt, wie sie in die Adresse gehören.
    pub bereiche: String,
    /// Der Bereich, ohne den die Anmeldung nutzlos ist. Google lässt den
    /// Nutzer einzelne Haken wegnehmen — dann kommt ein gültiges Token, mit
    /// dem sich nichts lesen lässt.
    pub pflichtbereich: Option<String>,
    /// Was der Anbieter zusätzlich in der Anmelde-Adresse braucht.
    pub zusatz: Vec<(String, String)>,
}

/// Der Beweis, dass Anfang und Ende der Anmeldung vom selben Programm kommen.
pub struct Pkce {
    verifizierer: String,
}

impl Pkce {
    pub fn neu() -> Ergebnis<Self> {
        Ok(Self {
            verifizierer: zufall()?,
        })
    }

    pub fn aus_verifizierer(verifizierer: impl Into<String>) -> Self {
        Self {
            verifizierer: verifizierer.into(),
        }
    }

    pub fn verifizierer(&self) -> &str {
        &self.verifizierer
    }

    /// `BASE64URL(SHA256(verifizierer))` ohne Auffüllung (RFC 7636 §4.2).
    pub fn herausforderung(&self) -> String {
        let hash = ring::digest::digest(&ring::digest::SHA256, self.verifizierer.as_bytes());
        URL_SAFE_NO_PAD.encode(hash)
    }
}

/// 32 zufällige Bytes als 43 Zeichen — für den Verifizierer und für `state`.
pub fn zufall() -> Ergebnis<String> {
    let mut bytes = [0u8; 32];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Protokollfehler::Unerwartet("das System liefert keinen Zufall".to_owned()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Die Adresse, die der Browser öffnet. `adresse_vorschlag` belegt beim
/// erneuten Anmelden das Konto vor.
pub fn anmelde_url(
    anbieter: &Anbieterdaten,
    umleitung: &str,
    state: &str,
    pkce: &Pkce,
    adresse_vorschlag: Option<&str>,
) -> Ergebnis<String> {
    let mut url = reqwest::Url::parse(&anbieter.anmelde_adresse)
        .map_err(|fehler| Protokollfehler::Unerwartet(format!("Anmelde-Adresse: {fehler}")))?;
    {
        let mut paare = url.query_pairs_mut();
        paare
            .append_pair("response_type", "code")
            .append_pair("client_id", &anbieter.kennung)
            .append_pair("redirect_uri", umleitung)
            .append_pair("scope", &anbieter.bereiche)
            .append_pair("state", state)
            .append_pair("code_challenge", &pkce.herausforderung())
            .append_pair("code_challenge_method", "S256");
        for (name, wert) in &anbieter.zusatz {
            paare.append_pair(name, wert);
        }
        if let Some(adresse) = adresse_vorschlag {
            paare.append_pair("login_hint", adresse);
        }
    }
    Ok(url.into())
}

/// Womit der Browser zurückkommt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rueckkehr {
    pub state: String,
    pub antwort: Antwort,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Antwort {
    Code(String),
    /// Der Nutzer hat auf „Abbrechen" oder „Ablehnen" gedrückt.
    Abgebrochen,
    Fehler(String),
}

/// Von Hand, damit der Code nicht über `{:?}` ins Protokoll gerät.
impl std::fmt::Debug for Antwort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(_) => f.write_str("Code(…)"),
            Self::Abgebrochen => f.write_str("Abgebrochen"),
            Self::Fehler(grund) => write!(f, "Fehler({grund:?})"),
        }
    }
}

/// Liest `?code=…&state=…` oder `?error=…&state=…`. `None`, wenn die Adresse
/// keins von beidem ist — etwa die Frage des Browsers nach einem Symbol.
pub fn rueckkehr_lesen(adresse: &str) -> Option<Rueckkehr> {
    let url = reqwest::Url::parse(adresse).ok()?;
    let wert = |name: &str| {
        url.query_pairs()
            .find(|(schluessel, _)| schluessel == name)
            .map(|(_, wert)| wert.into_owned())
    };
    let state = wert("state")?;
    let antwort = match (wert("error"), wert("code")) {
        (Some(fehler), _) if fehler == "access_denied" => Antwort::Abgebrochen,
        (Some(fehler), _) => Antwort::Fehler(wert("error_description").unwrap_or(fehler)),
        (None, Some(code)) => Antwort::Code(code),
        (None, None) => return None,
    };
    Some(Rueckkehr { state, antwort })
}

/// Was der Token-Endpunkt geliefert hat. Ohne `Debug`: Es stehen Token darin.
pub struct Tokenantwort {
    pub zugriff: String,
    /// Fehlt bei einer Erneuerung oft — dann gilt das bisherige weiter.
    pub erneuerung: Option<String>,
    pub gilt: Duration,
    /// Nur bei der ersten Anmeldung.
    pub person: Option<Person>,
}

/// Wer sich angemeldet hat, aus dem `id_token`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub adresse: String,
    /// Der Anmeldename fürs Postfach. Bei Microsoft 365 kann er (UPN) von der
    /// Adresse abweichen, und anmelden muss man sich mit ihm.
    pub benutzer: String,
    /// Der Mandant bei Microsoft (`tid`).
    pub mandant: Option<String>,
}

/// So lange darf der Token-Endpunkt brauchen. Auf ihn wartet jede Anmeldung
/// des Kontos, also lieber ein Fehler als ein stehender Abgleich.
const FRIST: Duration = Duration::from_secs(30);

/// Tauscht den Code aus der Rückkehr gegen Token. `umleitung` muss dieselbe
/// Zeichenkette sein wie in der Anmelde-Adresse.
pub async fn code_tauschen(
    anbieter: &Anbieterdaten,
    code: &str,
    umleitung: &str,
    pkce: &Pkce,
) -> Ergebnis<Tokenantwort> {
    let antwort = token_holen(
        anbieter,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", umleitung),
            ("code_verifier", pkce.verifizierer()),
        ],
    )
    .await?;

    // Fehlt `scope`, gilt laut RFC 6749 §5.1, was angefragt wurde.
    if let (Some(pflicht), Some(erteilt)) = (&anbieter.pflichtbereich, antwort["scope"].as_str())
        && !erteilt.split(' ').any(|bereich| bereich == pflicht)
    {
        return Err(Protokollfehler::AnmeldungAbgelehnt(
            "Der Zugriff auf die E-Mails wurde nicht erlaubt. Bitte noch einmal anmelden und \
             den Haken für E-Mails setzen."
                .to_owned(),
        ));
    }

    let person = antwort["id_token"]
        .as_str()
        .ok_or_else(|| Protokollfehler::Unerwartet("der Anbieter nennt kein Konto".to_owned()))
        .and_then(|id_token| person_lesen(id_token, &anbieter.kennung))?;
    let mut fertig = tokenantwort(&antwort)?;
    fertig.person = Some(person);
    Ok(fertig)
}

/// Holt ein neues Zugriffstoken. `AnmeldungAbgelehnt` heisst hier: Der
/// Zugriff ist widerrufen oder verfallen, und nur der Nutzer kann ihn im
/// Browser erneuern. Alles andere (Netz, Schluckauf des Anbieters) ist
/// vorübergehend oder ein Fehler der Registrierung.
pub async fn erneuern(anbieter: &Anbieterdaten, erneuerung: &str) -> Ergebnis<Tokenantwort> {
    let antwort = token_holen(
        anbieter,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", erneuerung),
        ],
    )
    .await?;
    tokenantwort(&antwort)
}

async fn token_holen(
    anbieter: &Anbieterdaten,
    felder: &[(&str, &str)],
) -> Ergebnis<serde_json::Value> {
    crate::tls::anbieter_sicherstellen();
    let nicht_erreichbar = |fehler: reqwest::Error| {
        // `without_url`: Die Adresse trägt hier kein Token, aber sie hilft
        // dem Leser der Meldung auch nicht.
        Protokollfehler::NichtErreichbar(format!("Anmeldedienst: {}", fehler.without_url()))
    };
    let klient = crate::tls::http_klient(
        crate::tls::Vertrauen::Plattform,
        reqwest::Client::builder()
            .timeout(FRIST)
            // Ein Token-Endpunkt leitet nicht weiter. Täte er es, ginge das
            // Refresh-Token an eine Adresse, die niemand geprüft hat.
            .redirect(reqwest::redirect::Policy::none()),
    )
    .map_err(|grund| Protokollfehler::NichtErreichbar(format!("Anmeldedienst: {grund}")))?;

    let mut formular = reqwest::Url::parse("http://formular.invalid")
        .map_err(|fehler| Protokollfehler::Unerwartet(fehler.to_string()))?;
    {
        let mut paare = formular.query_pairs_mut();
        paare.append_pair("client_id", &anbieter.kennung);
        if let Some(geheimnis) = &anbieter.geheimnis {
            paare.append_pair("client_secret", geheimnis);
        }
        paare.extend_pairs(felder);
    }

    let antwort = klient
        .post(&anbieter.token_adresse)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .body(formular.query().unwrap_or_default().to_owned())
        .send()
        .await
        .map_err(nicht_erreichbar)?;
    let status = antwort.status();
    let koerper = antwort.bytes().await.map_err(nicht_erreichbar)?;
    let json: Option<serde_json::Value> = serde_json::from_slice(&koerper).ok();

    if status.is_success() {
        return json.ok_or_else(|| {
            Protokollfehler::Unerwartet("der Anmeldedienst antwortet nicht mit JSON".to_owned())
        });
    }
    Err(token_fehler(status.as_u16(), json.as_ref()))
}

fn token_fehler(status: u16, json: Option<&serde_json::Value>) -> Protokollfehler {
    let art = json.and_then(|json| json["error"].as_str()).unwrap_or("");
    let grund = json
        .and_then(|json| json["error_description"].as_str())
        // Microsoft hängt Spur-Nummern und Zeitstempel in eigenen Zeilen an.
        .and_then(|text| text.lines().next())
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| match art {
            "" => format!("Status {status}"),
            art => art.to_owned(),
        });
    match art {
        // Widerrufen, verfallen, Passwort geändert — oder der Anbieter will
        // den Menschen noch einmal sehen (zweiter Faktor, neue Zustimmung).
        "invalid_grant" | "interaction_required" | "consent_required" | "login_required" => {
            Protokollfehler::AnmeldungAbgelehnt(grund)
        }
        "temporarily_unavailable" | "server_error" => {
            Protokollfehler::NichtErreichbar(format!("Anmeldedienst: {grund}"))
        }
        _ if status >= 500 || status == 429 || status == 408 => {
            Protokollfehler::NichtErreichbar(format!("Anmeldedienst: {grund}"))
        }
        _ => Protokollfehler::Unerwartet(format!("Anmeldedienst: {grund}")),
    }
}

fn tokenantwort(json: &serde_json::Value) -> Ergebnis<Tokenantwort> {
    let text = |feld: &str| {
        json[feld]
            .as_str()
            .filter(|wert| !wert.is_empty())
            .map(str::to_owned)
    };
    Ok(Tokenantwort {
        zugriff: text("access_token").ok_or_else(|| {
            Protokollfehler::Unerwartet("der Anmeldedienst liefert kein Token".to_owned())
        })?,
        erneuerung: text("refresh_token"),
        // Eine Stunde ist bei beiden Anbietern üblich, wenn die Angabe fehlt.
        gilt: Duration::from_secs(json["expires_in"].as_u64().unwrap_or(3600)),
        person: None,
    })
}

/// Liest den mittleren Teil des `id_token`.
///
/// Die Unterschrift wird NICHT geprüft, und das ist erlaubt: Das Token kommt
/// über TLS geradewegs vom Token-Endpunkt (OpenID Connect Core §3.1.3.7,
/// Punkt 6). Wer es je aus anderer Hand annimmt, muss sie prüfen.
fn person_lesen(id_token: &str, kennung: &str) -> Ergebnis<Person> {
    let unlesbar = || Protokollfehler::Unerwartet("die Angaben zum Konto sind unlesbar".to_owned());
    let mitte = id_token.split('.').nth(1).ok_or_else(unlesbar)?;
    let roh = URL_SAFE_NO_PAD
        .decode(mitte)
        .or_else(|_| URL_SAFE.decode(mitte))
        .map_err(|_| unlesbar())?;
    let angaben: serde_json::Value = serde_json::from_slice(&roh).map_err(|_| unlesbar())?;

    let fuer_uns = match &angaben["aud"] {
        serde_json::Value::Array(alle) => alle.iter().any(|eintrag| eintrag == kennung),
        einer => einer == kennung,
    };
    if !fuer_uns {
        return Err(Protokollfehler::Unerwartet(
            "die Anmeldung gilt einem anderen Programm".to_owned(),
        ));
    }

    let mit_at = |feld: &str| {
        angaben[feld]
            .as_str()
            .filter(|wert| wert.contains('@'))
            .map(str::to_owned)
    };
    // `preferred_username` ist bei Microsoft der Anmeldename; er kann auch
    // eine Telefonnummer sein, und die taugt hier für nichts.
    let name = mit_at("preferred_username");
    let adresse = mit_at("email").or_else(|| name.clone()).ok_or_else(|| {
        Protokollfehler::Unerwartet("der Anbieter nennt keine E-Mail-Adresse".to_owned())
    })?;
    Ok(Person {
        benutzer: name.unwrap_or_else(|| adresse.clone()),
        adresse,
        mandant: angaben["tid"].as_str().map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anbieter() -> Anbieterdaten {
        Anbieterdaten {
            kennung: "kennung-1".into(),
            geheimnis: None,
            anmelde_adresse: "https://anbieter.example/anmelden".into(),
            token_adresse: "https://anbieter.example/token".into(),
            bereiche: "post openid".into(),
            pflichtbereich: None,
            zusatz: vec![("prompt".into(), "consent".into())],
        }
    }

    fn id_token(angaben: serde_json::Value) -> String {
        format!("e30.{}.x", URL_SAFE_NO_PAD.encode(angaben.to_string()))
    }

    #[test]
    fn die_herausforderung_ist_s256_des_verifizierers() {
        // Das Beispiel aus RFC 7636, Anhang B — nicht selbst ausgerechnet.
        let pkce = Pkce::aus_verifizierer("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert_eq!(
            pkce.herausforderung(),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn jeder_verifizierer_ist_neu_und_lang_genug() {
        let (a, b) = (Pkce::neu().expect("Zufall"), Pkce::neu().expect("Zufall"));
        assert_ne!(a.verifizierer(), b.verifizierer());
        // RFC 7636: 43 bis 128 Zeichen.
        assert_eq!(a.verifizierer().len(), 43);
    }

    #[test]
    fn die_anmelde_adresse_ist_vollstaendig() {
        let pkce = Pkce::aus_verifizierer("v");
        let url = anmelde_url(
            &anbieter(),
            "http://127.0.0.1:4711",
            "zustand",
            &pkce,
            Some("ich+post@example.de"),
        )
        .expect("Adresse");
        let url = reqwest::Url::parse(&url).expect("gültig");
        let paare: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        let erwartet = [
            ("response_type", "code".to_owned()),
            ("client_id", "kennung-1".to_owned()),
            ("redirect_uri", "http://127.0.0.1:4711".to_owned()),
            ("scope", "post openid".to_owned()),
            ("state", "zustand".to_owned()),
            ("code_challenge", pkce.herausforderung()),
            ("code_challenge_method", "S256".to_owned()),
            ("prompt", "consent".to_owned()),
            ("login_hint", "ich+post@example.de".to_owned()),
        ]
        .map(|(name, wert)| (name.to_owned(), wert));
        assert_eq!(paare, erwartet);
    }

    #[test]
    fn die_rueckkehr_wird_gelesen() {
        let lies = |frage: &str| rueckkehr_lesen(&format!("http://127.0.0.1:1/{frage}"));
        assert_eq!(
            lies("?code=4%2F0A&state=s"),
            Some(Rueckkehr {
                state: "s".into(),
                antwort: Antwort::Code("4/0A".into())
            })
        );
        assert_eq!(
            lies("?error=access_denied&state=s").map(|r| r.antwort),
            Some(Antwort::Abgebrochen)
        );
        assert_eq!(
            lies("?error=invalid_scope&error_description=Nein&state=s").map(|r| r.antwort),
            Some(Antwort::Fehler("Nein".into()))
        );
        assert_eq!(lies("favicon.ico"), None);
        assert_eq!(lies("?code=ohne-state"), None);
    }

    #[test]
    fn die_person_kommt_aus_dem_id_token() {
        let google = id_token(serde_json::json!({"aud": "kennung-1", "email": "a@gmail.com"}));
        assert_eq!(
            person_lesen(&google, "kennung-1").expect("lesbar"),
            Person {
                adresse: "a@gmail.com".into(),
                benutzer: "a@gmail.com".into(),
                mandant: None
            }
        );
        let firma = id_token(serde_json::json!({
            "aud": "kennung-1", "email": "vorname.name@firma.de",
            "preferred_username": "vn@firma.onmicrosoft.com", "tid": "t-1"
        }));
        let person = person_lesen(&firma, "kennung-1").expect("lesbar");
        assert_eq!(person.adresse, "vorname.name@firma.de");
        assert_eq!(person.benutzer, "vn@firma.onmicrosoft.com");
        assert_eq!(person.mandant.as_deref(), Some("t-1"));
        // Eine Telefonnummer als Anmeldename zählt nicht.
        let telefon = id_token(serde_json::json!({
            "aud": "kennung-1", "email": "a@outlook.com", "preferred_username": "+49170"
        }));
        assert_eq!(
            person_lesen(&telefon, "kennung-1")
                .expect("lesbar")
                .benutzer,
            "a@outlook.com"
        );
    }

    #[test]
    fn ein_id_token_fuer_ein_anderes_programm_wird_abgelehnt() {
        let fremd = id_token(serde_json::json!({"aud": "andere", "email": "a@gmail.com"}));
        assert!(person_lesen(&fremd, "kennung-1").is_err());
    }

    #[test]
    fn nur_ein_widerruf_heisst_neu_anmelden() {
        let fehler =
            |status, art: &str| token_fehler(status, Some(&serde_json::json!({ "error": art })));
        assert!(matches!(
            fehler(400, "invalid_grant"),
            Protokollfehler::AnmeldungAbgelehnt(_)
        ));
        assert!(matches!(
            fehler(400, "interaction_required"),
            Protokollfehler::AnmeldungAbgelehnt(_)
        ));
        // Eine falsche Registrierung behebt der Nutzer nicht durch Anmelden.
        assert!(matches!(
            fehler(401, "invalid_client"),
            Protokollfehler::Unerwartet(_)
        ));
        assert!(matches!(
            token_fehler(503, None),
            Protokollfehler::NichtErreichbar(_)
        ));
        assert!(matches!(
            fehler(429, "rate_limited"),
            Protokollfehler::NichtErreichbar(_)
        ));
    }
}
