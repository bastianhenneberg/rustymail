//! Der Zugang gegen ein gespieltes nanohive. Die Attrappe prüft dabei jede
//! Anfrage gegen `spec/openapi.json`.

use nanohive_zugang::attrappe::{Attrappe, SCHLUESSEL, Stoerung, vorschlag};
use nanohive_zugang::{Ort, Schluessel, Zugang, Zugangsfehler};
use serde_json::json;

fn zugang(ort: &Ort) -> Zugang {
    Zugang::neu(ort, Schluessel::neu(SCHLUESSEL).unwrap()).unwrap()
}

/// Dasselbe über beide Wege.
async fn rundgang(nanohive: Attrappe) {
    let id = nanohive.vorschlagen(vorschlag("abteilung", "Ja"));
    nanohive.blieb_liegen(json!({
        "channel": "mail", "account": "abteilung", "message": "77aa", "about": null,
        "state": "refused", "reason": "zu groß", "tries": 0, "received_at": "2026-12-21T08:00:00Z",
    }));
    let zugang = zugang(&nanohive.ort);
    let ich = zugang.ich().await.unwrap();
    assert!(ich.darf("read") && ich.darf("refuse") && !ich.darf("approve"));
    assert_eq!(zugang.ohne_antwort().await.unwrap().len(), 1);
    let wartende = zugang.wartende().await.unwrap();
    assert_eq!(wartende.len(), 1);
    assert!(wartende[0].pruefsumme_stimmt());

    let danach = zugang.ablehnen(&wartende[0]).await.unwrap();
    assert_eq!(
        (danach.id.as_str(), danach.state.as_str()),
        (id.as_str(), "refused")
    );
    assert!(zugang.wartende().await.unwrap().is_empty());
    assert_eq!(zugang.alle().await.unwrap().len(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn ueber_den_unix_socket() {
    let ordner = tempfile::tempdir().unwrap();
    rundgang(Attrappe::auf_socket(&ordner.path().join("nanohive.sock")).await).await;
}

#[tokio::test]
async fn ueber_den_lokalen_port() {
    rundgang(Attrappe::auf_tcp().await).await;
}

#[tokio::test]
async fn fehler_sagen_ob_etwas_ankam() {
    let mut nanohive = Attrappe::auf_tcp().await;
    let id = nanohive.vorschlagen(vorschlag("abteilung", "Ja"));
    let zugang = zugang(&nanohive.ort);
    let einer = zugang.wartende().await.unwrap().remove(0);

    nanohive.stoeren("/me", Stoerung::Status(500));
    assert_eq!(
        zugang.ich().await,
        Err(Zugangsfehler::Abgewiesen {
            status: 500,
            grund: "it is broken".into()
        })
    );
    nanohive.stoeren("/me", Stoerung::Unsinn);
    let unsinn = zugang.ich().await;
    assert!(matches!(unsinn, Err(Zugangsfehler::Unverstaendlich(_))));

    nanohive.stoeren("/decision", Stoerung::AbbruchNachher);
    let verloren = zugang.ablehnen(&einer).await;
    assert!(
        matches!(verloren, Err(Zugangsfehler::Verloren(_))),
        "{verloren:?}"
    );
    assert_eq!(nanohive.stand(&id), "refused", "sie kam aber an");

    nanohive.beenden().await;
    let weg = zugang.wartende().await;
    assert!(matches!(weg, Err(Zugangsfehler::NichtDa(_))), "{weg:?}");
}

#[tokio::test]
async fn der_schluessel_wird_verlangt_und_nie_ausgegeben() {
    let nanohive = Attrappe::auf_tcp().await;
    let fremder = Zugang::neu(&nanohive.ort, Schluessel::neu("nh_falsch").unwrap()).unwrap();
    let abgewiesen = fremder.wartende().await.unwrap_err();
    assert!(matches!(
        abgewiesen,
        Zugangsfehler::Abgewiesen { status: 401, .. }
    ));
    assert!(!format!("{abgewiesen:?} {abgewiesen} {fremder:?}").contains("falsch"));

    for keiner in ["", "  ", "zwei\nzeilen"] {
        assert_eq!(
            Schluessel::neu(keiner).unwrap_err(),
            Zugangsfehler::Schluessel
        );
    }
}

/// Eine Id aus der Antwort landet im Pfad der nächsten Anfrage.
#[tokio::test]
async fn eine_seltsame_id_fuehrt_nirgendwohin() {
    let nanohive = Attrappe::auf_tcp().await;
    nanohive.vorschlagen(vorschlag("abteilung", "Ja"));
    let zugang = zugang(&nanohive.ort);
    let mut einer = zugang.wartende().await.unwrap().remove(0);
    let bisher = nanohive.anfragen().len();
    for id in ["", "../../agents", "x?y=", "a/b"] {
        einer.id = id.into();
        let ergebnis = zugang.ablehnen(&einer).await;
        assert!(
            matches!(ergebnis, Err(Zugangsfehler::Unverstaendlich(_))),
            "{id}"
        );
    }
    assert_eq!(nanohive.anfragen().len(), bisher);
}
