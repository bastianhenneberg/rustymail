use std::sync::Arc;

use super::*;
use crate::postfach::Eingangsort;
use crate::testpostfach::Testpostfach;

fn anschluss(postfach: Testpostfach) -> Anschluss {
    Anschluss {
        backend: Arc::new(postfach),
        eingang: Eingangsort::Inbox,
    }
}

fn wunsch(geraet: &str) -> Wunsch<'_> {
    Wunsch {
        geraet,
        kanal: "mail",
        eigene: None,
        uebernehmen: false,
        ohne_marke: false,
        vorhandene: false,
    }
}

async fn an(anschluss: &Anschluss, wunsch: Wunsch<'_>) -> Result<Eingeschaltet, Fehlschlag> {
    einschalten(anschluss, wunsch, |_| Ok::<_, String>(())).await
}

async fn kennung(anschluss: &Anschluss) -> Option<String> {
    match marke::stand(&*anschluss.backend).await.unwrap() {
        Markenstand::An(marke) => Some(marke.kennung),
        _ => None,
    }
}

#[tokio::test]
async fn uebernehmen_nennt_das_vorige_geraet_und_wartet() {
    let konto = anschluss(Testpostfach::neu());
    let laptop = an(&konto, wunsch("laptop")).await.unwrap();
    assert!(laptop.marke.is_some() && laptop.uebernahme.is_none());

    assert!(matches!(
        an(&konto, wunsch("desktop")).await,
        Err(Fehlschlag::Belegt(fremde)) if fremde.geraet == "laptop"
    ));
    assert_eq!(kennung(&konto).await, laptop.marke, "nichts geändert");

    let vorher = jetzt_ms();
    let desktop = Wunsch {
        uebernehmen: true,
        ..wunsch("desktop")
    };
    let desktop = an(&konto, desktop).await.unwrap();
    let uebernahme = desktop.uebernahme.unwrap();
    assert_eq!(uebernahme.geraet, "laptop");
    assert_eq!(uebernahme.erbt, Some(vec![laptop.marke.unwrap()]));
    assert!(uebernahme.ab >= vorher + UEBERNAHME_WARTET.as_millis() as i64);
    assert_eq!(kennung(&konto).await, desktop.marke);
}

#[tokio::test]
async fn ohne_marke_nur_wenn_ein_mensch_es_bestaetigt() {
    let mut postfach = Testpostfach::neu();
    postfach.kann_notizen = false;
    let konto = anschluss(postfach);
    assert_eq!(
        an(&konto, wunsch("laptop")).await,
        Err(Fehlschlag::OhneMarke)
    );
    let bestaetigt = Wunsch {
        ohne_marke: true,
        ..wunsch("laptop")
    };
    assert_eq!(an(&konto, bestaetigt).await.unwrap().marke, None);
}

#[tokio::test]
async fn misslingt_das_speichern_geht_nur_eine_frische_marke_wieder_weg() {
    let voll = |_: &Eingeschaltet| Err("Platte voll");
    let konto = anschluss(Testpostfach::neu());
    assert_eq!(
        einschalten(&konto, wunsch("laptop"), voll).await,
        Err(Fehlschlag::Zurueckgenommen {
            grund: "Platte voll".into(),
            rest: None
        })
    );
    assert_eq!(kennung(&konto).await, None);

    let laptop = an(&konto, wunsch("laptop")).await.unwrap().marke;
    let uebernehmen = Wunsch {
        uebernehmen: true,
        ..wunsch("desktop")
    };
    assert!(matches!(
        einschalten(&konto, uebernehmen, voll).await,
        Err(Fehlschlag::Angefangen { .. })
    ));
    let jetzt = kennung(&konto).await;
    assert!(
        jetzt.is_some() && jetzt != laptop,
        "sie nennt den Vorgänger"
    );
}

#[tokio::test]
async fn ausschalten_nimmt_nur_die_eigene_marke_weg() {
    let konto = anschluss(Testpostfach::neu());
    let marke = an(&konto, wunsch("laptop")).await.unwrap().marke.unwrap();
    ausschalten(&*konto.backend, "fremd").await.unwrap();
    assert_eq!(kennung(&konto).await.as_ref(), Some(&marke));
    ausschalten(&*konto.backend, &marke).await.unwrap();
    assert_eq!(kennung(&konto).await, None);
}
