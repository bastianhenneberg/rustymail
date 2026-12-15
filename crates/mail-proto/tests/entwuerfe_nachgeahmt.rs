//! Das endgültige Löschen einer überholten Entwurfsfassung, gegen einen
//! nachgeahmten IMAP-Server — ohne Netz.
//!
//! GreenMail kann UIDPLUS. Was ein Server ohne UIDPLUS bekommt, zeigt nur
//! eine Nachahmung: Dort darf nie ein nacktes EXPUNGE ankommen, denn das
//! löschte alles, was im Ordner als `\Deleted` markiert ist, auch Fremdes.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::{Anmeldeart, Fundort, Kontobackend, Verschluesselung, Zugang};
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

/// Ein Ordner mit UIDVALIDITY 7. `uidplus` sagt, ob der Server gezielt
/// löschen kann.
async fn imap(gesehen: Protokoll, uidplus: bool) -> u16 {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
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
                        let extra = if uidplus { " UIDPLUS" } else { "" };
                        format!("* CAPABILITY IMAP4rev1{extra}\r\n{marke} OK\r\n")
                    } else if gross.starts_with("SELECT") || gross.starts_with("EXAMINE") {
                        format!(
                            "* 2 EXISTS\r\n* OK [UIDVALIDITY 7] gültig\r\n\
                             * OK [UIDNEXT 9] als nächstes\r\n{marke} OK [READ-WRITE] gewählt\r\n"
                        )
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

fn fundort(uidvalidity: u32) -> Fundort {
    Fundort {
        kennung: "5".to_owned(),
        uidvalidity: Some(uidvalidity),
    }
}

fn befehle(gesehen: &Protokoll) -> Vec<String> {
    gesehen
        .lock()
        .expect("Protokoll")
        .iter()
        .map(|befehl| befehl.to_ascii_uppercase())
        .collect()
}

#[tokio::test]
async fn ohne_uidplus_wird_nur_markiert_und_nie_expunged() {
    let gesehen = Protokoll::default();
    let port = imap(gesehen.clone(), false).await;
    let geloescht = backend(port)
        .endgueltig_loeschen("Drafts", &fundort(7))
        .await
        .expect("löschen");
    assert!(geloescht, "erledigt aus Sicht des Kerns");
    let befehle = befehle(&gesehen);
    assert!(
        befehle
            .iter()
            .any(|b| b.starts_with("UID STORE 5 +FLAGS.SILENT (\\DELETED)")),
        "{befehle:?}"
    );
    assert!(
        !befehle.iter().any(|b| b.contains("EXPUNGE")),
        "kein EXPUNGE ohne UIDPLUS: {befehle:?}"
    );
}

#[tokio::test]
async fn mit_uidplus_wird_genau_diese_uid_entfernt() {
    let gesehen = Protokoll::default();
    let port = imap(gesehen.clone(), true).await;
    backend(port)
        .endgueltig_loeschen("Drafts", &fundort(7))
        .await
        .expect("löschen");
    let befehle = befehle(&gesehen);
    assert!(befehle.iter().any(|b| b == "UID EXPUNGE 5"), "{befehle:?}");
    assert!(!befehle.iter().any(|b| b == "EXPUNGE"), "{befehle:?}");
}

#[tokio::test]
async fn bei_anderer_uidvalidity_wird_nichts_angefasst() {
    let gesehen = Protokoll::default();
    let port = imap(gesehen.clone(), true).await;
    let geloescht = backend(port)
        .endgueltig_loeschen("Drafts", &fundort(8))
        .await
        .expect("prüfen");
    assert!(!geloescht);
    let befehle = befehle(&gesehen);
    assert!(
        !befehle
            .iter()
            .any(|b| b.contains("STORE") || b.contains("EXPUNGE")),
        "{befehle:?}"
    );
}
