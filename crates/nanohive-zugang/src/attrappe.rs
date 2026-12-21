//! nanohive, gespielt: ein kleiner HTTP-Server auf einem Unix-Socket oder auf
//! `127.0.0.1`. Er prüft jede Anfrage und jede eigene Antwort gegen den
//! Vertrag, entscheidet wie das echte und stört, wo der Test es verlangt.
//!
//! Alle Vorschläge darin sind erfunden.

use std::collections::{BTreeMap, HashMap, VecDeque};
#[cfg(unix)]
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::Ort;
use crate::vertrag::{Vertrag, mit_fremdem};

/// Der einzige Schlüssel, den die Attrappe kennt.
pub const SCHLUESSEL: &str = "nh_nur-ein-test";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stoerung {
    /// Antwortet so, ohne etwas zu tun.
    Status(u16),
    /// Tut es und legt ohne Antwort auf.
    AbbruchNachher,
    /// Antwortet mit etwas, das kein JSON ist.
    Unsinn,
}

#[derive(Default)]
struct Zustand {
    vorschlaege: Vec<Value>,
    ohne_antwort: Vec<Value>,
    rechte: Vec<String>,
    /// Jede Anfrage als `GET /pfad`, in der Reihenfolge.
    anfragen: Vec<String>,
    entscheidungen: Vec<Value>,
    stoerungen: VecDeque<(String, Stoerung)>,
    verstoesse: Vec<String>,
}

pub struct Attrappe {
    pub ort: Ort,
    zustand: Arc<Mutex<Zustand>>,
    laeuft: tokio::task::JoinHandle<()>,
}

enum Lauscher {
    #[cfg(unix)]
    Socket(tokio::net::UnixListener),
    Tcp(tokio::net::TcpListener),
}

/// Ein Vorschlag mit diesem Text, wie der Mail-Kanal ihn liefert.
pub fn vorschlag(konto: &str, text: &str) -> Value {
    json!({
        "channel": "mail", "account": konto, "message": "9f2c",
        "about": {
            "reply_to": "erika@example.org",
            "from": "Erika Muster <erika@example.org>",
            "subject": "Angebot",
        },
        "action": "draft",
        "description": "Legt einen Entwurf ins Postfach.",
        "effect": "inward",
        "fields": [{ "name": "text", "label": "Text", "value": text }],
    })
}

impl Attrappe {
    #[cfg(unix)]
    pub async fn auf_socket(pfad: &Path) -> Self {
        let lauscher = tokio::net::UnixListener::bind(pfad).expect("Socket");
        Self::starten(Ort::Socket(pfad.to_owned()), Lauscher::Socket(lauscher))
    }

    pub async fn auf_tcp() -> Self {
        let lauscher = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("Port");
        let port = lauscher.local_addr().expect("Port").port();
        Self::starten(Ort::Lokal(port), Lauscher::Tcp(lauscher))
    }

    /// Auf genau diesem Port. `None`, wenn dort schon jemand lauscht.
    pub async fn auf_port(port: u16) -> Option<Self> {
        let lauscher = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .ok()?;
        Some(Self::starten(Ort::Lokal(port), Lauscher::Tcp(lauscher)))
    }

    fn starten(ort: Ort, lauscher: Lauscher) -> Self {
        let zustand = Arc::new(Mutex::new(Zustand {
            rechte: vec!["read".into(), "refuse".into()],
            ..Zustand::default()
        }));
        let (vertrag, innen) = (Arc::new(Vertrag::laden()), zustand.clone());
        let laeuft = tokio::spawn(async move {
            loop {
                let (vertrag, innen) = (vertrag.clone(), innen.clone());
                match &lauscher {
                    #[cfg(unix)]
                    Lauscher::Socket(l) => {
                        let (leitung, _) = l.accept().await.expect("Verbindung");
                        tokio::spawn(bedienen(leitung, vertrag, innen));
                    }
                    Lauscher::Tcp(l) => {
                        let (leitung, _) = l.accept().await.expect("Verbindung");
                        tokio::spawn(bedienen(leitung, vertrag, innen));
                    }
                }
            }
        });
        Self {
            ort,
            zustand,
            laeuft,
        }
    }

    fn zustand(&self) -> MutexGuard<'_, Zustand> {
        self.zustand.lock().unwrap()
    }

    /// Nimmt einen Vorschlag auf (nur, was die Prüfsumme deckt) und gibt seine
    /// Id zurück.
    pub fn vorschlagen(&self, mut gedeckt: Value) -> String {
        let mut zustand = self.zustand();
        let id = format!("0191b2c3-0000-7000-8000-{:012x}", zustand.vorschlaege.len());
        let digest = pruefsumme(&gedeckt);
        for (name, wert) in [
            ("id", json!(id)),
            ("digest", json!(digest)),
            ("state", json!("waiting")),
            ("decided_by", Value::Null),
            ("reason", Value::Null),
            ("created_at", json!("2026-12-21T17:00:00Z")),
        ] {
            gedeckt[name] = wert;
        }
        zustand.vorschlaege.push(gedeckt);
        id
    }

    /// Setzt eine Angabe (JSON-Zeiger), ohne die Prüfsumme nachzuziehen.
    pub fn setzen(&self, id: &str, stelle: &str, wert: Value) {
        let mut zustand = self.zustand();
        let vorschlag = zustand.finden(id).expect("Vorschlag");
        *vorschlag.pointer_mut(stelle).expect("Stelle") = wert;
    }

    /// Der Agent ändert den Vorschlag: Angabe und Prüfsumme sind danach neu.
    pub fn aendern(&self, id: &str, stelle: &str, wert: Value) {
        self.setzen(id, stelle, wert);
        let mut zustand = self.zustand();
        let vorschlag = zustand.finden(id).expect("Vorschlag");
        vorschlag["digest"] = json!(pruefsumme(vorschlag));
    }

    pub fn blieb_liegen(&self, mail: Value) {
        self.zustand().ohne_antwort.push(mail);
    }

    pub fn rechte(&self, rechte: &[&str]) {
        self.zustand().rechte = rechte.iter().map(|&recht| recht.to_owned()).collect();
    }

    /// Stört die nächste Anfrage, deren Ziel so endet.
    pub fn stoeren(&self, ende: &str, stoerung: Stoerung) {
        self.zustand().stoerungen.push_back((ende.into(), stoerung));
    }

    pub fn stand(&self, id: &str) -> String {
        let mut zustand = self.zustand();
        let vorschlag = zustand.finden(id).expect("Vorschlag");
        vorschlag["state"].as_str().unwrap().to_owned()
    }

    /// Die Körper aller Entscheidungen, die ankamen.
    pub fn entscheidungen(&self) -> Vec<Value> {
        self.zustand().entscheidungen.clone()
    }

    pub fn anfragen(&self) -> Vec<String> {
        self.zustand().anfragen.clone()
    }

    /// nanohive ist weg: Verbindungen werden abgewiesen.
    pub async fn beenden(&mut self) {
        self.laeuft.abort();
        let _ = (&mut self.laeuft).await;
    }
}

impl Drop for Attrappe {
    fn drop(&mut self) {
        self.laeuft.abort();
        if !std::thread::panicking() {
            let zustand = self.zustand();
            assert!(zustand.verstoesse.is_empty(), "{:#?}", zustand.verstoesse);
        }
    }
}

/// Die Prüfsumme nach `spec/digest.md`, unabhängig vom Zugang gerechnet: hier
/// über sortierte Maps, dort von Hand. Beide treffen die Vektoren.
fn pruefsumme(vorschlag: &Value) -> String {
    const GEDECKT: [&str; 8] = [
        "channel",
        "account",
        "message",
        "about",
        "action",
        "description",
        "effect",
        "fields",
    ];
    let gedeckt: serde_json::Map<String, Value> = GEDECKT
        .iter()
        .map(|&name| (name.to_owned(), vorschlag[name].clone()))
        .collect();
    mail_proto::pruefsumme(sortiert(&Value::Object(gedeckt)).as_bytes())
}

fn sortiert(wert: &Value) -> String {
    match wert {
        Value::Object(felder) => {
            let felder: BTreeMap<&String, String> =
                felder.iter().map(|(name, w)| (name, sortiert(w))).collect();
            let felder: Vec<String> = felder
                .into_iter()
                .map(|(name, w)| format!("{}:{w}", json!(name)))
                .collect();
            format!("{{{}}}", felder.join(","))
        }
        Value::Array(liste) => {
            let liste: Vec<String> = liste.iter().map(sortiert).collect();
            format!("[{}]", liste.join(","))
        }
        andere => andere.to_string(),
    }
}

async fn bedienen<L: AsyncRead + AsyncWrite + Unpin>(
    mut leitung: L,
    vertrag: Arc<Vertrag>,
    zustand: Arc<Mutex<Zustand>>,
) {
    let Some(anfrage) = empfangen(&mut leitung).await else {
        return;
    };
    let Anfrage { methode, ziel, .. } = &anfrage;
    let (status, inhalt) = {
        let mut zustand = zustand.lock().unwrap();
        zustand.anfragen.push(format!("{methode} {ziel}"));
        let art = anfrage.kopf.get("content-type").map(String::as_str);
        let wert = vertrag
            .anfrage(methode, ziel, art, &anfrage.koerper)
            .unwrap_or_else(|verstoss| {
                let verstoss = format!("{methode} {ziel}: {verstoss}");
                zustand.verstoesse.push(verstoss);
                Value::Null
            });
        let stoerung = zustand
            .stoerungen
            .iter()
            .position(|(ende, _)| ziel.ends_with(ende.as_str()))
            .and_then(|stelle| zustand.stoerungen.remove(stelle))
            .map(|(_, stoerung)| stoerung);
        let erwartet = format!("Bearer {SCHLUESSEL}");
        let (status, mut antwort) = match stoerung {
            _ if anfrage.kopf.get("authorization") != Some(&erwartet) => problem(401, "no key"),
            Some(Stoerung::Status(status)) => problem(status, "it is broken"),
            _ => zustand.antworten(ziel, &wert),
        };
        if stoerung == Some(Stoerung::AbbruchNachher) {
            return;
        }
        if let Err(verstoss) = vertrag.antwort(methode, ziel, status, &antwort) {
            let verstoss = format!("Antwort auf {methode} {ziel}: {verstoss}");
            zustand.verstoesse.push(verstoss);
        }
        mit_fremdem(&mut antwort);
        if stoerung == Some(Stoerung::Unsinn) {
            (200, "<html>".to_owned())
        } else {
            (status, antwort.to_string())
        }
    };
    let kopf = format!(
        "HTTP/1.1 {status} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        inhalt.len()
    );
    let _ = leitung.write_all((kopf + &inhalt).as_bytes()).await;
}

struct Anfrage {
    methode: String,
    ziel: String,
    kopf: HashMap<String, String>,
    koerper: Vec<u8>,
}

async fn empfangen(leitung: &mut (impl AsyncRead + Unpin)) -> Option<Anfrage> {
    let mut bytes = Vec::new();
    let kopfende = loop {
        if let Some(ende) = bytes.windows(4).position(|stueck| stueck == b"\r\n\r\n") {
            break ende;
        }
        if leitung.read_buf(&mut bytes).await.ok()? == 0 {
            return None;
        }
    };
    let text = String::from_utf8(bytes[..kopfende].to_vec()).ok()?;
    let mut zeilen = text.split("\r\n");
    let mut erste = zeilen.next()?.split(' ');
    let (methode, ziel) = (erste.next()?.to_owned(), erste.next()?.to_owned());
    let kopf: HashMap<String, String> = zeilen
        .filter_map(|zeile| zeile.split_once(':'))
        .map(|(name, wert)| (name.to_lowercase(), wert.trim().to_owned()))
        .collect();
    let laenge: usize = kopf
        .get("content-length")
        .map_or(0, |laenge| laenge.parse().unwrap());
    let mut koerper = bytes.split_off(kopfende + 4);
    while koerper.len() < laenge {
        if leitung.read_buf(&mut koerper).await.ok()? == 0 {
            return None;
        }
    }
    Some(Anfrage {
        methode,
        ziel,
        kopf,
        koerper,
    })
}

fn problem(status: u16, grund: &str) -> (u16, Value) {
    let problem = json!({ "type": "about:blank", "title": "x", "status": status, "detail": grund });
    (status, problem)
}

impl Zustand {
    fn finden(&mut self, id: &str) -> Option<&mut Value> {
        self.vorschlaege.iter_mut().find(|eines| eines["id"] == id)
    }

    fn darf(&self, recht: &str) -> bool {
        self.rechte.iter().any(|eines| eines == recht)
    }

    fn antworten(&mut self, ziel: &str, wert: &Value) -> (u16, Value) {
        let ich = json!({
            "key": "app", "person": "bastian", "operator": false, "limited": true,
            "rights": self.rechte,
        });
        if ziel == "/me" {
            return (200, ich);
        }
        if let Some(id) = ziel
            .strip_prefix("/channel-actions/")
            .and_then(|rest| rest.strip_suffix("/decision"))
        {
            return self.entscheiden(id, wert);
        }
        if !self.darf("read") {
            return problem(403, "the key lacks the right read");
        }
        match ziel {
            "/channel-actions" => (200, json!(self.vorschlaege)),
            "/channel-actions?waiting=true" => {
                let wartende: Vec<&Value> = self
                    .vorschlaege
                    .iter()
                    .filter(|eines| eines["state"] == "waiting")
                    .collect();
                (200, json!(wartende))
            }
            "/channel-messages" => (200, json!(self.ohne_antwort)),
            _ => problem(404, "no such path"),
        }
    }

    fn entscheiden(&mut self, id: &str, wert: &Value) -> (u16, Value) {
        self.entscheidungen.push(wert.clone());
        if wert["approve"] != false {
            self.verstoesse
                .push("RustyMail wollte freigeben, das kann es noch nicht".into());
        }
        if !self.darf("refuse") {
            return problem(403, "the key lacks the right refuse");
        }
        let Some(vorschlag) = self.finden(id) else {
            return problem(404, "no such suggestion");
        };
        if vorschlag["state"] != "waiting" {
            return problem(409, "it was decided already");
        }
        if vorschlag["digest"] != wert["digest"] {
            return problem(409, "it changed since it was shown");
        }
        vorschlag["state"] = json!("refused");
        vorschlag["decided_by"] = json!("app");
        (200, vorschlag.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auch_die_attrappe_trifft_jeden_vektor() {
        let vektoren: Vec<Value> =
            serde_json::from_str(include_str!("../spec/digest-vectors.json")).expect("Vektoren");
        for vektor in vektoren {
            assert_eq!(pruefsumme(&vektor["suggestion"]), vektor["digest"]);
        }
    }
}
