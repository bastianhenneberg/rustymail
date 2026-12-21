//! `nach_message_id` gegen einen nachgeahmten IMAP-Server, ohne Netz.
//!
//! Stalwart durchsucht die Kopfzeile Message-ID nicht: `UID SEARCH HEADER
//! Message-ID …` ist dort immer leer (#1964, gemessen am 21.12.2026 im
//! Container und am echten Server). Die Nachahmung antwortet genauso und
//! liefert auf `FETCH` die Message-ID jeder Nachricht. Gegen echte Server
//! prüft `message_id_gegen_server.rs`.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::{Anmeldeart, Fundlage, Kontobackend, Verschluesselung, Zugang};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

fn tls() -> TlsAcceptor {
    mail_proto::tls::anbieter_sicherstellen();
    let zertifikat = include_bytes!("zertifikat/zertifikat.der").to_vec();
    let schluessel = include_bytes!("zertifikat/schluessel.der").to_vec();
    let einrichtung = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![zertifikat.into()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(schluessel.into()),
        )
        .expect("Testzertifikat");
    TlsAcceptor::from(Arc::new(einrichtung))
}

type Protokoll = Arc<Mutex<Vec<String>>>;

/// Die Nachricht mit der Nummer `nummer` hat UID `nummer + 100`.
const UID_VERSATZ: u32 = 100;

/// Ein Ordner mit `anzahl` Nachrichten, Nummer und UID wie oben. Nummer `n` trägt `<m{n}@x>`, es sei
/// denn, `besondere` nennt für sie eine andere Message-ID. `suche_kann`: Die
/// Suche nach der Kopfzeile trifft (wie GreenMail und Dovecot) statt immer
/// leer zu sein (wie Stalwart).
async fn server(
    gesehen: Protokoll,
    anzahl: u32,
    besondere: &'static [(u32, &'static str)],
    suche_kann: bool,
) -> u16 {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
    let message_id = move |nummer: u32| {
        besondere
            .iter()
            .find(|(n, _)| *n == nummer)
            .map(|(_, id)| (*id).to_owned())
            .unwrap_or_else(|| format!("m{nummer}@x"))
    };
    tokio::spawn(async move {
        loop {
            let (tcp, _) = lauscher.accept().await.expect("Verbindung");
            let gesehen = gesehen.clone();
            tokio::spawn(async move {
                let Ok(strom) = tls().accept(tcp).await else {
                    return;
                };
                let mut strom = BufReader::new(strom);
                let _ = strom.write_all(b"* OK bereit\r\n").await;
                loop {
                    let mut zeile = String::new();
                    if strom.read_line(&mut zeile).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let befehl = zeile.trim_end().to_owned();
                    let Some((marke, rest)) = befehl.split_once(' ') else {
                        return;
                    };
                    gesehen.lock().expect("Protokoll").push(rest.to_owned());
                    let gross = rest.to_ascii_uppercase();
                    let antwort = if gross.starts_with("CAPABILITY") {
                        format!("* CAPABILITY IMAP4rev1 UIDPLUS\r\n{marke} OK\r\n")
                    } else if gross.starts_with("EXAMINE") || gross.starts_with("SELECT") {
                        format!(
                            "* {anzahl} EXISTS\r\n* OK [UIDVALIDITY 7] gültig\r\n\
                             {marke} OK [READ-ONLY] gewählt\r\n"
                        )
                    } else if gross.starts_with("UID SEARCH HEADER MESSAGE-ID") {
                        let gesucht = rest.rsplit('"').nth(1).unwrap_or_default();
                        let uids: String = (1..=anzahl)
                            .filter(|n| suche_kann && message_id(*n).contains(gesucht))
                            .map(|n| format!(" {}", n + UID_VERSATZ))
                            .collect();
                        format!("* SEARCH{uids}\r\n{marke} OK\r\n")
                    } else if let Some((uid, menge)) = gross
                        .strip_prefix("UID FETCH ")
                        .map(|menge| (true, menge))
                        .or_else(|| gross.strip_prefix("FETCH ").map(|menge| (false, menge)))
                    {
                        // Nummern bei FETCH, UIDs bei UID FETCH.
                        let versatz = if uid { UID_VERSATZ } else { 0 };
                        let nummern = menge
                            .split(' ')
                            .next()
                            .unwrap_or_default()
                            .split(',')
                            .flat_map(|teil| {
                                let (von, bis) = teil.split_once(':').unwrap_or((teil, teil));
                                let von: u32 = von.parse().expect("von");
                                let bis: u32 = bis.parse().expect("bis");
                                (von - versatz)..=(bis - versatz).min(anzahl)
                            })
                            .collect::<Vec<_>>();
                        let mut text = String::new();
                        for nummer in nummern {
                            let kopf = format!("Message-ID: <{}>\r\n\r\n", message_id(nummer));
                            text.push_str(&format!(
                                "* {nummer} FETCH (UID {} BODY[HEADER.FIELDS (MESSAGE-ID)] {{{}}}\r\n{kopf})\r\n",
                                nummer + UID_VERSATZ,
                                kopf.len()
                            ));
                        }
                        format!("{text}{marke} OK\r\n")
                    } else if gross.starts_with("LOGOUT") {
                        format!("* BYE\r\n{marke} OK\r\n")
                    } else {
                        format!("{marke} OK\r\n")
                    };
                    let _ = strom.write_all(antwort.as_bytes()).await;
                    let _ = strom.flush().await;
                }
            });
        }
    });
    port
}

fn backend(port: u16) -> ImapBackend {
    ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".to_owned(),
        port,
        benutzer: "ich".to_owned(),
        geheimnis: "egal".to_owned(),
        verschluesselung: Verschluesselung::Tls,
        anmeldeart: Anmeldeart::Passwort,
        senden: None,
    })
}

fn abrufe(gesehen: &Protokoll) -> Vec<String> {
    gesehen
        .lock()
        .expect("Protokoll")
        .iter()
        .filter(|befehl| befehl.to_ascii_uppercase().starts_with("FETCH "))
        .map(|befehl| befehl.split(' ').nth(1).unwrap_or_default().to_owned())
        .collect()
}

async fn lage(port: u16, message_id: &str) -> Fundlage {
    backend(port)
        .nach_message_id("Drafts", message_id)
        .await
        .expect("suchen")
}

async fn uids(port: u16, message_id: &str) -> Vec<String> {
    let lage = lage(port, message_id).await;
    assert!(matches!(lage, Fundlage::Gefunden(_)), "{lage:?}");
    lage.fundorte()
        .into_iter()
        .map(|fundort| {
            assert_eq!(fundort.uidvalidity, Some(7));
            fundort.kennung
        })
        .collect()
}

#[tokio::test]
async fn findet_sie_auch_wenn_die_suche_des_servers_nichts_sagt() {
    let gesehen = Protokoll::default();
    let port = server(gesehen.clone(), 5, &[(3, "nanohive-a1@rustymail")], false).await;

    assert_eq!(uids(port, "nanohive-a1@rustymail").await, ["103"]);
    // Mit spitzen Klammern gesucht ist es dieselbe Kennung.
    assert_eq!(uids(port, "<nanohive-a1@rustymail>").await, ["103"]);
    assert_eq!(abrufe(&gesehen), ["1:5", "1:5"]);
}

#[tokio::test]
async fn nur_die_genaue_kennung_ist_ein_treffer() {
    let gesehen = Protokoll::default();
    let besondere = &[
        (2, "nanohive-a1@rustymail.de"),
        (3, "xnanohive-a1@rustymail"),
        (4, "nanohive-a10@rustymail"),
    ];
    let port = server(gesehen.clone(), 5, besondere, false).await;

    // Fünf Nachrichten, alle angesehen: Das Nein ist sicher.
    assert_eq!(lage(port, "nanohive-a1@rustymail").await, Fundlage::NichtDa);
    assert_eq!(lage(port, "nanohive-a1").await, Fundlage::NichtDa);
}

#[tokio::test]
async fn auch_von_der_suche_des_servers_zaehlt_nur_die_genaue() {
    // Wie GreenMail und Dovecot: HEADER sucht einen Teil und trifft auch
    // Nummer 3 und 4.
    let gesehen = Protokoll::default();
    let besondere = &[
        (2, "nanohive-a1@rustymail"),
        (3, "xnanohive-a1@rustymail"),
        (4, "nanohive-a1@rustymail.de"),
    ];
    let port = server(gesehen.clone(), 5, besondere, true).await;

    assert_eq!(uids(port, "nanohive-a1@rustymail").await, ["102"]);
}

#[tokio::test]
async fn zwei_mit_derselben_kennung_kommen_beide() {
    let gesehen = Protokoll::default();
    let besondere = &[(1, "doppelt@rustymail"), (4, "doppelt@rustymail")];
    let port = server(gesehen.clone(), 5, besondere, false).await;

    assert_eq!(uids(port, "doppelt@rustymail").await, ["101", "104"]);
}

#[tokio::test]
async fn findet_die_suche_etwas_wird_der_ordner_nicht_abgegangen() {
    let gesehen = Protokoll::default();
    let port = server(gesehen.clone(), 5, &[(3, "nanohive-a1@rustymail")], true).await;

    assert_eq!(uids(port, "nanohive-a1@rustymail").await, ["103"]);
    assert!(abrufe(&gesehen).is_empty(), "{:?}", abrufe(&gesehen));
}

#[tokio::test]
async fn von_der_neuesten_seite_an_und_hoechstens_fuenftausend() {
    let gesehen = Protokoll::default();
    let port = server(gesehen.clone(), 5_600, &[(5_000, "neu@rustymail")], false).await;

    assert_eq!(uids(port, "neu@rustymail").await, ["5100"]);
    let erwartet: Vec<String> = (0..10)
        .map(|seite| format!("{}:{}", 5_101 - seite * 500, 5_600 - seite * 500))
        .collect();
    assert_eq!(abrufe(&gesehen), erwartet);
}

#[tokio::test]
async fn weiter_hinten_bleibt_es_leer_statt_falsch() {
    let gesehen = Protokoll::default();
    let port = server(gesehen.clone(), 5_600, &[(600, "alt@rustymail")], false).await;

    // Nicht „nicht da": Wer bei 5000 aufhört, weiss es nicht.
    assert_eq!(lage(port, "alt@rustymail").await, Fundlage::Unklar);
}

#[tokio::test]
async fn bis_fuenftausend_ist_nicht_gefunden_sicher() {
    let gesehen = Protokoll::default();
    let port = server(gesehen.clone(), 5_000, &[], false).await;

    assert_eq!(
        lage(port, "gibt-es-nicht@rustymail").await,
        Fundlage::NichtDa
    );
    assert_eq!(abrufe(&gesehen).len(), 10);
}

#[tokio::test]
async fn eine_kennung_die_nicht_in_den_befehl_passt_ist_unklar() {
    let gesehen = Protokoll::default();
    let port = server(gesehen.clone(), 5, &[], false).await;

    assert_eq!(lage(port, "a\"b@rustymail").await, Fundlage::Unklar);
}

#[tokio::test]
async fn ein_leerer_ordner_ruft_nichts_ab() {
    let gesehen = Protokoll::default();
    let port = server(gesehen.clone(), 0, &[], false).await;

    assert_eq!(lage(port, "nanohive-a1@rustymail").await, Fundlage::NichtDa);
    assert!(abrufe(&gesehen).is_empty());
}
