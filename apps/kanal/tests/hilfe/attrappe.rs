//! nanohive, gespielt: ein kleiner HTTP-Server auf einem Unix-Socket. Er prüft
//! jede Anfrage gegen den Vertrag und stört, wo der Test es verlangt.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use super::vertrag::Vertrag;

pub const MAX_TEXT: usize = 200;
/// Dieses Feld steht in jeder Antwort. Der Vertrag kennt es nicht, und der
/// Dienst muss darüber hinwegsehen.
pub const FREMD: &str = "feld_einer_spaeteren_fassung";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stoerung {
    /// Antwortet so, ohne etwas zu tun. Bei 503 mit `Retry-After`.
    Status(u16, Option<u64>),
    /// Legt auf, bevor es etwas tat.
    AbbruchVorher,
    /// Tut es und legt ohne Antwort auf.
    AbbruchNachher,
    /// Tut es und antwortet nie.
    Haengt,
}

#[derive(Debug, Clone)]
pub struct Anfrage {
    pub wann: Instant,
    pub ziel: String,
    pub koerper: Value,
    /// `None`: Sie bekam keine Antwort.
    pub status: Option<u16>,
}

#[derive(Default)]
pub struct Zustand {
    pub anfragen: Vec<Anfrage>,
    /// Je Konto und Id, was nanohive genommen hat, in der Reihenfolge.
    pub mails: Vec<(String, String, Value)>,
    pub konten: HashMap<String, String>,
    aktionen: Vec<(Value, String, Option<String>)>,
    vor_mail: VecDeque<Stoerung>,
    vor_meldung: HashMap<String, VecDeque<Stoerung>>,
    verstoesse: Vec<String>,
}

pub struct Attrappe {
    zustand: Arc<Mutex<Zustand>>,
    laeuft: tokio::task::JoinHandle<()>,
}

impl Attrappe {
    pub async fn neu(socket: &Path) -> Self {
        let lauscher = UnixListener::bind(socket).expect("Socket");
        let zustand = Arc::new(Mutex::new(Zustand::default()));
        let (vertrag, innen) = (Arc::new(Vertrag::laden()), zustand.clone());
        let laeuft = tokio::spawn(async move {
            loop {
                let (leitung, _) = lauscher.accept().await.expect("Verbindung");
                tokio::spawn(bedienen(leitung, vertrag.clone(), innen.clone()));
            }
        });
        Self { zustand, laeuft }
    }

    pub fn zustand(&self) -> MutexGuard<'_, Zustand> {
        self.zustand.lock().unwrap()
    }

    pub fn stoeren(&self, stoerung: Stoerung) {
        self.zustand().vor_mail.push_back(stoerung);
    }

    /// Stört die nächste Meldung dieses Zustands (`started`, `done` …).
    pub fn meldung_stoeren(&self, meldung: &str, stoerung: Stoerung) {
        let mut zustand = self.zustand();
        let reihe = zustand.vor_meldung.entry(meldung.into()).or_default();
        reihe.push_back(stoerung);
    }

    pub fn freigeben(&self, id: &str, aktion: &str, konto: &str, mail: &str, felder: Value) {
        let aktion = json!({
            "id": id, "account": konto, "message": mail, "action": aktion, "fields": felder,
            FREMD: { "a": 1 },
        });
        self.zustand()
            .aktionen
            .push((aktion, "waiting".into(), None));
    }

    /// Zustand und Grund einer Aktion.
    pub fn aktion(&self, id: &str) -> (String, Option<String>) {
        let zustand = self.zustand();
        let (_, stand, grund) = zustand
            .aktionen
            .iter()
            .find(|(aktion, ..)| aktion["id"] == id)
            .expect("Aktion");
        (stand.clone(), grund.clone())
    }

    pub fn betreffe(&self) -> Vec<String> {
        self.zustand()
            .mails
            .iter()
            .map(|(_, _, mail)| mail["subject"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Alle Versuche, eine Mail zu übergeben.
    pub fn uebergaben(&self) -> Vec<Anfrage> {
        self.zustand()
            .anfragen
            .iter()
            .filter(|anfrage| anfrage.ziel.contains("/messages/"))
            .cloned()
            .collect()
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

async fn bedienen(mut leitung: UnixStream, vertrag: Arc<Vertrag>, zustand: Arc<Mutex<Zustand>>) {
    let Some((methode, ziel, art, koerper)) = empfangen(&mut leitung).await else {
        return;
    };
    if ziel.starts_with("/v0/actions?") {
        // nanohive wartet länger. „Keine“ darf es jederzeit sagen.
        for _ in 0..10 {
            if zustand.lock().unwrap().wartende().next().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    let geprueft = vertrag.anfrage(&methode, &ziel, art.as_deref(), &koerper);
    let (status, pause, mut antwort) = {
        let mut zustand = zustand.lock().unwrap();
        let wert = match geprueft {
            Ok(wert) => wert,
            Err(verstoss) => {
                let verstoss = format!("{methode} {ziel}: {verstoss}");
                zustand.verstoesse.push(verstoss);
                Value::Null
            }
        };
        let stoerung = zustand.naechste_stoerung(&ziel, &wert);
        let (status, pause, antwort) = match stoerung {
            Some(Stoerung::Status(status, pause)) => (Some(status), pause, problem(status)),
            Some(Stoerung::AbbruchVorher) => (None, None, Value::Null),
            None => {
                let (status, antwort) = zustand.antworten(&ziel, &wert);
                (Some(status), None, antwort)
            }
            Some(Stoerung::AbbruchNachher | Stoerung::Haengt) => {
                zustand.antworten(&ziel, &wert);
                (None, None, Value::Null)
            }
        };
        zustand.anfragen.push(Anfrage {
            wann: Instant::now(),
            ziel: ziel.clone(),
            koerper: wert,
            status,
        });
        if stoerung == Some(Stoerung::Haengt) {
            drop(zustand);
            tokio::spawn(async move {
                let _leitung = leitung;
                tokio::time::sleep(Duration::from_secs(120)).await;
            });
            return;
        }
        (status, pause, antwort)
    };
    let Some(status) = status else { return };
    vertrag.antwort(&methode, &ziel, status, &antwort);
    if let Some(felder) = antwort.as_object_mut() {
        felder.insert(FREMD.into(), json!(["x"]));
    }
    let inhalt = if status == 204 {
        String::new()
    } else {
        antwort.to_string()
    };
    let pause = pause.map_or(String::new(), |s| format!("Retry-After: {s}\r\n"));
    let kopf = format!(
        "HTTP/1.1 {status} x\r\nContent-Length: {}\r\n{pause}Connection: close\r\n\r\n",
        inhalt.len()
    );
    let _ = leitung.write_all((kopf + &inhalt).as_bytes()).await;
}

type Empfangen = (String, String, Option<String>, Vec<u8>);

async fn empfangen(leitung: &mut UnixStream) -> Option<Empfangen> {
    let mut bytes = Vec::new();
    let kopfende = loop {
        if let Some(ende) = bytes.windows(4).position(|stueck| stueck == b"\r\n\r\n") {
            break ende;
        }
        if leitung.read_buf(&mut bytes).await.ok()? == 0 {
            return None;
        }
    };
    let kopf = String::from_utf8(bytes[..kopfende].to_vec()).ok()?;
    let mut zeilen = kopf.split("\r\n");
    let mut erste = zeilen.next()?.split(' ');
    let (methode, ziel) = (erste.next()?.to_owned(), erste.next()?.to_owned());
    let felder: HashMap<String, String> = zeilen
        .filter_map(|zeile| zeile.split_once(':'))
        .map(|(name, wert)| (name.to_lowercase(), wert.trim().to_owned()))
        .collect();
    let laenge: usize = felder
        .get("content-length")
        .map_or(0, |laenge| laenge.parse().unwrap());
    let mut koerper = bytes.split_off(kopfende + 4);
    while koerper.len() < laenge {
        if leitung.read_buf(&mut koerper).await.ok()? == 0 {
            return None;
        }
    }
    Some((methode, ziel, felder.get("content-type").cloned(), koerper))
}

fn problem(status: u16) -> Value {
    if status == 204 {
        return Value::Null;
    }
    json!({ "type": "about:blank", "title": "x", "status": status, "detail": "passt nicht" })
}

impl Zustand {
    fn wartende(&self) -> impl Iterator<Item = &Value> {
        self.aktionen
            .iter()
            .filter(|(_, stand, _)| stand == "waiting")
            .map(|(aktion, ..)| aktion)
    }

    fn naechste_stoerung(&mut self, ziel: &str, wert: &Value) -> Option<Stoerung> {
        if ziel.contains("/messages/") {
            return self.vor_mail.pop_front();
        }
        if !ziel.ends_with("/state") {
            return None;
        }
        self.vor_meldung
            .get_mut(wert["state"].as_str()?)?
            .pop_front()
    }

    fn antworten(&mut self, ziel: &str, wert: &Value) -> (u16, Value) {
        let teile: Vec<&str> = ziel.trim_start_matches('/').split('/').collect();
        match teile.as_slice() {
            ["v0"] => {
                let begonnene: Vec<&Value> = self
                    .aktionen
                    .iter()
                    .filter(|(_, stand, _)| stand == "started")
                    .map(|(aktion, ..)| aktion)
                    .collect();
                let kanal = json!({
                    "spec": 0, "channel": "mail", "classify": false, "accounts": {},
                    "max_text_bytes": MAX_TEXT, "begun": begonnene,
                });
                (200, kanal)
            }
            ["v0", "accounts", konto] => {
                let stand = wert["state"].as_str().unwrap_or_default();
                self.konten.insert((*konto).into(), stand.into());
                (204, Value::Null)
            }
            ["v0", "accounts", konto, "messages", id] => self.mail_nehmen(konto, id, wert),
            ["v0", frage] if frage.starts_with("actions?") => {
                let wartende: Vec<&Value> = self.wartende().collect();
                (200, json!({ "actions": wartende }))
            }
            ["v0", "actions", id, "state"] => self.melden(id, wert),
            _ => panic!("{ziel}"),
        }
    }

    fn mail_nehmen(&mut self, konto: &str, id: &str, wert: &Value) -> (u16, Value) {
        if wert["text"].as_str().unwrap_or_default().len() > MAX_TEXT {
            self.verstoesse.push(format!("{id}: Text zu lang"));
        }
        if !self.konten.contains_key(konto) {
            self.verstoesse.push(format!("{konto} war nie gemeldet"));
        }
        let da = self
            .mails
            .iter()
            .find(|(k, i, _)| (k.as_str(), i.as_str()) == (konto, id))
            .map(|(_, _, mail)| mail == wert);
        match da {
            Some(true) => (200, json!({ "state": "waiting" })),
            Some(false) => {
                self.verstoesse
                    .push(format!("{id} kam mit anderem Inhalt noch einmal"));
                (422, problem(422))
            }
            None => {
                self.mails.push((konto.into(), id.into(), wert.clone()));
                (201, json!({ "state": "waiting" }))
            }
        }
    }

    fn melden(&mut self, id: &str, wert: &Value) -> (u16, Value) {
        let neu = wert["state"].as_str().unwrap_or_default().to_owned();
        let Some((_, stand, grund)) = self
            .aktionen
            .iter_mut()
            .find(|(aktion, ..)| aktion["id"] == id)
        else {
            return (404, problem(404));
        };
        let erlaubt = match (stand.as_str(), neu.as_str()) {
            ("waiting", "started" | "failed") | ("started", "done" | "failed" | "unknown") => true,
            (alt, neu) => alt == neu && neu != "started",
        };
        if !erlaubt {
            return (409, problem(409));
        }
        *stand = neu;
        *grund = wert["reason"].as_str().map(str::to_owned);
        (204, Value::Null)
    }
}
