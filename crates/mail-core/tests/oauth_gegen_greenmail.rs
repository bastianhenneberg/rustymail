//! Ein im Browser angemeldetes Konto gegen GreenMail: lesen, senden, die
//! Klingel — mit XOAUTH2 in beide Richtungen.
//!
//! GreenMail nimmt als Token das Passwort des Nutzers. Der nachgeahmte
//! Anmeldedienst gibt also „geheim" als Zugriffstoken aus, und ein Token, das
//! anders heisst, ist für GreenMail so falsch wie ein abgelaufenes für Gmail.
//!
//! ```sh
//! cargo test -p mail-core --test oauth_gegen_greenmail -- --ignored --test-threads=1
//! ```

mod hilfe;

use std::time::Duration;

use hilfe::{Anmeldedienst, Aufbau, aufbau, tausch};
use mail_core::{Ereignis, Gesundheit, Schreibart, Sendeauftrag};
use serde_json::json;

const BENUTZER: &str = "abgleich";
const ADRESSE: &str = "abgleich@localhost";

async fn greenmail(erstes_token: &'static str) -> Aufbau {
    let dienst = Anmeldedienst::neu(move |formular| {
        if formular["grant_type"] == "refresh_token" {
            (200, json!({"access_token": "geheim", "expires_in": 3600}))
        } else {
            tausch(ADRESSE, erstes_token, "r1", 3600)
        }
    })
    .await;
    aufbau(dienst, Some(BENUTZER), 3993, 3465).await
}

async fn eingang(aufbau: &Aufbau, konto_id: &str) -> String {
    aufbau
        .kern
        .ordner(konto_id.to_owned())
        .await
        .expect("Ordner")
        .into_iter()
        .find(|ordner| ordner.pfad.eq_ignore_ascii_case("INBOX"))
        .expect("Eingang")
        .id
}

async fn senden(aufbau: &Aufbau, konto_id: &str, betreff: &str) {
    aufbau
        .kern
        .senden(Sendeauftrag {
            konto_id: konto_id.to_owned(),
            art: Schreibart::Neu,
            bezug_nachricht_id: None,
            an: ADRESSE.into(),
            kopie: String::new(),
            blindkopie: String::new(),
            betreff: betreff.into(),
            text: "über XOAUTH2".into(),
            dateien: Vec::new(),
        })
        .await
        .expect("gesendet");
}

async fn hat(aufbau: &Aufbau, ordner: &str, betreff: &str) -> bool {
    aufbau
        .kern
        .threads(ordner.to_owned(), None, 50)
        .await
        .expect("Liste")
        .zeilen
        .iter()
        .any(|zeile| zeile.betreff == betreff)
}

fn betreff(art: &str) -> String {
    let jetzt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr");
    format!("OAuth {art} {}", jetzt.as_nanos())
}

#[tokio::test]
#[ignore = "braucht GreenMail"]
async fn anmelden_senden_abgleichen() {
    let aufbau = greenmail("geheim").await;
    let fertig = aufbau.anmelden(None).await.expect("angemeldet");
    // `Gut` heisst: IMAP und SMTP haben das Token genommen.
    assert_eq!(fertig.gesundheit, Gesundheit::Gut);

    let betreff = betreff("senden");
    senden(&aufbau, &fertig.konto_id, &betreff).await;
    let eingang = eingang(&aufbau, &fertig.konto_id).await;
    let mut da = false;
    for _ in 0..20 {
        aufbau
            .kern
            .abgleichen(eingang.clone())
            .await
            .expect("Abgleich");
        da = hat(&aufbau, &eingang, &betreff).await;
        if da {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(da, "die eigene Mail kam nicht an");
    assert_eq!(aufbau.dienst.anzahl("refresh_token"), 0);
    // Die Kopie legt der Anbieter ab, nicht die App — also auch keine
    // Störung über einen fehlenden Ordner „Gesendet".
    assert!(
        !aufbau
            .merker
            .0
            .lock()
            .expect("Merker")
            .iter()
            .any(|ereignis| matches!(ereignis, Ereignis::Stoerung { .. }))
    );
}

#[tokio::test]
#[ignore = "braucht GreenMail"]
async fn ein_vorzeitig_ungueltiges_token_wird_beim_anmelden_ersetzt() {
    let aufbau = greenmail("vorzeitig-ungueltig").await;
    let fertig = aufbau.anmelden(None).await.expect("angemeldet");
    assert_eq!(fertig.gesundheit, Gesundheit::Gut);
    assert_eq!(aufbau.dienst.anzahl("refresh_token"), 1);
}

#[tokio::test]
#[ignore = "braucht GreenMail"]
async fn nimmt_der_server_kein_token_wird_nicht_endlos_erneuert() {
    let aufbau = greenmail("falsch").await;
    aufbau.dienst.aendern(|formular| {
        if formular["grant_type"] == "refresh_token" {
            (
                200,
                json!({"access_token": "auch-falsch", "expires_in": 3600}),
            )
        } else {
            tausch(ADRESSE, "falsch", "r1", 3600)
        }
    });
    let fertig = aufbau.anmelden(None).await.expect("angemeldet");
    for _ in 0..3 {
        let gesundheit = aufbau
            .kern
            .verbindung_pruefen(fertig.konto_id.clone())
            .await
            .expect("Prüfung");
        // Kein „neu anmelden": Der Anbieter hat ja eben ein Token gegeben.
        assert!(
            matches!(gesundheit, Gesundheit::Kaputt { .. }),
            "{gesundheit:?}"
        );
    }
    assert_eq!(aufbau.dienst.anzahl("refresh_token"), 1);
}

#[tokio::test]
#[ignore = "braucht GreenMail"]
async fn neue_post_kommt_ueber_die_klingel() {
    let aufbau = greenmail("geheim").await;
    let fertig = aufbau.anmelden(None).await.expect("angemeldet");
    let eingang = eingang(&aufbau, &fertig.konto_id).await;
    // Takt von zehn Minuten: Was vorher ankommt, kam über IDLE.
    let beobachtung = aufbau
        .kern
        .clone()
        .beobachten_mit(fertig.konto_id.clone(), Duration::from_secs(600), true)
        .await
        .expect("Beobachter");
    tokio::time::sleep(Duration::from_secs(3)).await;

    let betreff = betreff("klingel");
    senden(&aufbau, &fertig.konto_id, &betreff).await;
    let mut da = false;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        da = hat(&aufbau, &eingang, &betreff).await;
        if da {
            break;
        }
    }
    beobachtung.beenden();
    assert!(da, "die Klingel hat nicht geläutet");
}
