use super::*;
use crate::testpostfach::{Stoerung, Testpostfach};

fn neue(geraet: &str) -> Marke {
    Marke {
        kennung: format!("k-{geraet}"),
        geraet: geraet.into(),
        kanal: "mail".into(),
        seit: 1_797_000_000_000,
    }
}

#[tokio::test]
async fn einschalten_abschalten_und_nicht_von_selbst_wieder_an() {
    let post = Testpostfach::neu();
    assert_eq!(stand(&post).await.unwrap(), Markenstand::Aus);
    let marke = neue("Büro \"1\" = 100%");
    let ergebnis = setzen(&post, marke.clone(), false).await.unwrap();
    assert_eq!(ergebnis, Einschaltung::An(marke.clone()));
    assert!(gilt(&post, Some(&marke.kennung)).await.unwrap());

    post.kontonotiz_setzen(SCHLUESSEL, None).await.unwrap();
    assert!(!gilt(&post, Some(&marke.kennung)).await.unwrap());
    assert_eq!(stand(&post).await.unwrap(), Markenstand::Aus);
}

#[tokio::test]
async fn eine_vorhandene_marke_bricht_ab_und_uebernehmen_ersetzt_sie() {
    let post = Testpostfach::neu();
    setzen(&post, neue("laptop"), false).await.unwrap();
    assert_eq!(
        setzen(&post, neue("codingmachine"), false).await.unwrap(),
        Einschaltung::Belegt(neue("laptop"))
    );
    assert!(gilt(&post, Some("k-laptop")).await.unwrap(), "unberührt");

    let ergebnis = setzen(&post, neue("codingmachine"), true).await.unwrap();
    assert_eq!(ergebnis, Einschaltung::An(neue("codingmachine")));
    assert!(!gilt(&post, Some("k-laptop")).await.unwrap(), "hört auf");
}

/// Beide sahen „aus", das andere schrieb nach diesem, aber vor dem Nachlesen.
#[tokio::test]
async fn wer_ueberschrieben_wurde_tritt_zurueck() {
    let post = Testpostfach::neu();
    post.notiz_danach(als_wert(&neue("laptop")));
    assert_eq!(
        setzen(&post, neue("codingmachine"), false).await.unwrap(),
        Einschaltung::Belegt(neue("laptop"))
    );
    assert_eq!(
        stand(&post).await.unwrap(),
        Markenstand::An(neue("laptop")),
        "die fremde bleibt stehen"
    );
}

#[tokio::test]
async fn ohne_metadata_gibt_es_keine_marke_und_abholen_ist_erlaubt() {
    let mut post = Testpostfach::neu();
    post.kann_notizen = false;
    assert_eq!(stand(&post).await.unwrap(), Markenstand::Unbekannt);
    assert_eq!(
        setzen(&post, neue("laptop"), true).await.unwrap(),
        Einschaltung::OhneMarke
    );
    for kennung in [None, Some("k-laptop")] {
        assert!(gilt(&post, kennung).await.unwrap());
    }
}

/// Nicht erreichbar ist nicht „kann nicht": Sonst holte bei jeder Störung
/// jedes Gerät ab.
#[tokio::test]
async fn ohne_server_gibt_es_einen_fehler() {
    let post = Testpostfach::neu();
    post.stoeren(Stoerung::BleibtWeg);
    assert!(setzen(&post, neue("laptop"), false).await.is_err());
    assert!(matches!(
        gilt(&post, None).await,
        Err(Fehler::NichtErreichbar { .. })
    ));
}

#[tokio::test]
async fn ein_abbruch_beim_schreiben_hinterlaesst_keine_marke() {
    let post = Testpostfach::neu();
    post.stoeren(Stoerung::ReisstNachher);
    assert!(setzen(&post, neue("laptop"), false).await.is_err());
    assert_eq!(stand(&post).await.unwrap(), Markenstand::Aus);
}

#[test]
fn eine_unlesbare_marke_ist_trotzdem_eine() {
    assert_eq!(aus_wert("v9 anders").kennung, "");
    assert_eq!(auspacken("a%2"), "a%2");
    assert_eq!(auspacken("%zz%C3%BC"), "%zzü");
}

#[test]
fn namen_ohne_umbruch_und_nicht_zu_lang() {
    assert_eq!(name_pruefen("Gerät", " laptop ").unwrap(), "laptop");
    for schlecht in ["", "  ", "a\r\nb", &"x".repeat(65)] {
        assert!(name_pruefen("Gerät", schlecht).is_err(), "{schlecht:?}");
    }
}
