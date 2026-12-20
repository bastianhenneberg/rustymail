//! Ein nachgeahmter Anmeldedienst und ein Tresor für die OAuth-Tests.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mail_core::{Anbieter, Einrichtung, Ereignis, EreignisHoerer, Ergebnis, Kern, Tresor};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Default)]
pub struct Taschentresor(pub Mutex<HashMap<String, String>>);

impl Taschentresor {
    pub fn inhalt(&self) -> Vec<String> {
        self.0.lock().expect("Tresor").values().cloned().collect()
    }
}

impl Tresor for Taschentresor {
    fn lies(&self, kennung: String) -> Ergebnis<Option<String>> {
        Ok(self.0.lock().expect("Tresor").get(&kennung).cloned())
    }
    fn schreib(&self, kennung: String, geheimnis: String) -> Ergebnis<()> {
        self.0.lock().expect("Tresor").insert(kennung, geheimnis);
        Ok(())
    }
    fn loesche(&self, kennung: String) -> Ergebnis<()> {
        self.0.lock().expect("Tresor").remove(&kennung);
        Ok(())
    }
}

#[derive(Default)]
pub struct Merker(pub Mutex<Vec<Ereignis>>);

impl EreignisHoerer for Merker {
    fn hoere(&self, ereignis: Ereignis) {
        self.0.lock().expect("Merker").push(ereignis);
    }
}

pub type Formular = HashMap<String, String>;
type Regel = dyn Fn(&Formular) -> (u16, Value) + Send + Sync;

/// Ein Token-Endpunkt auf dem eigenen Rechner.
pub struct Anmeldedienst {
    pub adresse: String,
    pub anfragen: Arc<Mutex<Vec<Formular>>>,
    regel: Arc<Mutex<Box<Regel>>>,
}

impl Anmeldedienst {
    pub async fn neu(regel: impl Fn(&Formular) -> (u16, Value) + Send + Sync + 'static) -> Self {
        let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
        let adresse = format!("http://{}/token", lauscher.local_addr().expect("Adresse"));
        let anfragen: Arc<Mutex<Vec<Formular>>> = Arc::default();
        let regel: Arc<Mutex<Box<Regel>>> = Arc::new(Mutex::new(Box::new(regel)));
        let (merken, antworten) = (anfragen.clone(), regel.clone());
        tokio::spawn(async move {
            while let Ok((mut strom, _)) = lauscher.accept().await {
                let mut roh = Vec::new();
                let mut puffer = [0u8; 4096];
                let koerper = loop {
                    let gelesen = strom.read(&mut puffer).await.unwrap_or(0);
                    roh.extend_from_slice(&puffer[..gelesen]);
                    let text = String::from_utf8_lossy(&roh).into_owned();
                    if let Some((kopf, koerper)) = text.split_once("\r\n\r\n") {
                        let laenge = kopf
                            .lines()
                            .find_map(|zeile| {
                                zeile
                                    .to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|zahl| zahl.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if koerper.len() >= laenge {
                            break koerper.to_owned();
                        }
                    }
                    if gelesen == 0 {
                        break String::new();
                    }
                };
                let formular = formular(&koerper);
                merken.lock().expect("Anfragen").push(formular.clone());
                let (status, json) = antworten.lock().expect("Regel")(&formular);
                let json = json.to_string();
                let _ = strom
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} x\r\ncontent-type: application/json\r\n\
                             content-length: {}\r\nconnection: close\r\n\r\n{json}",
                            json.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        Self {
            adresse,
            anfragen,
            regel,
        }
    }

    pub fn aendern(&self, regel: impl Fn(&Formular) -> (u16, Value) + Send + Sync + 'static) {
        *self.regel.lock().expect("Regel") = Box::new(regel);
    }

    pub fn anzahl(&self, grant_type: &str) -> usize {
        self.anfragen
            .lock()
            .expect("Anfragen")
            .iter()
            .filter(|formular| formular["grant_type"] == grant_type)
            .count()
    }
}

/// `a=b&c=d` samt Prozent-Kodierung lesen.
pub fn formular(text: &str) -> Formular {
    let entziffern = |text: &str| {
        let bytes = text.as_bytes();
        let mut fertig = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'+' => fertig.push(b' '),
                b'%' => {
                    fertig.push(u8::from_str_radix(&text[i + 1..i + 3], 16).expect("Hex"));
                    i += 2;
                }
                byte => fertig.push(byte),
            }
            i += 1;
        }
        String::from_utf8(fertig).expect("UTF-8")
    };
    text.split('&')
        .filter_map(|paar| paar.split_once('='))
        .map(|(name, wert)| (entziffern(name), entziffern(wert)))
        .collect()
}

/// Base64url ohne Auffüllung — für das `id_token`.
fn base64url(bytes: &[u8]) -> String {
    const ZEICHEN: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut text = String::new();
    for block in bytes.chunks(3) {
        let zahl = block.iter().enumerate().fold(0u32, |zahl, (i, byte)| {
            zahl | u32::from(*byte) << (16 - 8 * i)
        });
        for i in 0..=block.len() {
            text.push(ZEICHEN[(zahl >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    text
}

pub fn id_token(adresse: &str) -> String {
    let angaben = json!({"aud": "test-kennung", "email": adresse}).to_string();
    format!("e30.{}.x", base64url(angaben.as_bytes()))
}

/// Eine vollständige Antwort auf den Code-Tausch.
pub fn tausch(adresse: &str, zugriff: &str, erneuerung: &str, gilt: u64) -> (u16, Value) {
    (
        200,
        json!({
            "access_token": zugriff, "refresh_token": erneuerung, "expires_in": gilt,
            "scope": "openid https://mail.google.com/", "id_token": id_token(adresse),
        }),
    )
}

pub struct Aufbau {
    pub kern: Arc<Kern>,
    pub tresor: Arc<Taschentresor>,
    pub merker: Arc<Merker>,
    pub dienst: Anmeldedienst,
    pub verzeichnis: tempfile::TempDir,
}

/// Ein Kern, bei dem „Google" der nachgeahmte Dienst ist und das Postfach
/// auf `imap`/`smtp` auf diesem Rechner liegt.
pub async fn aufbau(dienst: Anmeldedienst, benutzer: Option<&str>, imap: u16, smtp: u16) -> Aufbau {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let tresor = Arc::new(Taschentresor::default());
    let merker = Arc::new(Merker::default());
    let kern = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        tresor.clone(),
        merker.clone(),
    )
    .expect("Kern");
    kern.anbieter_ersetzen(Anbieter::Google, |profil| {
        profil.oauth.kennung = "test-kennung".into();
        profil.oauth.geheimnis = Some("test-geheimnis".into());
        profil.oauth.token_adresse = dienst.adresse.clone();
        profil.imap = ("localhost".into(), imap);
        profil.smtp = ("localhost".into(), smtp);
        profil.benutzer = benutzer.map(str::to_owned);
    })
    .expect("Ersatz");
    Aufbau {
        kern,
        tresor,
        merker,
        dienst,
        verzeichnis,
    }
}

impl Aufbau {
    /// Anfang, Browser und Ende in einem. Der „Browser" stimmt sofort zu.
    pub async fn anmelden(&self, konto_id: Option<String>) -> Ergebnis<mail_core::Angemeldet> {
        let beginn = self
            .kern
            .anmeldung_beginnen(Anbieter::Google, Anbieter::Google.umleitung(4711), konto_id)
            .await?;
        self.kern
            .anmeldung_abschliessen(format!(
                "http://127.0.0.1:4711/?state={}&code=4%2Fcode",
                beginn.kennung
            ))
            .await
    }
}

/// Leitet durch und zählt, was der Server schickt.
pub async fn zaehlende_leitung(ziel: u16) -> (u16, Arc<AtomicU64>) {
    let horcher = TcpListener::bind("127.0.0.1:0").await.expect("binden");
    let hier = horcher.local_addr().expect("Adresse").port();
    let zaehler = Arc::new(AtomicU64::new(0));
    let summe = zaehler.clone();
    tokio::spawn(async move {
        while let Ok((kunde, _)) = horcher.accept().await {
            let server = TcpStream::connect(("127.0.0.1", ziel)).await.expect("Ziel");
            let (mut vom_kunden, mut zum_kunden) = kunde.into_split();
            let (mut vom_server, mut zum_server) = server.into_split();
            tokio::spawn(async move { tokio::io::copy(&mut vom_kunden, &mut zum_server).await });
            let summe = summe.clone();
            tokio::spawn(async move {
                let mut puffer = vec![0; 64 * 1024];
                while let Ok(n @ 1..) = vom_server.read(&mut puffer).await {
                    summe.fetch_add(n as u64, Ordering::Relaxed);
                    if zum_kunden.write_all(&puffer[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (hier, zaehler)
}

pub async fn messen(was: &str, bytes: &AtomicU64, arbeit: impl Future<Output = ()>) {
    let vorher = bytes.load(Ordering::Relaxed);
    let beginn = Instant::now();
    arbeit.await;
    println!(
        "{was}: {:.0} ms, {:.1} KB",
        beginn.elapsed().as_secs_f64() * 1e3,
        (bytes.load(Ordering::Relaxed) - vorher) as f64 / 1024.0
    );
}
