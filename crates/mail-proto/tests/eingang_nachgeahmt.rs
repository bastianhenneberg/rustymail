//! Der lückenlose Eingang (#11680) gegen nachgeahmte Server, ohne Netz: was
//! GreenMail und Stalwart nicht auf Zuruf zeigen. Ein abgelehnter Abruf, eine
//! Mail, die beim Blättern verschwindet, eine Fehlerseite statt der Mail.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use mail_proto::{
    Anmeldeart, Fundort, Kontobackend, Protokollfehler, Rohfund, Verschluesselung, Zugang,
    pruefsumme,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

#[test]
fn die_pruefsumme_ist_sha256() {
    assert_eq!(
        pruefsumme(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

// --- IMAP -----------------------------------------------------------------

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

/// Ein Ordner, UIDVALIDITY 1, mit den UIDs 3 und 7. UIDNEXT ist 12: Was
/// dazwischen lag, ist gelöscht. `fetch`: wie der Server FETCH beendet.
async fn imap(fetch: &'static str) -> (ImapBackend, Arc<Mutex<Vec<String>>>) {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
    let befehle: Arc<Mutex<Vec<String>>> = Arc::default();
    let mitschrift = befehle.clone();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = lauscher.accept().await.expect("Verbindung");
            let mitschrift = mitschrift.clone();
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
                    let (marke, befehl) = zeile.trim_end().split_once(' ').expect("Befehl");
                    if befehl.starts_with("UID") {
                        mitschrift.lock().unwrap().push(befehl.to_owned());
                    }
                    let antwort = if befehl.starts_with("EXAMINE") {
                        format!(
                            "* 2 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n\
                             * OK [UIDNEXT 12] ok\r\n{marke} OK fertig\r\n"
                        )
                    } else if let Some(frage) = befehl.strip_prefix("UID SEARCH ") {
                        let treffer = match frage {
                            "ALL" => " 3 7",
                            // `n:*` nennt immer die höchste, auch unter n.
                            "UID 8:*" | "UID 7" => " 7",
                            _ => "",
                        };
                        format!("* SEARCH{treffer}\r\n{marke} OK fertig\r\n")
                    } else if befehl.starts_with("UID FETCH") {
                        format!("{marke} {fetch}\r\n")
                    } else {
                        format!("{marke} OK fertig\r\n")
                    };
                    let _ = strom.write_all(antwort.as_bytes()).await;
                    let _ = strom.flush().await;
                }
            });
        }
    });
    let backend = ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".into(),
        port,
        benutzer: "test".into(),
        geheimnis: "geheim".into(),
        verschluesselung: Verschluesselung::Tls,
        anmeldeart: Anmeldeart::Passwort,
        senden: None,
    });
    (backend, befehle)
}

fn fundort(uid: &str, uidvalidity: u32) -> Fundort {
    Fundort {
        kennung: uid.into(),
        uidvalidity: Some(uidvalidity),
    }
}

#[tokio::test]
async fn imap_die_marke_folgt_der_hoechsten_gesehenen_uid() {
    let (backend, befehle) = imap("OK fertig").await;
    let liste = backend.kennungen("INBOX").await.expect("Kennungen");
    assert_eq!(liste.kennungen, ["3", "7"]);
    assert_eq!(
        liste.marke.as_deref(),
        Some("8"),
        "nicht 12: 8 bis 11 hat der Server nie gezeigt"
    );

    let neue = backend.neue_kennungen("INBOX", Some(1), "8").await;
    let neue = neue.expect("Runde").expect("gleicher Bestand");
    assert!(neue.kennungen.is_empty(), "7 liegt unter der Marke");
    assert_eq!(neue.marke.as_deref(), Some("8"));

    // Steht UIDNEXT nicht über der Marke, reicht EXAMINE.
    befehle.lock().unwrap().clear();
    let neue = backend.neue_kennungen("INBOX", Some(1), "12").await;
    assert_eq!(neue.unwrap().unwrap().marke.as_deref(), Some("12"));
    assert!(befehle.lock().unwrap().is_empty());

    let anderer = backend.neue_kennungen("INBOX", Some(2), "8").await;
    assert_eq!(anderer.expect("Runde"), None);
}

#[tokio::test]
async fn imap_ein_abgelehntes_fetch_ist_ein_fehler() {
    let (backend, _) = imap("NO gerade nicht").await;
    let uids = ["7".to_owned()];
    let kopf = backend.kopfzeilen_von("INBOX", Some(1), &uids).await;
    assert!(
        matches!(kopf, Err(Protokollfehler::Unerwartet(_))),
        "{kopf:?}"
    );
    let roh = backend.rohfassung_von("INBOX", &fundort("7", 1)).await;
    assert!(
        matches!(roh, Err(Protokollfehler::Unerwartet(_))),
        "{roh:?}"
    );
}

#[tokio::test]
async fn imap_weg_und_anderer_bestand_sind_zweierlei() {
    let (backend, _) = imap("OK fertig").await;
    let weg = backend.rohfassung_von("INBOX", &fundort("5", 1)).await;
    assert_eq!(weg.expect("lesen"), Rohfund::Weg);
    let anderer = backend.rohfassung_von("INBOX", &fundort("7", 9)).await;
    assert_eq!(anderer.expect("lesen"), Rohfund::AndererBestand);
    let kopf = backend
        .kopfzeilen_von("INBOX", Some(9), &["7".into()])
        .await;
    assert!(kopf.expect("Kopfzeilen").is_none());
}

// --- JMAP -----------------------------------------------------------------

type Drehbuch = Arc<dyn Fn(&str, &Value) -> Value + Send + Sync>;

/// `blob`: Status und Rumpf beim Herunterladen.
async fn jmap(blob: (u16, &'static str), drehbuch: Drehbuch) -> JmapBackend {
    let horcher = TcpListener::bind("127.0.0.1:0").await.expect("binden");
    let basis = format!("http://{}", horcher.local_addr().expect("Adresse"));
    tokio::spawn(async move {
        while let Ok((mut strom, _)) = horcher.accept().await {
            let (mut puffer, mut stueck) = (Vec::new(), [0u8; 4096]);
            let (kopf, rumpf) = loop {
                let n = strom.read(&mut stueck).await.unwrap_or(0);
                puffer.extend_from_slice(&stueck[..n]);
                let text = String::from_utf8_lossy(&puffer).into_owned();
                if let Some((kopf, rumpf)) = text.split_once("\r\n\r\n") {
                    let laenge = kopf
                        .lines()
                        .filter_map(|zeile| zeile.split_once(':'))
                        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                        .map_or(0, |(_, zahl)| zahl.trim().parse().unwrap());
                    if rumpf.len() >= laenge {
                        break (kopf.to_owned(), rumpf.to_owned());
                    }
                }
                if n == 0 {
                    break Default::default();
                }
            };
            let (status, text) = if kopf.starts_with("GET /blob") {
                (blob.0, blob.1.to_owned())
            } else if kopf.starts_with("GET") {
                let sitzung = json!({
                    "apiUrl": "/api", "downloadUrl": "/blob/{blobId}",
                    "primaryAccounts": { "urn:ietf:params:jmap:mail": "k" }
                });
                (200, sitzung.to_string())
            } else {
                let frage: Value = serde_json::from_str(&rumpf).expect("JSON");
                let methode = frage["methodCalls"][0][0].as_str().unwrap();
                let ergebnis = drehbuch(methode, &frage["methodCalls"][0][1]);
                let name = if ergebnis.get("type").is_some() {
                    "error"
                } else {
                    methode
                };
                let antwort = json!({ "methodResponses": [[name, ergebnis, "0"]] });
                (200, antwort.to_string())
            };
            let antwort = format!(
                "HTTP/1.1 {status} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                text.len()
            );
            let _ = strom.write_all(antwort.as_bytes()).await;
        }
    });
    JmapBackend::neu(basis, "u".into(), "p".into())
}

/// Blättert zu dritt und kann `anchor`.
fn seite(bestand: &[String], frage: &Value) -> Value {
    let ab = match frage.get("anchor").and_then(Value::as_str) {
        None => frage["position"].as_u64().unwrap_or(0) as usize,
        Some(anker) => match bestand.iter().position(|id| id == anker) {
            None => return json!({ "type": "anchorNotFound" }),
            Some(stelle) => stelle + frage["anchorOffset"].as_u64().unwrap_or(0) as usize,
        },
    };
    let ids: Vec<&String> = bestand.iter().skip(ab).take(3).collect();
    json!({ "ids": ids })
}

/// Während des Blätterns verschwindet `weg` (nach der ersten Seite).
async fn geblaettert(weg: &'static str) -> Vec<String> {
    let bestand: Mutex<Vec<String>> = Mutex::new((0..8).map(|n| format!("e{n}")).collect());
    let backend = jmap(
        (200, ""),
        Arc::new(move |methode, frage| {
            if methode == "Email/get" {
                return json!({ "state": "s1", "list": [] });
            }
            let mut bestand = bestand.lock().unwrap();
            let antwort = seite(&bestand, frage);
            bestand.retain(|id| id != weg);
            antwort
        }),
    )
    .await;
    let liste = backend.kennungen("m1").await.expect("Kennungen");
    assert_eq!(liste.marke.as_deref(), Some("s1"));
    liste.kennungen
}

/// Verschwindet e0, rückt e3 an die Stelle 2 und läge damit auf einer schon
/// gelesenen Seite. Verschwindet e2, ist der Anker selbst weg.
#[tokio::test]
async fn jmap_beim_blaettern_rutscht_nichts_durch() {
    let alle = ["e7", "e6", "e5", "e4", "e3", "e2", "e1", "e0"];
    assert_eq!(geblaettert("e0").await, alle);
    let ohne_e2: Vec<_> = alle.into_iter().filter(|id| *id != "e2").collect();
    assert_eq!(geblaettert("e2").await, ohne_e2);
}

#[tokio::test]
async fn jmap_kaputte_listen_sind_ein_fehler_und_kein_leerer_ordner() {
    // Ein Server, der `anchor` übergeht, liefert ewig dieselbe Seite.
    let ohne_anker: Drehbuch = Arc::new(|_, _| json!({ "ids": ["a"], "state": "s" }));
    let ohne_ids: Drehbuch = Arc::new(|_, _| json!({ "state": "s" }));
    for drehbuch in [ohne_anker, ohne_ids] {
        let liste = jmap((200, ""), drehbuch).await.kennungen("m1").await;
        assert!(
            matches!(liste, Err(Protokollfehler::Unerwartet(_))),
            "{liste:?}"
        );
    }
}

#[tokio::test]
async fn jmap_neu_ist_was_im_ordner_liegt_die_aelteste_zuerst() {
    let email = |id: &str, ordner: &str, tag: u32| {
        json!({ "id": id, "mailboxIds": { ordner: true },
                "receivedAt": format!("2026-12-{tag}T10:00:00Z") })
    };
    let backend = jmap(
        (200, ""),
        Arc::new(
            move |methode, frage| match (methode, &frage["sinceState"]) {
                ("Email/changes", Value::String(s)) if s == "alt" => {
                    json!({ "type": "cannotCalculateChanges" })
                }
                ("Email/changes", Value::String(s)) if s == "s1" => json!({
                    "created": ["z"], "updated": ["x"], "destroyed": ["w"],
                    "newState": "s2", "hasMoreChanges": true
                }),
                ("Email/changes", _) => json!({
                    "created": ["y"], "updated": [], "destroyed": [], "newState": "s3"
                }),
                _ => json!({ "list": [
                email("x", "m1", 12), email("y", "gesendet", 13), email("z", "m1", 11)
            ] }),
            },
        ),
    )
    .await;
    let neue = backend.neue_kennungen("m1", None, "s1").await;
    let neue = neue.expect("Runde").expect("berechenbar");
    assert_eq!(neue.kennungen, ["z", "x"]);
    assert_eq!(neue.marke.as_deref(), Some("s3"));
    let alt = backend.neue_kennungen("m1", None, "alt").await;
    assert_eq!(alt.expect("Runde"), None);
}

/// Bis hierher galt die Fehlerseite als Rohfassung der Mail, auf beiden Wegen.
#[tokio::test]
async fn jmap_eine_fehlerseite_ist_keine_mail() {
    let drehbuch: Drehbuch = Arc::new(|_, frage| match frage["ids"][0].as_str() {
        Some("da") => json!({ "list": [
            { "id": "da", "blobId": "b", "mailboxIds": { "m1": true } }
        ] }),
        Some("woanders") => json!({ "list": [
            { "id": "woanders", "blobId": "b", "mailboxIds": { "m2": true } }
        ] }),
        _ => json!({ "list": [], "notFound": ["weg"] }),
    });
    let ort = |kennung: &str| Fundort {
        kennung: kennung.into(),
        uidvalidity: None,
    };
    type Passt = fn(&Protokollfehler) -> bool;
    let faelle: [(u16, Passt); 4] = [
        (401, |f| matches!(f, Protokollfehler::AnmeldungAbgelehnt(_))),
        (404, |f| matches!(f, Protokollfehler::Unerwartet(_))),
        (429, |f| matches!(f, Protokollfehler::NichtErreichbar(_))),
        (503, |f| matches!(f, Protokollfehler::NichtErreichbar(_))),
    ];
    for (status, passt) in faelle {
        let backend = jmap((status, "<h1>Fehler</h1>"), drehbuch.clone()).await;
        let roh = backend.rohfassung("m1", "da").await.map(|_| ());
        assert!(roh.as_ref().is_err_and(passt), "{status}: {roh:?}");
        let roh = backend.rohfassung_von("m1", &ort("da")).await.map(|_| ());
        assert!(roh.as_ref().is_err_and(passt), "{status}: {roh:?}");
    }
    let backend = jmap((200, "Subject: x\r\n\r\ny"), drehbuch).await;
    let roh = backend.rohfassung_von("m1", &ort("da")).await;
    assert_eq!(roh.unwrap(), Rohfund::Da(b"Subject: x\r\n\r\ny".to_vec()));
    for weg in ["weg", "woanders"] {
        let roh = backend.rohfassung_von("m1", &ort(weg)).await;
        assert_eq!(roh.unwrap(), Rohfund::Weg, "{weg}");
    }
}
