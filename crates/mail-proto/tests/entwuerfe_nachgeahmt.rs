//! Das endgültige Löschen einer überholten Entwurfsfassung, gegen einen
//! nachgeahmten IMAP-Server — ohne Netz.
//!
//! GreenMail kann UIDPLUS. Was ein Server ohne UIDPLUS bekommt, zeigt nur
//! eine Nachahmung: Dort darf nie ein nacktes EXPUNGE ankommen, denn das
//! löschte alles, was im Ordner als `\Deleted` markiert ist, auch Fremdes.
//!
//! Gmail gibt es hier ebenfalls nur nachgeahmt (kein Testkonto): Die
//! Antworten folgen dem, was Google dokumentiert
//! (developers.google.com/workspace/gmail/imap/imap-extensions) — live
//! gegen Gmail ist der Weg ungeprüft.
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
    let faehigkeiten = if uidplus { " UIDPLUS" } else { "" };
    nachgeahmt(gesehen, faehigkeiten, false).await
}

/// Wie Gmail: Ordner auf Deutsch, SPECIAL-USE im LIST, X-GM-MSGID. Die
/// Entwurfsfassung UID 5 hat X-GM-MSGID 1278455344230334865 und liegt nach
/// dem Verschieben im Papierkorb unter UID 42.
async fn gmail(gesehen: Protokoll, faehigkeiten: &'static str, papierkorb: bool) -> u16 {
    let faehigkeiten = if papierkorb {
        faehigkeiten
    } else {
        // Ein Gmail ohne \Trash im LIST — kommt nicht vor, darf aber nicht
        // ins Leere verschieben.
        Box::leak(format!("{faehigkeiten} OHNE-PAPIERKORB").into_boxed_str())
    };
    nachgeahmt(gesehen, faehigkeiten, true).await
}

async fn nachgeahmt(gesehen: Protokoll, faehigkeiten: &'static str, wie_gmail: bool) -> u16 {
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
                    let ohne_papierkorb = faehigkeiten.contains("OHNE-PAPIERKORB");
                    let antwort = if gross.starts_with("CAPABILITY") {
                        let extra = faehigkeiten.replace(" OHNE-PAPIERKORB", "");
                        format!("* CAPABILITY IMAP4rev1{extra}\r\n{marke} OK\r\n")
                    } else if wie_gmail && gross.starts_with("LIST") {
                        let papierkorb = if ohne_papierkorb {
                            String::new()
                        } else {
                            "* LIST (\\HasNoChildren \\Trash) \"/\" \"[Gmail]/Papierkorb\"\r\n"
                                .to_owned()
                        };
                        format!(
                            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n\
                             * LIST (\\HasChildren \\Noselect) \"/\" \"[Gmail]\"\r\n\
                             * LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/Alle Nachrichten\"\r\n\
                             * LIST (\\Drafts \\HasNoChildren) \"/\" \"[Gmail]/Entw&APw-rfe\"\r\n\
                             {papierkorb}{marke} OK Success\r\n"
                        )
                    } else if wie_gmail && gross.starts_with("UID FETCH 5 ") {
                        format!(
                            "* 1 FETCH (X-GM-MSGID 1278455344230334865 UID 5)\r\n{marke} OK Success\r\n"
                        )
                    } else if wie_gmail && gross.starts_with("UID MOVE ") {
                        format!(
                            "* OK [COPYUID 7 5 42]\r\n* 1 EXPUNGE\r\n* 1 EXISTS\r\n{marke} OK Success\r\n"
                        )
                    } else if wie_gmail && gross.starts_with("UID COPY ") {
                        format!("{marke} OK [COPYUID 7 5 42] Success\r\n")
                    } else if wie_gmail
                        && gross.starts_with("UID SEARCH X-GM-MSGID 1278455344230334865")
                    {
                        format!("* SEARCH 42\r\n{marke} OK Success\r\n")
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

/// Die Befehle ab dem ersten SELECT — davor steht nur die Anmeldung.
fn ab_select(gesehen: &Protokoll) -> Vec<String> {
    let befehle = befehle(gesehen);
    let anfang = befehle
        .iter()
        .position(|b| b.starts_with("SELECT"))
        .expect("kein SELECT");
    befehle[anfang..].to_vec()
}

/// Ohne Gmail dieselben Befehle wie vorher. Nur CAPABILITY steht jetzt vor
/// dem STORE statt dahinter: Ob es Gmail ist, muss vor dem ersten
/// `\Deleted` feststehen.
#[tokio::test]
async fn ohne_gmail_kein_umweg_ueber_den_papierkorb() {
    let gesehen = Protokoll::default();
    let port = imap(gesehen.clone(), true).await;
    backend(port)
        .endgueltig_loeschen("Drafts", &fundort(7))
        .await
        .expect("löschen");
    assert_eq!(
        ab_select(&gesehen),
        [
            "SELECT \"DRAFTS\"",
            "CAPABILITY",
            "UID STORE 5 +FLAGS.SILENT (\\DELETED)",
            "UID EXPUNGE 5",
        ]
    );
}

const GMAIL_ENTWUERFE: &str = "[Gmail]/Entw&APw-rfe";

#[tokio::test]
async fn gmail_loescht_die_alte_fassung_ueber_den_papierkorb() {
    let gesehen = Protokoll::default();
    let port = gmail(gesehen.clone(), " UIDPLUS MOVE X-GM-EXT-1", true).await;
    let geloescht = backend(port)
        .endgueltig_loeschen(GMAIL_ENTWUERFE, &fundort(7))
        .await
        .expect("löschen");
    assert!(geloescht);
    // Kein \Deleted im Entwürfe-Ordner vor dem Verschieben: Gmails
    // Auto-Expunge archivierte sie sonst nur, und sie bliebe in „Alle
    // Nachrichten".
    assert_eq!(
        ab_select(&gesehen),
        [
            "SELECT \"[GMAIL]/ENTW&APW-RFE\"",
            "CAPABILITY",
            "LIST \"\" *",
            "UID FETCH 5 (UID X-GM-MSGID)",
            "UID MOVE 5 \"[GMAIL]/PAPIERKORB\"",
            "SELECT \"[GMAIL]/PAPIERKORB\"",
            "UID SEARCH X-GM-MSGID 1278455344230334865",
            "UID STORE 42 +FLAGS.SILENT (\\DELETED)",
            "UID EXPUNGE 42",
        ]
    );
}

#[tokio::test]
async fn gmail_ohne_move_kopiert_in_den_papierkorb() {
    let gesehen = Protokoll::default();
    let port = gmail(gesehen.clone(), " UIDPLUS X-GM-EXT-1", true).await;
    backend(port)
        .endgueltig_loeschen(GMAIL_ENTWUERFE, &fundort(7))
        .await
        .expect("löschen");
    assert_eq!(
        ab_select(&gesehen),
        [
            "SELECT \"[GMAIL]/ENTW&APW-RFE\"",
            "CAPABILITY",
            "LIST \"\" *",
            "UID FETCH 5 (UID X-GM-MSGID)",
            "UID COPY 5 \"[GMAIL]/PAPIERKORB\"",
            "UID STORE 5 +FLAGS.SILENT (\\DELETED)",
            "UID EXPUNGE 5",
            "SELECT \"[GMAIL]/PAPIERKORB\"",
            "UID SEARCH X-GM-MSGID 1278455344230334865",
            "UID STORE 42 +FLAGS.SILENT (\\DELETED)",
            "UID EXPUNGE 42",
        ]
    );
}

#[tokio::test]
async fn gmail_ohne_papierkorb_loescht_wie_bisher() {
    let gesehen = Protokoll::default();
    let port = gmail(gesehen.clone(), " UIDPLUS MOVE X-GM-EXT-1", false).await;
    backend(port)
        .endgueltig_loeschen(GMAIL_ENTWUERFE, &fundort(7))
        .await
        .expect("löschen");
    let befehle = ab_select(&gesehen);
    assert!(
        !befehle
            .iter()
            .any(|b| b.contains("MOVE") || b.contains("COPY")),
        "{befehle:?}"
    );
    assert_eq!(
        befehle[befehle.len() - 2..],
        ["UID STORE 5 +FLAGS.SILENT (\\DELETED)", "UID EXPUNGE 5"]
    );
}

#[tokio::test]
async fn gmail_eine_schon_verschwundene_fassung_wird_nicht_gesucht() {
    let gesehen = Protokoll::default();
    let port = gmail(gesehen.clone(), " UIDPLUS MOVE X-GM-EXT-1", true).await;
    let verschwunden = Fundort {
        kennung: "6".to_owned(),
        uidvalidity: Some(7),
    };
    let geloescht = backend(port)
        .endgueltig_loeschen(GMAIL_ENTWUERFE, &verschwunden)
        .await
        .expect("löschen");
    assert!(geloescht, "weg ist weg");
    let befehle = ab_select(&gesehen);
    assert_eq!(
        befehle.last().map(String::as_str),
        Some("UID FETCH 6 (UID X-GM-MSGID)"),
        "{befehle:?}"
    );
}
