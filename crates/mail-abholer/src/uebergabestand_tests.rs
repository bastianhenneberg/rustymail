use super::*;
use crate::testpostfach::{Stoerung, Testpostfach};

fn mail(uid: u32) -> Eingangsmail {
    Eingangsmail {
        kennung: uid.to_string(),
        merkmal: format!("m{uid}"),
    }
}

fn stelle(marke: u32, offen: &[u32], bekannte: &[u32]) -> Eingangsstelle {
    Eingangsstelle {
        pfad: "INBOX".into(),
        bestand: Some(7),
        marke: Some(marke.to_string()),
        offen: offen.iter().map(|uid| mail(*uid)).collect(),
        bekannte: bekannte
            .iter()
            .map(|uid| (uid.to_string(), format!("m{uid}")))
            .collect(),
    }
}

fn uids(mails: &[Eingangsmail]) -> Vec<u32> {
    mails.iter().map(|m| m.kennung.parse().unwrap()).collect()
}

#[test]
fn der_stand_uebersteht_den_weg_ueber_den_server() {
    // 3 fehlt im Eingang, 6 ist erledigt, 9 unterwegs.
    let alt = stelle(10, &[2, 4, 5, 7, 8, 9], &[1, 6]);
    let stand = Uebergabestand::aus_stelle(&alt, |kennung| kennung == "9").unwrap();
    assert_eq!(stand.als_wert(), "bestand=7 bis=10 offen=2:5,7:8 unklar=9");
    assert_eq!(Uebergabestand::aus_wert(&stand.als_wert()), Some(stand));

    let leer = Uebergabestand::aus_stelle(&stelle(1, &[], &[]), |_| false).unwrap();
    assert_eq!(Uebergabestand::aus_wert(&leer.als_wert()), Some(leer));
    for kaputt in [
        "",
        "bestand=7",
        "bestand=7 bis=9 offen=2 unklar=",
        "bestand=7 bis=9 offen=",
    ] {
        assert_eq!(Uebergabestand::aus_wert(kaputt), None, "{kaputt}");
    }
}

/// Tausende offene nach einem langen Ausfall passen in eine Zeile.
#[test]
fn viele_offene_bleiben_klein() {
    let offen: Vec<u32> = (100..20_000).collect();
    let bekannte: Vec<u32> = (1..100).collect();
    let stand = Uebergabestand::aus_stelle(&stelle(20_000, &offen, &bekannte), |_| false).unwrap();
    assert_eq!(stand.offen, [(100, 19_999)]);
}

#[test]
fn ohne_uids_gibt_es_keinen_stand() {
    let mut jmap = stelle(3, &[], &[]);
    jmap.bestand = None;
    assert_eq!(Uebergabestand::aus_stelle(&jmap, |_| false), None);
    assert_eq!(
        Uebergabestand::aus_stelle(&Eingangsstelle::default(), |_| false),
        None
    );
}

#[test]
fn das_neue_geraet_holt_nur_nach_was_offen_blieb() {
    let alt = stelle(10, &[4, 5, 8, 9], &[1, 2, 6, 7]);
    let stand = Uebergabestand::aus_stelle(&alt, |kennung| kennung == "8").unwrap();
    // 11 und 12 sah das alte nie. 5 hat inzwischen jemand gelöscht.
    let mut neu = stelle(13, &[], &[1, 2, 4, 6, 7, 8, 9, 11, 12]);
    let unklare = anwenden(&stand, &mut neu).unwrap();
    assert_eq!(uids(&neu.offen), [4, 9, 11, 12]);
    assert_eq!(uids(&unklare), [8]);
    let mut erledigt: Vec<u32> = neu.bekannte.keys().map(|k| k.parse().unwrap()).collect();
    erledigt.sort_unstable();
    assert_eq!(erledigt, [1, 2, 6, 7, 8]);
    assert_eq!(neu.offen[0].merkmal, "m4");
}

#[test]
fn ein_stand_zu_anderen_uids_gilt_nicht() {
    let mut stand = Uebergabestand::aus_stelle(&stelle(3, &[], &[1]), |_| false).unwrap();
    stand.bestand = 8;
    let mut neu = stelle(9, &[], &[1, 5]);
    let vorher = neu.clone();
    assert_eq!(anwenden(&stand, &mut neu), None);
    assert_eq!(neu, vorher);
}

/// B übernahm von A und kam nicht dazu, selbst etwas abzuholen. Dann gilt für
/// C, was A hinterließ.
#[tokio::test]
async fn der_juengste_vorgaenger_mit_stand_gilt() {
    let post = Testpostfach::neu();
    let vorgaenger = ["b".to_owned(), "a".to_owned()];
    let erbe_von =
        async |stelle: &mut Eingangsstelle| erben(&post, &vorgaenger, stelle).await.unwrap();
    let mut neu = stelle(6, &[], &[1, 2, 3, 4, 5]);
    assert_eq!(erbe_von(&mut neu).await, Erbe::KeinStand);

    let von_a = Uebergabestand::aus_stelle(&stelle(4, &[], &[1, 2, 3]), |_| false).unwrap();
    hinterlegen(&post, "a", &von_a).await.unwrap();
    let nachgeholt = |offen| Erbe::Stand {
        offen,
        unklare: Vec::new(),
    };
    assert_eq!(erbe_von(&mut neu.clone()).await, nachgeholt(2));

    let von_b = Uebergabestand::aus_stelle(&stelle(5, &[], &[1, 2, 3, 4]), |_| false).unwrap();
    hinterlegen(&post, "b", &von_b).await.unwrap();
    assert_eq!(erbe_von(&mut neu).await, nachgeholt(1));
    assert_eq!(uids(&neu.offen), [5]);
}

#[tokio::test]
async fn nur_wer_abgeloest_wurde_hinterlaesst_etwas() {
    let post = Testpostfach::neu();
    let stand = Uebergabestand::aus_stelle(&stelle(4, &[], &[1]), |_| false).unwrap();
    let da = async || post.account_metadata("stand-a").await.unwrap() != AccountMetadata::Empty;
    hinterlegen(&post, "a", &stand).await.unwrap();
    // Abgeschaltet: Niemand erbt.
    abgeben(&post, "a", Some(&stand)).await.unwrap();
    assert!(!da().await);
    post.set_account_metadata("abholer", Some("kennung=b"))
        .await
        .unwrap();
    abgeben(&post, "a", Some(&stand)).await.unwrap();
    assert!(da().await);
}

#[tokio::test]
async fn eine_stoerung_ist_nicht_kein_stand() {
    let post = Testpostfach::neu();
    post.stoeren(Stoerung::BleibtWeg);
    let _ = post.set_account_metadata("x", None).await;
    let mut neu = stelle(3, &[], &[1]);
    assert!(erben(&post, &["a".to_owned()], &mut neu).await.is_err());
    assert_eq!(neu, stelle(3, &[], &[1]));
    let boese = "a) NIL\r\nx".to_owned();
    assert!(loeschen(&post, &boese).await.is_err());
}
