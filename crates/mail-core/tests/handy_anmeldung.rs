//! Der Weg der Handys durch die Browser-Anmeldung: Lauscher aus dem Kern
//! (`Rueckweg`), nachgeahmter Anbieter über `testanbieter.json` — so, wie der
//! Testbau der Android- und der iOS-App ihn benutzt. Ohne Netz und ohne
//! Postfach (Port 1 ist zu).

mod hilfe;

use std::sync::Arc;

use hilfe::{Anmeldedienst, Merker, Taschentresor, tausch};
use mail_core::{Anbieter, Einrichtung, Kern, Rueckweg};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const ADRESSE: &str = "ich@outlook.example";
const ZURUECK: &str = "de.rustymail.app.testserver://anmeldung";

fn kern(verzeichnis: &tempfile::TempDir) -> Arc<Kern> {
    Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Taschentresor::default()),
        Arc::new(Merker::default()),
    )
    .expect("Kern")
}

/// Was der Browser tut: der Umleitung folgen, bis zum Lauscher.
async fn browser_kommt_zurueck(port: u16, abfrage: &str) -> String {
    let mut strom = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("Verbindung");
    strom
        .write_all(format!("GET /?{abfrage} HTTP/1.1\r\nhost: localhost\r\n\r\n").as_bytes())
        .await
        .expect("Anfrage");
    let mut antwort = String::new();
    strom.read_to_string(&mut antwort).await.expect("Antwort");
    antwort
}

#[tokio::test]
async fn microsoft_auf_dem_handy_mit_dem_testanbieter_aus_der_datei() {
    let dienst = Anmeldedienst::neu(|_| tausch(ADRESSE, "z1", "r1", 3600)).await;
    let basis = dienst.adresse.trim_end_matches("/token").to_owned();
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    std::fs::write(
        verzeichnis.path().join("testanbieter.json"),
        format!(
            r#"{{"dienst": "{basis}", "imap": ["localhost", 1], "smtp": ["localhost", 1],
                "benutzer": "original"}}"#
        ),
    )
    .expect("Datei");
    let kern = kern(&verzeichnis);

    let rueckweg = Rueckweg::oeffnen(Some(ZURUECK.into())).expect("Rückweg");
    let port = rueckweg.port();
    let beginn = kern
        .anmeldung_beginnen(
            Anbieter::Microsoft,
            rueckweg.umleitung(Anbieter::Microsoft),
            None,
        )
        .await
        .expect("begonnen");
    assert!(
        beginn.adresse.starts_with(&format!("{basis}/anmelden?")),
        "{}",
        beginn.adresse
    );
    assert!(
        beginn
            .adresse
            .contains(&format!("redirect_uri=http%3A%2F%2Flocalhost%3A{port}")),
        "{}",
        beginn.adresse
    );

    let warten = tokio::spawn({
        let (rueckweg, beginn) = (rueckweg.clone(), beginn.clone());
        async move { rueckweg.warten(beginn).await }
    });
    let antwort =
        browser_kommt_zurueck(port, &format!("code=4%2Fc&state={}", beginn.kennung)).await;
    assert!(
        antwort.contains(&format!("location: {ZURUECK}\r\n")),
        "{antwort}"
    );
    let rueckkehr = warten.await.expect("Aufgabe").expect("Rückkehr");

    let fertig = kern
        .anmeldung_abschliessen(rueckkehr)
        .await
        .expect("angemeldet");
    assert!(fertig.neu);
    {
        let anfragen = dienst.anfragen.lock().expect("Anfragen");
        assert_eq!(
            anfragen[0]["redirect_uri"],
            format!("http://localhost:{port}")
        );
        assert_eq!(anfragen[0]["client_id"], "test-kennung");
    }
    let konto = kern
        .konto_einstellungen(fertig.konto_id)
        .await
        .expect("Konto");
    assert_eq!(konto.adresse, ADRESSE);
    assert_eq!(konto.verbindung.anbieter, Some(Anbieter::Microsoft));
    assert_eq!(konto.verbindung.benutzer, "original");
    assert_eq!(konto.verbindung.host, "localhost");
}

#[tokio::test]
async fn ohne_datei_bleibt_der_echte_anbieter() {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let kern = kern(&verzeichnis);
    let rueckweg = Rueckweg::oeffnen(None).expect("Rückweg");
    let beginn = kern
        .anmeldung_beginnen(
            Anbieter::Microsoft,
            rueckweg.umleitung(Anbieter::Microsoft),
            None,
        )
        .await
        .expect("begonnen");
    assert!(
        beginn
            .adresse
            .starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?"),
        "{}",
        beginn.adresse
    );
}

/// Der iOS-Oberflächentest kommt nicht ins Datenverzeichnis der App; er gibt
/// die Angaben über `launchEnvironment` (`RUSTYMAIL_TESTANBIETER`) mit.
#[tokio::test]
async fn die_angaben_duerfen_auch_aus_der_umgebung_kommen() {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let kern = kern(&verzeichnis);
    kern.testanbieter_aus(
        verzeichnis.path(),
        Some(
            r#"{"dienst": "http://127.0.0.1:4790", "imap": ["127.0.0.1", 3993],
                "smtp": ["127.0.0.1", 3465], "benutzer": null}"#
                .into(),
        ),
    );
    let beginn = kern
        .anmeldung_beginnen(Anbieter::Google, "http://127.0.0.1:1".into(), None)
        .await
        .expect("begonnen");
    assert!(
        beginn
            .adresse
            .starts_with("http://127.0.0.1:4790/anmelden?"),
        "{}",
        beginn.adresse
    );
}
