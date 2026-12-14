//! Die Browser-Anmeldung im Kern, gegen einen nachgeahmten Anmeldedienst —
//! ohne Netz und ohne Registrierung. Ein Postfach gibt es hier nicht: Die
//! Ports sind zu, und „nicht erreichbar" ist die erwartete Gesundheit.

mod hilfe;

use hilfe::{Anmeldedienst, Aufbau, aufbau, tausch};
use mail_core::{Anbieter, Ereignis, Fehler, Gesundheit};
use serde_json::json;

const ADRESSE: &str = "ich@gmail.example";

async fn angemeldet(gilt: u64) -> (Aufbau, String) {
    let dienst = Anmeldedienst::neu(move |_| tausch(ADRESSE, "z1", "r1", gilt)).await;
    // Port 1 ist zu: Der Verbindungsversuch scheitert sofort.
    let aufbau = aufbau(dienst, None, 1, 1).await;
    let fertig = aufbau.anmelden(None).await.expect("angemeldet");
    assert!(fertig.neu);
    (aufbau, fertig.konto_id)
}

#[tokio::test]
async fn ohne_registrierung_erklaert_der_kern_statt_zu_brechen() {
    let dienst = Anmeldedienst::neu(|_| (500, json!({}))).await;
    let aufbau = aufbau(dienst, None, 1, 1).await;
    aufbau
        .kern
        .anbieter_ersetzen(Anbieter::Microsoft, |profil| profil.oauth.kennung.clear())
        .expect("Ersatz");

    let fehler = aufbau
        .kern
        .anmeldung_beginnen(Anbieter::Microsoft, "http://localhost:1".into(), None)
        .await
        .expect_err("ohne Kennung geht es nicht");

    assert!(matches!(&fehler, Fehler::Eingabe { grund } if grund.contains("Microsoft")));
}

#[tokio::test]
async fn der_tausch_traegt_verifizierer_und_umleitung_und_das_konto_entsteht() {
    let (aufbau, konto_id) = angemeldet(3600).await;

    {
        let anfragen = aufbau.dienst.anfragen.lock().expect("Anfragen");
        let tausch = &anfragen[0];
        assert_eq!(tausch["grant_type"], "authorization_code");
        assert_eq!(tausch["code"], "4/code");
        assert_eq!(tausch["redirect_uri"], "http://127.0.0.1:4711");
        assert_eq!(tausch["client_id"], "test-kennung");
        assert_eq!(tausch["client_secret"], "test-geheimnis");
        assert_eq!(tausch["code_verifier"].len(), 43);
    }

    let konto = aufbau
        .kern
        .konto_einstellungen(konto_id)
        .await
        .expect("Konto");
    assert_eq!(konto.adresse, ADRESSE);
    assert_eq!(konto.verbindung.benutzer, ADRESSE);
    assert_eq!(konto.verbindung.anbieter, Some(Anbieter::Google));
    // Im Tresor das Refresh-Token und nur das.
    assert_eq!(aufbau.tresor.inhalt(), ["r1"]);
}

#[tokio::test]
async fn kein_token_steht_in_den_dateien_des_kerns() {
    let dienst = Anmeldedienst::neu(|_| {
        tausch(
            ADRESSE,
            "ZUGRIFF-UNVERKENNBAR",
            "REFRESH-UNVERKENNBAR",
            3600,
        )
    })
    .await;
    let aufbau = aufbau(dienst, None, 1, 1).await;
    aufbau.anmelden(None).await.expect("angemeldet");

    let mut gelesen = 0;
    for datei in std::fs::read_dir(aufbau.verzeichnis.path()).expect("Verzeichnis") {
        let bytes = std::fs::read(datei.expect("Datei").path()).expect("lesbar");
        gelesen += bytes.len();
        let suche = b"UNVERKENNBAR";
        assert!(!bytes.windows(suche.len()).any(|stueck| stueck == suche));
    }
    assert!(gelesen > 0, "nichts geprüft");
}

#[tokio::test]
async fn eine_rueckkehr_mit_falschem_state_wird_abgelehnt() {
    let dienst = Anmeldedienst::neu(|_| tausch(ADRESSE, "z", "r", 3600)).await;
    let aufbau = aufbau(dienst, None, 1, 1).await;
    let beginn = aufbau
        .kern
        .anmeldung_beginnen(Anbieter::Google, "http://127.0.0.1:1".into(), None)
        .await
        .expect("Beginn");
    let abschliessen = |state: &str| {
        aufbau
            .kern
            .anmeldung_abschliessen(format!("http://127.0.0.1:1/?code=c&state={state}"))
    };

    let fehler = abschliessen("falsch").await.expect_err("fremd");
    assert!(matches!(fehler, Fehler::AnmeldungAbgelehnt { .. }));
    assert_eq!(aufbau.dienst.anzahl("authorization_code"), 0);

    // Die echte geht danach noch, aber nur einmal.
    abschliessen(&beginn.kennung).await.expect("die echte");
    abschliessen(&beginn.kennung).await.expect_err("verbraucht");
    assert_eq!(aufbau.dienst.anzahl("authorization_code"), 1);
}

#[tokio::test]
async fn ohne_den_haken_fuer_mails_entsteht_kein_konto() {
    let dienst = Anmeldedienst::neu(|_| {
        let (status, mut json) = tausch(ADRESSE, "z", "r", 3600);
        json["scope"] = json!("openid");
        (status, json)
    })
    .await;
    let aufbau = aufbau(dienst, None, 1, 1).await;

    let fehler = aufbau.anmelden(None).await.expect_err("nutzloses Token");

    assert!(fehler.to_string().contains("Haken"), "{fehler}");
    assert!(aufbau.kern.konten().await.expect("Konten").is_empty());
    assert!(aufbau.tresor.inhalt().is_empty());
}

#[tokio::test]
async fn ein_ablaufendes_token_wird_still_erneuert_und_das_neue_refresh_token_abgelegt() {
    // Gilt nur noch eine Sekunde, also kürzer als der Vorlauf.
    let (aufbau, konto_id) = angemeldet(1).await;
    // Die Prüfung nach dem Anmelden hat schon einmal erneuert.
    let vorher = aufbau.dienst.anzahl("refresh_token");
    assert_eq!(vorher, 1);
    aufbau.dienst.aendern(|formular| {
        assert_eq!(formular["refresh_token"], "r1");
        (
            200,
            json!({"access_token": "z2", "refresh_token": "r2", "expires_in": 3600}),
        )
    });

    for _ in 0..3 {
        let gesundheit = aufbau
            .kern
            .verbindung_pruefen(konto_id.clone())
            .await
            .expect("Prüfung");
        assert!(
            matches!(gesundheit, Gesundheit::Kaputt { .. }),
            "Port 1 ist zu"
        );
    }

    // Drei Prüfungen, eine Erneuerung: Das neue Token gilt eine Stunde.
    assert_eq!(aufbau.dienst.anzahl("refresh_token"), vorher + 1);
    assert_eq!(aufbau.tresor.inhalt(), ["r2"]);
}

#[tokio::test]
async fn gleichzeitige_anfragen_erneuern_nur_einmal() {
    let (aufbau, konto_id) = angemeldet(1).await;
    let vorher = aufbau.dienst.anzahl("refresh_token");
    aufbau
        .dienst
        .aendern(|_| (200, json!({"access_token": "z2", "expires_in": 3600})));

    let pruefen = || aufbau.kern.verbindung_pruefen(konto_id.clone());
    let _ = tokio::join!(pruefen(), pruefen(), pruefen(), pruefen());

    assert_eq!(aufbau.dienst.anzahl("refresh_token"), vorher + 1);
    // Kein neues Refresh-Token in der Antwort: Das alte bleibt.
    assert_eq!(aufbau.tresor.inhalt(), ["r1"]);
}

#[tokio::test]
async fn ein_widerruf_meldet_anmeldung_noetig_und_fragt_nicht_weiter() {
    let (aufbau, konto_id) = angemeldet(1).await;
    aufbau.dienst.aendern(|_| {
        (
            400,
            json!({"error": "invalid_grant", "error_description": "Token has been revoked."}),
        )
    });
    let vorher = aufbau.dienst.anzahl("refresh_token");

    for _ in 0..3 {
        let gesundheit = aufbau
            .kern
            .verbindung_pruefen(konto_id.clone())
            .await
            .expect("Prüfung");
        assert!(
            matches!(gesundheit, Gesundheit::AnmeldungNoetig { .. }),
            "{gesundheit:?}"
        );
    }

    assert_eq!(aufbau.dienst.anzahl("refresh_token"), vorher + 1);
    let konten = aufbau.kern.konten().await.expect("Konten");
    assert!(matches!(
        konten[0].gesundheit,
        Gesundheit::AnmeldungNoetig { .. }
    ));
    let gemeldet = aufbau
        .merker
        .0
        .lock()
        .expect("Merker")
        .iter()
        .filter(|ereignis| {
            matches!(
                ereignis,
                Ereignis::KontoZustand {
                    gesundheit: Gesundheit::AnmeldungNoetig { .. },
                    ..
                }
            )
        })
        .count();
    assert_eq!(gemeldet, 1);

    // Neu anmelden heilt dasselbe Konto, statt ein zweites anzulegen.
    aufbau.dienst.aendern(|_| tausch(ADRESSE, "z3", "r3", 3600));
    let fertig = aufbau
        .anmelden(Some(konto_id.clone()))
        .await
        .expect("neu angemeldet");
    assert_eq!(fertig.konto_id, konto_id);
    assert!(!fertig.neu);
    assert!(!matches!(
        fertig.gesundheit,
        Gesundheit::AnmeldungNoetig { .. }
    ));
    assert_eq!(aufbau.tresor.inhalt(), ["r3"]);
}

#[tokio::test]
async fn ein_schluckauf_des_anbieters_ist_kein_widerruf() {
    let (aufbau, konto_id) = angemeldet(1).await;
    aufbau.dienst.aendern(|_| (503, json!({})));

    let gesundheit = aufbau
        .kern
        .verbindung_pruefen(konto_id)
        .await
        .expect("Prüfung");

    assert!(
        matches!(gesundheit, Gesundheit::Kaputt { .. }),
        "{gesundheit:?}"
    );
}

#[tokio::test]
async fn neu_anmelden_mit_einem_anderen_konto_wird_abgelehnt() {
    let (aufbau, konto_id) = angemeldet(3600).await;
    aufbau
        .dienst
        .aendern(|_| tausch("andere@gmail.example", "z", "fremd", 3600));

    let fehler = aufbau
        .anmelden(Some(konto_id))
        .await
        .expect_err("fremdes Konto");

    assert!(matches!(fehler, Fehler::Eingabe { .. }), "{fehler:?}");
    assert_eq!(aufbau.tresor.inhalt(), ["r1"]);
}

#[tokio::test]
async fn dasselbe_konto_zweimal_hinzufuegen_gibt_kein_zweites() {
    let (aufbau, konto_id) = angemeldet(3600).await;
    let fertig = aufbau.anmelden(None).await.expect("noch einmal");
    assert_eq!(fertig.konto_id, konto_id);
    assert!(!fertig.neu);
    assert_eq!(aufbau.kern.konten().await.expect("Konten").len(), 1);
}

#[tokio::test]
async fn bearbeiten_laesst_anmeldung_und_server_stehen() {
    let (aufbau, konto_id) = angemeldet(3600).await;
    let vorher = aufbau
        .kern
        .konto_einstellungen(konto_id.clone())
        .await
        .expect("Konto");
    let mut verbindung = vorher.verbindung.clone();
    verbindung.host = "anderswo.example".into();
    verbindung.anbieter = None;

    aufbau
        .kern
        .konto_bearbeiten(
            konto_id.clone(),
            mail_core::Kontoaenderung {
                beschriftung: "Privat".into(),
                adresse: vorher.adresse,
                absendername: Some("Ich".into()),
                protokoll: vorher.protokoll,
                verbindung,
                geheimnis: Some("getippt".into()),
            },
        )
        .await
        .expect("bearbeitet");

    let nachher = aufbau
        .kern
        .konto_einstellungen(konto_id)
        .await
        .expect("Konto");
    assert_eq!(nachher.beschriftung, "Privat");
    assert_eq!(nachher.verbindung, vorher.verbindung);
    assert_eq!(aufbau.tresor.inhalt(), ["r1"]);
}

#[tokio::test]
async fn entfernen_raeumt_den_tresor() {
    let (aufbau, konto_id) = angemeldet(3600).await;
    aufbau
        .kern
        .konto_entfernen(konto_id)
        .await
        .expect("entfernt");
    assert!(aufbau.tresor.inhalt().is_empty());
}
