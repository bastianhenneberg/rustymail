//! Ein kleiner HTTP-Server auf 127.0.0.1:0, der Anthropic oder Ollama
//! spielt. Er merkt sich jede Anfrage und antwortet, was der Test ihm sagt.
//! Nur HTTP/1.1, eine Anfrage je Verbindung.

#![allow(dead_code)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mail_assistent::{Mailinhalt, Nachricht};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
pub struct Anfrage {
    pub methode: String,
    pub pfad: String,
    /// Namen klein geschrieben.
    pub koepfe: Vec<(String, String)>,
    pub koerper: String,
}

impl Anfrage {
    pub fn kopf(&self, name: &str) -> Option<&str> {
        self.koepfe
            .iter()
            .find(|(schluessel, _)| schluessel == name)
            .map(|(_, wert)| wert.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.koerper).expect("Körper ist JSON")
    }
}

pub struct Antwort {
    pub status: u16,
    pub koepfe: Vec<(String, String)>,
    pub koerper: String,
    /// So lange wartet die Attrappe, bevor sie antwortet.
    pub warten: Duration,
}

impl Antwort {
    pub fn json(status: u16, koerper: Value) -> Self {
        Self {
            status,
            koepfe: Vec::new(),
            koerper: koerper.to_string(),
            warten: Duration::ZERO,
        }
    }

    pub fn kopf(mut self, name: &str, wert: &str) -> Self {
        self.koepfe.push((name.into(), wert.into()));
        self
    }

    pub fn nach(mut self, warten: Duration) -> Self {
        self.warten = warten;
        self
    }
}

type Verhalten = dyn Fn(&Anfrage) -> Antwort + Send + Sync;

pub struct Attrappe {
    pub adresse: String,
    pub anfragen: Arc<Mutex<Vec<Anfrage>>>,
}

impl Attrappe {
    pub async fn starten(verhalten: impl Fn(&Anfrage) -> Antwort + Send + Sync + 'static) -> Self {
        let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
        let adresse = format!("http://{}", lauscher.local_addr().expect("Adresse"));
        let anfragen = Arc::new(Mutex::new(Vec::new()));
        let verhalten: Arc<Verhalten> = Arc::new(verhalten);
        let gemerkt = anfragen.clone();
        tokio::spawn(async move {
            while let Ok((mut leitung, _)) = lauscher.accept().await {
                let gemerkt = gemerkt.clone();
                let verhalten = verhalten.clone();
                tokio::spawn(async move {
                    let Some(anfrage) = lesen(&mut leitung).await else {
                        return;
                    };
                    gemerkt.lock().unwrap().push(anfrage.clone());
                    let antwort = verhalten(&anfrage);
                    tokio::time::sleep(antwort.warten).await;
                    let mut text = format!(
                        "HTTP/1.1 {} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n",
                        antwort.status,
                        antwort.koerper.len()
                    );
                    for (name, wert) in &antwort.koepfe {
                        text.push_str(&format!("{name}: {wert}\r\n"));
                    }
                    text.push_str("\r\n");
                    text.push_str(&antwort.koerper);
                    let _ = leitung.write_all(text.as_bytes()).await;
                    let _ = leitung.shutdown().await;
                });
            }
        });
        Self { adresse, anfragen }
    }

    pub fn anzahl(&self) -> usize {
        self.anfragen.lock().unwrap().len()
    }

    pub fn letzte(&self) -> Anfrage {
        self.anfragen
            .lock()
            .unwrap()
            .last()
            .cloned()
            .expect("eine Anfrage")
    }
}

async fn lesen(leitung: &mut tokio::net::TcpStream) -> Option<Anfrage> {
    let mut puffer = Vec::new();
    let mut stueck = [0u8; 8192];
    let ende = loop {
        let gelesen = leitung.read(&mut stueck).await.ok()?;
        if gelesen == 0 {
            return None;
        }
        puffer.extend_from_slice(&stueck[..gelesen]);
        if let Some(stelle) = puffer.windows(4).position(|fenster| fenster == b"\r\n\r\n") {
            break stelle + 4;
        }
    };
    let kopf = String::from_utf8_lossy(&puffer[..ende]).to_string();
    let mut zeilen = kopf.split("\r\n");
    let mut erste = zeilen.next()?.split(' ');
    let methode = erste.next()?.to_owned();
    let pfad = erste.next()?.to_owned();
    let koepfe: Vec<(String, String)> = zeilen
        .filter_map(|zeile| zeile.split_once(':'))
        .map(|(name, wert)| (name.trim().to_ascii_lowercase(), wert.trim().to_owned()))
        .collect();
    let laenge: usize = koepfe
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, wert)| wert.parse().ok())
        .unwrap_or(0);
    let mut koerper = puffer[ende..].to_vec();
    while koerper.len() < laenge {
        let gelesen = leitung.read(&mut stueck).await.ok()?;
        if gelesen == 0 {
            break;
        }
        koerper.extend_from_slice(&stueck[..gelesen]);
    }
    Some(Anfrage {
        methode,
        pfad,
        koepfe,
        koerper: String::from_utf8_lossy(&koerper).to_string(),
    })
}

/// Eine erfundene Mail. Nie ein echtes Postfach.
pub fn testmail(text: &str) -> Mailinhalt {
    Mailinhalt {
        nachrichten: vec![Nachricht {
            absender_name: Some("Eva Klein".into()),
            absender_adresse: "eva@beispiel.de".into(),
            datum_ms: 1_798_207_380_000,
            betreff: "Angebot Fenster".into(),
            text: text.into(),
            von_mir: false,
            anhaenge: vec!["angebot.pdf".into()],
        }],
    }
}

/// Die Kennung zwischen den Marken, aus der Nachricht des Nutzers gelesen.
pub fn kennung(nutzer: &str) -> String {
    let anfang = nutzer.find("<<<MAIL-").expect("Anfangsmarke") + "<<<MAIL-".len();
    let ende = nutzer[anfang..].find(">>>").expect("Ende der Marke") + anfang;
    nutzer[anfang..ende].to_owned()
}
