//! Bilder eines freigegebenen Absenders, über den ganzen Weg: SMTP, IMAP,
//! Abgleich, Gespräch, Bilderstand, Abruf (#11657).
//!
//! Eigener Benutzer, den GreenMail beim ersten SMTP-Empfang selbst anlegt
//! (Passwort ist die Adresse) — siehe `gesendet_gegen_greenmail.rs`.
//!
//! ```sh
//! cargo test -p mail-core --test bilderfreigabe_gegen_greenmail -- --ignored
//! ```

mod hilfe;

use std::sync::{Arc, Mutex};

use hilfe::{Merker, Taschentresor};
use mail_core::{
    Bilderfreigabe, Einrichtung, Kern, Kontoentwurf, Protokoll, Verbindungsdaten, Verschluesselung,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const ADRESSE: &str = "bilderprobe@localhost";
const SHOP: &str = "shop@beispiel.example";

async fn einliefern(mail: &str) {
    let strom = TcpStream::connect(("127.0.0.1", 3025)).await.expect("SMTP");
    let (lesen, mut schreiben) = strom.into_split();
    let mut zeilen = BufReader::new(lesen).lines();
    let befehle = [
        String::new(),
        "HELO test\r\n".to_owned(),
        "MAIL FROM:<irgendwer@x.example>\r\n".to_owned(),
        format!("RCPT TO:<{ADRESSE}>\r\n"),
        "DATA\r\n".to_owned(),
        format!("{mail}\r\n.\r\n"),
        "QUIT\r\n".to_owned(),
    ];
    for befehl in befehle {
        schreiben.write_all(befehl.as_bytes()).await.expect("SMTP");
        let zeile = zeilen.next_line().await.expect("SMTP").expect("Antwort");
        assert!(zeile.starts_with(['2', '3']), "SMTP: {zeile}");
    }
}

/// Ein fremder Server, der mitschreibt, welches Bild jemand geholt hat.
async fn bilderserver() -> (String, Arc<Mutex<Vec<String>>>) {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let adresse = format!("http://{}", lauscher.local_addr().expect("Adresse"));
    let geholt: Arc<Mutex<Vec<String>>> = Arc::default();
    let merken = geholt.clone();
    tokio::spawn(async move {
        while let Ok((mut strom, _)) = lauscher.accept().await {
            let mut puffer = [0u8; 2048];
            let gelesen = strom.read(&mut puffer).await.unwrap_or(0);
            let anfrage = String::from_utf8_lossy(&puffer[..gelesen]).into_owned();
            let pfad = anfrage.split(' ').nth(1).unwrap_or_default().to_owned();
            merken.lock().unwrap().push(pfad);
            let antwort = "HTTP/1.1 200 OK\r\nContent-Type: image/gif\r\n\
                           Content-Length: 6\r\nConnection: close\r\n\r\nGIF89a";
            strom.write_all(antwort.as_bytes()).await.ok();
        }
    });
    (adresse, geholt)
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn die_echte_mail_laedt_sofort_die_gefaelschte_nicht() {
    let (server, geholt) = bilderserver().await;
    // Jeder Lauf erkennt seine eigenen Mails am Betreff.
    let lauf = uuid::Uuid::new_v4().simple().to_string();
    for (art, pruefung) in [
        ("echt", "dkim=pass header.d=beispiel.example; dmarc=pass"),
        ("falsch", "dkim=fail header.d=beispiel.example; dmarc=fail"),
    ] {
        einliefern(&format!(
            "Authentication-Results: mx.localhost; {pruefung}\r\n\
             From: Shop <{SHOP}>\r\nTo: {ADRESSE}\r\nSubject: {art} {lauf}\r\n\
             Message-ID: <{art}.{lauf}@beispiel.example>\r\n\
             Date: Sat, 19 Dec 2026 10:00:00 +0000\r\n\
             MIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
             <p>Angebote</p><img src=\"{server}/{art}.gif\">"
        ))
        .await;
    }

    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let kern = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Taschentresor::default()),
        Arc::new(Merker::default()),
    )
    .expect("Kern");
    let konto = kern
        .konto_anlegen(Kontoentwurf {
            absendername: None,
            beschriftung: "Bilderprobe".into(),
            adresse: ADRESSE.into(),
            protokoll: Protokoll::Imap,
            verbindung: Verbindungsdaten {
                host: "localhost".into(),
                port: 3993,
                benutzer: ADRESSE.into(),
                verschluesselung: Verschluesselung::Tls,
                anmeldeart: mail_core::Anmeldeart::Passwort,
                anbieter: None,
                jmap_sitzung: None,
                smtp_host: None,
                smtp_port: None,
            },
            geheimnis: ADRESSE.into(),
        })
        .await
        .expect("anlegen");
    let eingang = format!("{konto}/INBOX");
    kern.ordner(konto).await.expect("Ordner");
    kern.abgleichen(eingang.clone()).await.expect("Abgleich");

    let mut ids = Vec::new();
    for art in ["echt", "falsch"] {
        let zeilen = kern
            .threads(eingang.clone(), None, 200)
            .await
            .expect("Liste")
            .zeilen;
        let zeile = zeilen
            .iter()
            .find(|zeile| zeile.betreff == format!("{art} {lauf}"))
            .expect("Mail in der Liste");
        let gespraech = kern
            .gespraech(eingang.clone(), zeile.thread_id.clone())
            .await
            .expect("Gespräch");
        ids.push(gespraech[0].id.clone());
    }

    // Was eine Oberfläche tut: laden, wo der Kern „sofort" sagt.
    let oeffnen = async || {
        let alle = kern.bilderstand(ids.clone()).await.expect("Stand");
        for (stand, art) in alle.iter().zip(["echt", "falsch"]) {
            assert_eq!(stand.absender, SHOP);
            if stand.freigabe == Bilderfreigabe::Sofort {
                let bild = kern.fremdes_bild(format!("{server}/{art}.gif")).await;
                assert_eq!(bild.expect("Bild").inhalt, b"GIF89a");
            }
        }
        alle.iter().map(|stand| stand.freigabe).collect::<Vec<_>>()
    };

    use Bilderfreigabe::{Keine, NichtBestaetigt, Sofort};
    assert_eq!(oeffnen().await, [Keine, Keine]);
    assert!(
        geholt.lock().unwrap().is_empty(),
        "ohne Freigabe kein Abruf"
    );

    kern.bilderfreigabe_setzen(SHOP.into())
        .await
        .expect("setzen");
    assert_eq!(oeffnen().await, [Sofort, NichtBestaetigt]);
    assert_eq!(*geholt.lock().unwrap(), ["/echt.gif"]);

    kern.bilderfreigabe_entfernen(SHOP.into())
        .await
        .expect("entfernen");
    assert_eq!(oeffnen().await, [Keine, Keine]);
    assert_eq!(*geholt.lock().unwrap(), ["/echt.gif"]);
}
