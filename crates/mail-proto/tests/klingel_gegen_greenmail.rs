//! IMAP IDLE gegen GreenMail: Die Klingel läutet, wenn ein anderes Gerät
//! etwas in den Eingang legt, und meldet eine tote Verbindung als Fehler
//! statt still weiterzuwarten.
//!
//! ```sh
//! cargo test -p mail-proto --features test-support --test klingel_gegen_greenmail -- --ignored --nocapture
//! ```

use std::time::{Duration, Instant};

use mail_proto::imap::ImapBackend;
use mail_proto::{Klingel, Kontobackend, Meldung, Protokollfehler, Verschluesselung, Zugang};

/// Benutzer `abgleich` — wie der Abgleich- und der Sitzungstest.
fn verbinden() -> ImapBackend {
    ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".to_owned(),
        port: 3993,
        benutzer: "abgleich".to_owned(),
        geheimnis: "geheim".to_owned(),
        verschluesselung: Verschluesselung::Tls,
        anmeldeart: mail_proto::Anmeldeart::Passwort,
        senden: None,
    })
}

fn rohnachricht(betreff: &str) -> String {
    format!(
        "From: absender@beispiel.de\r\nTo: abgleich@localhost\r\nSubject: {betreff}\r\n\
         Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n\r\nKlingeltest.\r\n"
    )
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn idle_laeutet_bei_neuer_post() {
    let backend = verbinden();
    let mut klingel = backend
        .klingel("INBOX")
        .await
        .expect("Klingel")
        .expect("GreenMail kann IDLE");

    // Ohne neue Post: still, und die Verbindung steht danach noch.
    let meldung = klingel
        .warten(Duration::from_millis(500))
        .await
        .expect("warten");
    assert_eq!(meldung, Meldung::Still);

    let geraet = verbinden();
    let warten = tokio::spawn(async move {
        let meldung = klingel.warten(Duration::from_secs(30)).await;
        (meldung, Instant::now(), klingel)
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let eingeliefert = Instant::now();
    geraet
        .anhaengen(
            "INBOX",
            rohnachricht("Klingelt es?").as_bytes(),
            1_765_706_400_000,
            &[],
        )
        .await
        .expect("einliefern");
    let (meldung, gelaeutet, mut klingel) = warten.await.expect("Aufgabe");
    assert_eq!(meldung.expect("warten"), Meldung::Geaendert);
    let dauer = gelaeutet.saturating_duration_since(eingeliefert);
    println!(
        "IDLE: geläutet {} ms nach dem Einliefern",
        dauer.as_millis()
    );
    assert!(dauer < Duration::from_secs(5), "{dauer:?}");

    // Nach dem Läuten wartet sie weiter — dieselbe Verbindung.
    let meldung = klingel
        .warten(Duration::from_millis(300))
        .await
        .expect("weiter warten");
    assert_eq!(meldung, Meldung::Still);
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn eine_tote_verbindung_ist_ein_fehler_und_nicht_stille() {
    let backend = verbinden();
    let mut klingel = backend
        .klingel_imap("INBOX")
        .await
        .expect("Klingel")
        .expect("GreenMail kann IDLE");
    klingel.kappen();
    let start = Instant::now();
    let fehler = klingel
        .warten(Duration::from_secs(30))
        .await
        .expect_err("gekappte Verbindung");
    assert!(
        matches!(fehler, Protokollfehler::NichtErreichbar(_)),
        "{fehler:?}"
    );
    // Nicht erst nach Ablauf der Wartezeit.
    assert!(start.elapsed() < Duration::from_secs(5));

    // Und danach ist sie verbraucht, statt so zu tun, als warte sie.
    assert!(klingel.warten(Duration::from_millis(100)).await.is_err());
}
