//! Suche beim Server über IMAP, gegen einen nachgeahmten Server — ohne Netz.
//!
//! Zwei Dinge zeigt GreenMail nicht von selbst: dass ein Wort mit Umlaut als
//! Literal geht und der Client dafür auf die Aufforderung `+` WARTET (ohne
//! LITERAL+ darf er die Bytes vorher nicht schicken), und dass ein Ordner,
//! der den Befehl ablehnt, die übrigen nicht mitreisst.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mail_proto::imap::ImapBackend;
use mail_proto::{Anmeldeart, Kontobackend, Verschluesselung, Zugang};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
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

/// Was der Server gesehen hat.
#[derive(Default)]
struct Mitschrift {
    /// Jeder Suchbefehl, Literale an ihrer Stelle eingesetzt.
    suchen: Vec<String>,
    /// Bytes eines Literals kamen, bevor der Server `+` gesagt hat.
    zu_frueh: bool,
    /// Wie oft sich jemand angemeldet hat.
    anmeldungen: usize,
}

const KOPF: &str = "Subject: =?UTF-8?Q?Gr=C3=BC=C3=9Fe?=\r\nFrom: a@b.de\r\n\
                    Date: Mon, 14 Dec 2026 10:00:00 +0000\r\nMessage-ID: <m@b.de>\r\n\r\n";

/// Ein Server mit drei Ordnern: INBOX sucht, „Kaputt" lehnt die Suche ab
/// (`NO [BADCHARSET]`), „Gesperrt" lässt sich nicht öffnen.
async fn imap(mitschrift: Arc<Mutex<Mitschrift>>) -> u16 {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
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
                let mut gewaehlt = String::new();
                loop {
                    let mut zeile = String::new();
                    if strom.read_line(&mut zeile).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let mut befehl = zeile.trim_end().to_owned();
                    // Literale einsammeln: `{n}` am Ende heisst, n Bytes
                    // folgen — aber erst nach unserem `+`.
                    while let Some(laenge) = befehl
                        .strip_suffix('}')
                        .and_then(|vorn| vorn.rsplit_once('{'))
                        .and_then(|(_, zahl)| zahl.parse::<usize>().ok())
                    {
                        let frueh =
                            tokio::time::timeout(Duration::from_millis(100), strom.fill_buf())
                                .await
                                .is_ok_and(|gelesen| gelesen.is_ok_and(|b| !b.is_empty()));
                        if frueh {
                            mitschrift.lock().unwrap().zu_frueh = true;
                        }
                        let _ = strom.write_all(b"+ weiter\r\n").await;
                        let _ = strom.flush().await;
                        let mut literal = vec![0u8; laenge];
                        if strom.read_exact(&mut literal).await.is_err() {
                            return;
                        }
                        let mut rest = String::new();
                        if strom.read_line(&mut rest).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let ende = befehl.rfind('{').expect("Klammer");
                        befehl.truncate(ende);
                        befehl.push_str(&String::from_utf8_lossy(&literal));
                        befehl.push_str(rest.trim_end());
                    }

                    let Some((marke, rest)) = befehl.split_once(' ') else {
                        return;
                    };
                    let gross = rest.to_ascii_uppercase();
                    let antwort = if gross.starts_with("CAPABILITY") {
                        format!("* CAPABILITY IMAP4rev1\r\n{marke} OK\r\n")
                    } else if gross.starts_with("LOGIN") {
                        mitschrift.lock().unwrap().anmeldungen += 1;
                        format!("{marke} OK angemeldet\r\n")
                    } else if gross.starts_with("EXAMINE") || gross.starts_with("SELECT") {
                        gewaehlt = rest
                            .split_once(' ')
                            .map(|(_, pfad)| pfad.trim_matches('"').to_owned())
                            .unwrap_or_default();
                        if gewaehlt == "Gesperrt" {
                            format!("{marke} NO kein Zugriff\r\n")
                        } else {
                            format!(
                                "* FLAGS (\\Seen)\r\n* 9 EXISTS\r\n\
                                 * OK [UIDVALIDITY 7] gültig\r\n\
                                 {marke} OK [READ-ONLY] gewählt\r\n"
                            )
                        }
                    } else if gross.starts_with("UID SEARCH") {
                        mitschrift.lock().unwrap().suchen.push(rest.to_owned());
                        if gewaehlt == "Kaputt" {
                            format!("{marke} NO [BADCHARSET (US-ASCII)] nicht hier\r\n")
                        } else {
                            // Unaufgefordertes dazwischen stört nicht.
                            format!("* 10 EXISTS\r\n* SEARCH 3 9 5\r\n{marke} OK gesucht\r\n")
                        }
                    } else if gross.starts_with("UID FETCH") {
                        let menge = rest.split(' ').nth(2).unwrap_or_default().to_owned();
                        let mut text = String::new();
                        for (stelle, uid) in menge.split(',').enumerate() {
                            text.push_str(&format!(
                                "* {} FETCH (UID {uid} FLAGS (\\Seen) \
                                 INTERNALDATE \"14-Dec-2026 10:00:00 +0000\" RFC822.SIZE 100 \
                                 BODY[HEADER.FIELDS (SUBJECT FROM TO CC DATE MESSAGE-ID IN-REPLY-TO REFERENCES)] {{{}}}\r\n{KOPF})\r\n",
                                stelle + 1,
                                KOPF.len()
                            ));
                        }
                        format!("{text}{marke} OK geholt\r\n")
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

#[tokio::test]
async fn umlaute_gehen_als_literal_und_erst_nach_der_aufforderung() {
    let mitschrift = Arc::new(Mutex::new(Mitschrift::default()));
    let port = imap(mitschrift.clone()).await;
    let ergebnis = backend(port)
        .suchen(&["INBOX".into()], "Grüße \"Rechnung\" Grüße", 2)
        .await
        .expect("suchen");

    let mitschrift = mitschrift.lock().unwrap();
    assert!(
        !mitschrift.zu_frueh,
        "Literal vor der Aufforderung geschickt"
    );
    // Wie getippt (kein Falten), doppeltes Wort einmal, Anführungszeichen
    // maskiert, CHARSET nur weil ein Wort nicht ASCII ist.
    assert_eq!(
        mitschrift.suchen,
        vec![r#"UID SEARCH CHARSET UTF-8 TEXT Grüße TEXT "\"Rechnung\"""#.to_owned()]
    );

    // Die neuesten zwei der drei Treffer (9, 5), mit ihren Kopfzeilen.
    let mut kennungen: Vec<&str> = ergebnis
        .funde
        .iter()
        .map(|fund| fund.kopfzeilen.kennung.as_str())
        .collect();
    kennungen.sort();
    assert_eq!(kennungen, vec!["5", "9"]);
    assert!(ergebnis.funde.iter().all(|fund| fund.pfad == "INBOX"));
    assert!(
        ergebnis
            .funde
            .iter()
            .all(|fund| fund.uidvalidity == Some(7))
    );
    assert_eq!(ergebnis.funde[0].kopfzeilen.betreff, "Grüße");
}

#[tokio::test]
async fn reines_ascii_ohne_charset_und_ohne_literal() {
    let mitschrift = Arc::new(Mutex::new(Mitschrift::default()));
    let port = imap(mitschrift.clone()).await;
    backend(port)
        .suchen(&["INBOX".into()], "Rechnung 2026", 10)
        .await
        .expect("suchen");
    assert_eq!(
        mitschrift.lock().unwrap().suchen,
        vec![r#"UID SEARCH TEXT "Rechnung" TEXT "2026""#.to_owned()]
    );
}

#[tokio::test]
async fn ein_ablehnender_ordner_bricht_die_suche_nicht_ab() {
    let mitschrift = Arc::new(Mutex::new(Mitschrift::default()));
    let port = imap(mitschrift.clone()).await;
    let ergebnis = backend(port)
        .suchen(
            &["Kaputt".into(), "Gesperrt".into(), "INBOX".into()],
            "Grüße",
            10,
        )
        .await
        .expect("suchen");

    assert_eq!(
        ergebnis.abgelehnt,
        vec!["Kaputt".to_owned(), "Gesperrt".to_owned()]
    );
    assert_eq!(ergebnis.funde.len(), 3);
    assert!(ergebnis.funde.iter().all(|fund| fund.pfad == "INBOX"));
    // Alles auf EINER Verbindung: Ein NO verwirft die Sitzung nicht.
    assert_eq!(mitschrift.lock().unwrap().anmeldungen, 1);
}
