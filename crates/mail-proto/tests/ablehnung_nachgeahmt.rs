//! Ein Server, der eine Frage ablehnt, sagt damit nichts über seinen Bestand
//! (#11666). async-imap macht aus einem `NO` auf SEARCH oder FETCH eine leere
//! Antwort; daraus darf weder „nichts Älteres da" noch „alles gelöscht"
//! werden. Gegen einen nachgeahmten IMAP-Server, ohne Netz.
#![cfg(feature = "test-support")]

use std::collections::HashSet;
use std::sync::Arc;

use mail_proto::imap::ImapBackend;
use mail_proto::{Anmeldeart, Kontobackend, Protokollfehler, Stand, Verschluesselung, Zugang};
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

/// Ein Server mit den UIDs 1 bis 9, der Befehle mit diesen Anfängen ablehnt.
async fn imap(abgelehnt: &'static [&'static str]) -> u16 {
    imap_mit(abgelehnt, &[]).await
}

/// Und auf die mit diesen gar nicht antwortet.
async fn imap_mit(abgelehnt: &'static [&'static str], stumm: &'static [&'static str]) -> u16 {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = lauscher.accept().await.expect("Verbindung");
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
                    let gross = rest.to_ascii_uppercase();
                    if stumm.iter().any(|anfang| gross.starts_with(anfang)) {
                        continue;
                    }
                    let antwort = if abgelehnt.iter().any(|anfang| gross.starts_with(anfang)) {
                        format!("{marke} NO [SERVERBUG] gerade nicht\r\n")
                    } else if gross.starts_with("CAPABILITY") {
                        format!("* CAPABILITY IMAP4rev1\r\n{marke} OK\r\n")
                    } else if gross.starts_with("EXAMINE") {
                        format!(
                            "* 9 EXISTS\r\n* OK [UIDVALIDITY 7] gültig\r\n\
                             * OK [UIDNEXT 10] nächste\r\n{marke} OK [READ-ONLY] gewählt\r\n"
                        )
                    } else if gross.starts_with("UID SEARCH") {
                        format!("* SEARCH 1 2 3 4 5 6 7 8 9\r\n{marke} OK\r\n")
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

fn uids(bereich: std::ops::RangeInclusive<u32>) -> HashSet<String> {
    bereich.map(|uid| uid.to_string()).collect()
}

#[tokio::test]
async fn eine_abgelehnte_suche_ist_kein_ende() {
    for abgelehnt in [&["UID SEARCH"], &["UID FETCH"]] {
        let port = imap(abgelehnt).await;
        let antwort = backend(port)
            .fehlende("INBOX", &uids(5..=9), &HashSet::new(), 200)
            .await;
        assert!(
            matches!(antwort, Err(Protokollfehler::Unerwartet(_))),
            "{abgelehnt:?}: {antwort:?}"
        );
    }
}

/// Der Stand, zu dem die UIDs 1 bis 9 bekannt sind.
fn stand() -> Stand {
    Stand {
        uidvalidity: Some(7),
        uidnext: Some(10),
        highestmodseq: None,
        anzahl: Some(9),
        zustand: None,
    }
}

#[tokio::test]
async fn abgelehnte_flaggen_loeschen_nichts() {
    let bekannte: Vec<String> = uids(1..=9).into_iter().collect();
    let port = imap(&["UID FETCH"]).await;
    let geaendert = backend(port)
        .aenderungen("INBOX", &stand(), &bekannte)
        .await
        .expect("Abgleich")
        .expect("Änderungen");
    assert_eq!(geaendert.entfernt, Vec::<String>::new());

    let port = imap(&["UID FETCH", "UID SEARCH"]).await;
    let antwort = backend(port)
        .aenderungen("INBOX", &stand(), &bekannte)
        .await;
    assert!(matches!(antwort, Err(Protokollfehler::Unerwartet(_))));
}

#[tokio::test]
async fn verstummt_der_server_endet_das_nachholen_trotzdem() {
    let port = imap_mit(&[], &["UID SEARCH"]).await;
    let backend = backend(port).mit_nachholfrist(std::time::Duration::from_millis(200));
    let antwort = backend
        .fehlende("INBOX", &uids(5..=9), &HashSet::new(), 200)
        .await;
    assert!(matches!(antwort, Err(Protokollfehler::NichtErreichbar(_))));
    // Die halb gelesene Sitzung ist weg; die nächste Frage bekommt ihre
    // eigene Antwort.
    assert!(backend.eigene_schluesselwoerter("INBOX").await.is_ok());
}

/// Nach einem Netzwechsel steht die alte Verbindung nur noch hier: Auf NOOP
/// kommt nichts, kein Fehler. Eine neue Anmeldung geht.
#[tokio::test]
async fn eine_halb_offene_verbindung_wird_ersetzt() {
    let port = imap_mit(&[], &["NOOP"]).await;
    let backend = backend(port).mit_nachholfrist(std::time::Duration::from_millis(600));
    backend
        .eigene_schluesselwoerter("INBOX")
        .await
        .expect("erste Verbindung");
    backend.war_lange_still();
    let frage = backend.eigene_schluesselwoerter("INBOX");
    tokio::time::timeout(std::time::Duration::from_secs(5), frage)
        .await
        .expect("hängt nicht")
        .expect("neu angemeldet");
}
