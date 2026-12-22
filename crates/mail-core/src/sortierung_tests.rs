use std::sync::Arc;

use mail_store::Nachrichtenzeile;

use super::*;
use crate::ereignis::{Ereignis, EreignisHoerer};
use crate::kern::Einrichtung;
use crate::tresor::Tresor;

struct Attrappe;

impl Tresor for Attrappe {
    fn lies(&self, _kennung: String) -> Ergebnis<Option<String>> {
        Ok(None)
    }
    fn schreib(&self, _kennung: String, _geheimnis: String) -> Ergebnis<()> {
        Ok(())
    }
    fn loesche(&self, _kennung: String) -> Ergebnis<()> {
        Ok(())
    }
}

impl EreignisHoerer for Attrappe {
    fn hoere(&self, _ereignis: Ereignis) {}
}

const EINGANG: &str = "k1/INBOX";
const GESENDET: &str = "k1/Sent";
const ICH: &str = "ich@beispiel.de";

fn oeffnen(verzeichnis: &tempfile::TempDir) -> Arc<Kern> {
    let kern = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Attrappe),
        Arc::new(Attrappe),
    )
    .expect("Kern");
    kern.postbuch.gesendet_merken("k1", GESENDET);
    kern
}

fn postfach() -> (Arc<Kern>, tempfile::TempDir) {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let kern = oeffnen(&verzeichnis);
    {
        let speicher = kern.speicher().expect("Speicher");
        speicher
            .konto_schreiben(&mail_store::KontoZeile {
                id: "k1".into(),
                beschriftung: "Ich".into(),
                adresse: ICH.into(),
                protokoll: "imap".into(),
                zugang_json: None,
                tresor_kennung: None,
                zuletzt_geprueft_am: None,
                gesundheit: None,
                absendername: None,
            })
            .expect("Konto");
        for (id, pfad) in [(EINGANG, "INBOX"), (GESENDET, "Sent")] {
            speicher
                .ordner_sichern(id, "k1", pfad, '/')
                .expect("Ordner");
        }
    }
    (kern, verzeichnis)
}

/// Eine gelesene Mail. `nummer` ist die Server-Kennung.
fn mail(ordner: &str, nummer: u32, thread: &str, am: i64, von: &str) -> Nachrichtenzeile {
    Nachrichtenzeile {
        id: format!("{ordner}/{nummer}"),
        konto_id: "k1".into(),
        ordner_id: ordner.into(),
        server_kennung: nummer.to_string(),
        message_id: Some(format!("{nummer}@{ordner}")),
        thread_schluessel: thread.into(),
        betreff: format!("Betreff {thread}"),
        betreff_normalisiert: String::new(),
        von_name: (!von.contains('@')).then(|| von.to_owned()),
        von_adresse: if von.contains('@') {
            von.to_owned()
        } else {
            format!("{}@x.de", von.to_lowercase().replace([' ', ','], ""))
        },
        gesendet_am: am,
        groesse: 1,
        flaggen: String::new(),
        gelesen: true,
        markiert: false,
        hat_anhang: false,
        empfaenger: Some("[[],[]]".into()),
    }
}

fn ablegen(kern: &Kern, mails: &[Nachrichtenzeile]) {
    kern.speicher()
        .expect("Speicher")
        .nachrichten_schreiben(mails)
        .expect("schreiben");
}

/// Blättert die ganze Liste durch, `seite` Zeilen auf einmal.
async fn alle(kern: &Kern, ordner: &str, filter: Listenfilter, seite: u32) -> Vec<String> {
    let mut threads = Vec::new();
    let mut marke = None;
    loop {
        let stand = kern
            .gespraechsliste(ordner.into(), filter, marke, seite, None)
            .await
            .expect("Liste");
        assert!(stand.zeilen.len() <= seite as usize);
        threads.extend(stand.zeilen.into_iter().map(|zeile| zeile.thread_id));
        marke = stand.weitere_marke;
        if marke.is_none() {
            return threads;
        }
    }
}

async fn setzen(kern: &Kern, ordner: &str, sortierung: Sortierung) {
    kern.sortierung_setzen(ordner.into(), sortierung)
        .await
        .expect("merken");
}

#[tokio::test]
async fn aelteste_zuerst_beginnt_mit_der_aeltesten_des_ordners() {
    let (kern, _ordner) = postfach();
    let mails: Vec<_> = (1..=250)
        .map(|n| mail(EINGANG, n, &format!("t{n:03}"), i64::from(n) * 10, "Eva"))
        .collect();
    ablegen(&kern, &mails);
    setzen(&kern, EINGANG, Sortierung::AeltesteZuerst).await;

    let seite = kern
        .gespraechsliste(EINGANG.into(), Listenfilter::Alle, None, 3, None)
        .await
        .expect("Liste");
    let erste: Vec<_> = seite.zeilen.iter().map(|z| z.thread_id.as_str()).collect();
    assert_eq!(
        erste,
        ["t001", "t002", "t003"],
        "nicht die der neuesten Seite"
    );

    let soll: Vec<String> = (1..=250).map(|n| format!("t{n:03}")).collect();
    assert_eq!(alle(&kern, EINGANG, Listenfilter::Alle, 100).await, soll);
}

/// Ein Rundlauf des Servers schreibt leicht zehn Mails in derselben Sekunde.
#[tokio::test]
async fn gleiche_zeit_an_der_seitengrenze_verliert_nichts() {
    let (kern, _ordner) = postfach();
    let mails: Vec<_> = (1..=7)
        .map(|n| mail(EINGANG, n, &format!("t{n}"), 1_000, "Eva"))
        .collect();
    ablegen(&kern, &mails);
    for sortierung in [
        Sortierung::NeuesteZuerst,
        Sortierung::AeltesteZuerst,
        Sortierung::Absender,
    ] {
        setzen(&kern, EINGANG, sortierung).await;
        let mut threads = alle(&kern, EINGANG, Listenfilter::Alle, 2).await;
        threads.sort();
        assert_eq!(
            threads,
            ["t1", "t2", "t3", "t4", "t5", "t6", "t7"],
            "{sortierung:?}"
        );
    }
}

#[tokio::test]
async fn filter_gelten_dem_gespraech_und_fuellen_die_seite() {
    let (kern, _ordner) = postfach();
    // Jedes zwanzigste Gespräch ist ungelesen, jedes dreissigste markiert.
    let mut mails: Vec<_> = (1..=200)
        .map(|n| {
            let mut mail = mail(EINGANG, n, &format!("t{n:03}"), i64::from(n) * 10, "Eva");
            mail.gelesen = n % 20 != 0;
            mail.markiert = n % 30 == 0;
            mail.hat_anhang = n % 40 == 0;
            mail
        })
        .collect();
    // Eine gelesene Antwort im ungelesenen Gespräch t020.
    mails.push(mail(EINGANG, 900, "t020", 205, "Max"));
    ablegen(&kern, &mails);

    let seite = kern
        .gespraechsliste(EINGANG.into(), Listenfilter::Ungelesen, None, 5, None)
        .await
        .expect("Liste");
    assert_eq!(seite.zeilen.len(), 5, "gefiltert wird vor der Grenze");
    assert!(seite.zeilen.iter().all(|zeile| zeile.ungelesen));

    let ungelesen = alle(&kern, EINGANG, Listenfilter::Ungelesen, 3).await;
    let soll: Vec<String> = (1..=10).rev().map(|n| format!("t{:03}", n * 20)).collect();
    assert_eq!(ungelesen, soll);
    let markiert = alle(&kern, EINGANG, Listenfilter::Markiert, 4).await;
    assert_eq!(markiert, ["t180", "t150", "t120", "t090", "t060", "t030"]);
    let mit_anhang = alle(&kern, EINGANG, Listenfilter::MitAnhang, 2).await;
    assert_eq!(mit_anhang, ["t200", "t160", "t120", "t080", "t040"]);

    // Die volle Anzahl, nicht nur die ungelesenen.
    let seite = kern
        .gespraechsliste(EINGANG.into(), Listenfilter::Ungelesen, None, 50, None)
        .await
        .expect("Liste");
    let t020 = seite.zeilen.iter().find(|z| z.thread_id == "t020");
    assert_eq!(t020.expect("t020").anzahl, 2);
}

#[tokio::test]
async fn filter_und_sortierung_wirken_zusammen() {
    let (kern, _ordner) = postfach();
    let mut mails = vec![
        mail(EINGANG, 1, "a", 10, "Zoe"),
        mail(EINGANG, 2, "b", 20, "Anna"),
        mail(EINGANG, 3, "c", 30, "Max"),
        mail(EINGANG, 4, "d", 40, "Bert"),
    ];
    for stelle in [0, 1, 2] {
        mails[stelle].gelesen = false;
    }
    ablegen(&kern, &mails);
    for (sortierung, soll) in [
        (Sortierung::NeuesteZuerst, ["c", "b", "a"]),
        (Sortierung::AeltesteZuerst, ["a", "b", "c"]),
        (Sortierung::Absender, ["b", "c", "a"]),
    ] {
        setzen(&kern, EINGANG, sortierung).await;
        for seite in [1, 2, 10] {
            assert_eq!(
                alle(&kern, EINGANG, Listenfilter::Ungelesen, seite).await,
                soll,
                "{sortierung:?}, {seite} je Seite"
            );
        }
    }
}

/// Geordnet wird nach genau dem Wert, den die Zeile zeigt, mit jedem Filter
/// und über die Seiten hinweg. Die ungelesene oder markierte Mail ist hier
/// nie die jüngste ihres Gesprächs: Zählte ihre Zeit, stimmte die Folge nicht.
#[tokio::test]
async fn mit_filter_folgt_die_liste_der_gezeigten_zeit() {
    let (kern, _ordner) = postfach();
    let mut mails = Vec::new();
    for n in 1..=9_u32 {
        let thread = format!("t{n}");
        // Je kleiner `n`, desto älter die auffällige Mail und desto neuer das Gespräch.
        let mut auffaellig = mail(EINGANG, n, &thread, i64::from(n), "Eva");
        auffaellig.gelesen = n % 3 == 0;
        auffaellig.markiert = n % 2 == 0;
        auffaellig.hat_anhang = n % 4 == 0;
        mails.push(auffaellig);
        mails.push(mail(EINGANG, 100 + n, &thread, 1_000 - i64::from(n), "Eva"));
    }
    ablegen(&kern, &mails);
    for (filter, neueste_zuerst) in [
        (Listenfilter::Alle, vec![1, 2, 3, 4, 5, 6, 7, 8, 9]),
        (Listenfilter::Ungelesen, vec![1, 2, 4, 5, 7, 8]),
        (Listenfilter::Markiert, vec![2, 4, 6, 8]),
        (Listenfilter::MitAnhang, vec![4, 8]),
    ] {
        for sortierung in [Sortierung::NeuesteZuerst, Sortierung::AeltesteZuerst] {
            setzen(&kern, EINGANG, sortierung).await;
            let mut soll: Vec<i64> = neueste_zuerst.iter().map(|n| 1_000 - n).collect();
            if sortierung == Sortierung::AeltesteZuerst {
                soll.reverse();
            }
            for seite in [1, 2, 50] {
                let mut gezeigt = Vec::new();
                let mut marke = None;
                loop {
                    let stand = kern
                        .gespraechsliste(EINGANG.into(), filter, marke, seite, None)
                        .await
                        .expect("Liste");
                    gezeigt.extend(stand.zeilen.iter().map(|zeile| zeile.letzte_nachricht_am));
                    marke = stand.weitere_marke;
                    if marke.is_none() {
                        break;
                    }
                }
                assert_eq!(
                    gezeigt, soll,
                    "{filter:?}, {sortierung:?}, {seite} je Seite"
                );
            }
        }
    }
}

/// Geöffnet heisst gelesen: Das offene Gespräch bleibt trotzdem stehen.
#[tokio::test]
async fn das_offene_gespraech_bleibt_im_filter() {
    let (kern, _ordner) = postfach();
    let mut mails: Vec<_> = (1..=3)
        .map(|n| mail(EINGANG, n, &format!("t{n}"), i64::from(n), "Eva"))
        .collect();
    mails[2].gelesen = false;
    ablegen(&kern, &mails);
    for sortierung in [Sortierung::NeuesteZuerst, Sortierung::Absender] {
        setzen(&kern, EINGANG, sortierung).await;
        let seite = kern
            .gespraechsliste(
                EINGANG.into(),
                Listenfilter::Ungelesen,
                None,
                10,
                Some("t1".into()),
            )
            .await
            .expect("Liste");
        let threads: Vec<_> = seite.zeilen.iter().map(|z| z.thread_id.as_str()).collect();
        assert_eq!(threads, ["t3", "t1"], "{sortierung:?}");
    }
}

#[tokio::test]
async fn absender_ordnet_nach_dem_gezeigten_namen() {
    let (kern, _ordner) = postfach();
    ablegen(
        &kern,
        &[
            mail(EINGANG, 1, "oezlem", 1, "Özlem Ünal"),
            mail(EINGANG, 2, "otto", 2, "otto Alt"),
            mail(EINGANG, 3, "pia", 3, "Pia Neu"),
            mail(EINGANG, 4, "muster", 4, "Muster, Max"),
            mail(EINGANG, 5, "adresse", 5, "info@laden.de"),
            mail(EINGANG, 6, "bild", 6, "🎉 Agentur"),
            mail(EINGANG, 7, "pia-neu", 7, "Pia Neu"),
            // Der letzte fremde Absender zählt, nicht man selbst.
            mail(EINGANG, 8, "selbst", 8, "Bea"),
            mail(EINGANG, 9, "selbst", 9, ICH),
        ],
    );
    setzen(&kern, EINGANG, Sortierung::Absender).await;
    let soll = [
        "bild", "selbst", "adresse", "muster", "otto", "oezlem", "pia-neu", "pia",
    ];
    for seite in [1, 3, 50] {
        assert_eq!(alle(&kern, EINGANG, Listenfilter::Alle, seite).await, soll);
    }
}

#[tokio::test]
async fn in_gesendet_zaehlt_der_empfaenger() {
    let (kern, _ordner) = postfach();
    let an = |nummer, thread: &str, empfaenger: Option<&str>| {
        let mut mail = mail(GESENDET, nummer, thread, i64::from(nummer), ICH);
        mail.empfaenger = empfaenger.map(|name| format!(r#"[[["{name}","x@y.de"]],[]]"#));
        mail
    };
    ablegen(
        &kern,
        &[
            an(1, "zoe", Some("Zoe")),
            an(2, "anna", Some("Anna")),
            // Alter Bestand: Wer geschrieben hat, steht nur im Eingang …
            an(3, "bert", None),
            mail(EINGANG, 4, "bert", 1, "Bert"),
            // … oder nirgends. Dann ans Ende.
            an(5, "unbekannt", None),
        ],
    );
    setzen(&kern, GESENDET, Sortierung::Absender).await;
    assert_eq!(
        alle(&kern, GESENDET, Listenfilter::Alle, 2).await,
        ["anna", "bert", "zoe", "unbekannt"]
    );
}

#[tokio::test]
async fn gemerkt_wird_je_ordner_und_ueber_den_neustart() {
    let (kern, verzeichnis) = postfach();
    assert_eq!(
        kern.sortierung(EINGANG.into()).await.expect("lesen"),
        Sortierung::NeuesteZuerst,
        "Vorgabe"
    );
    setzen(&kern, EINGANG, Sortierung::AeltesteZuerst).await;
    setzen(&kern, GESENDET, Sortierung::Absender).await;
    // Noch nie abgeglichen, also nicht in der Datenbank.
    setzen(&kern, "k1/Neu", Sortierung::Absender).await;
    drop(kern);

    let kern = oeffnen(&verzeichnis);
    for (ordner, soll) in [
        (EINGANG, Sortierung::AeltesteZuerst),
        (GESENDET, Sortierung::Absender),
        ("k1/Neu", Sortierung::Absender),
        ("k1/Archiv", Sortierung::NeuesteZuerst),
    ] {
        let ist = kern.sortierung(ordner.into()).await.expect("lesen");
        assert_eq!(ist, soll, "{ordner}");
    }
    // Ein Abgleich legt den Ordner erneut an und darf die Wahl nicht löschen.
    kern.speicher()
        .expect("Speicher")
        .ordner_sichern(EINGANG, "k1", "INBOX", '/')
        .expect("Ordner");
    assert_eq!(
        kern.sortierung(EINGANG.into()).await.expect("lesen"),
        Sortierung::AeltesteZuerst
    );
    setzen(&kern, EINGANG, Sortierung::NeuesteZuerst).await;
    assert_eq!(
        kern.sortierung(EINGANG.into()).await.expect("lesen"),
        Sortierung::NeuesteZuerst
    );
}

#[tokio::test]
async fn eine_kaputte_marke_ist_ein_fehler() {
    let (kern, _ordner) = postfach();
    let ergebnis = kern
        .gespraechsliste(
            EINGANG.into(),
            Listenfilter::Alle,
            Some("quatsch".into()),
            5,
            None,
        )
        .await;
    assert!(matches!(ergebnis, Err(Fehler::NichtGefunden { .. })));
}

/// „Älteste zuerst" darf nicht behaupten, die älteste des Ordners zu kennen,
/// wenn der Server mehr hat.
#[tokio::test]
async fn die_seite_sagt_wenn_beim_server_aeltere_liegen_koennen() {
    let (kern, _ordner) = postfach();
    let mails: Vec<_> = (1..=200)
        .map(|n| mail(EINGANG, n, &format!("t{n}"), i64::from(n), "Eva"))
        .collect();
    ablegen(&kern, &mails[..199]);
    let moeglich = async || {
        kern.gespraechsliste(EINGANG.into(), Listenfilter::Ungelesen, None, 5, None)
            .await
            .expect("Liste")
            .aeltere_beim_server
    };
    // JMAP nennt keine Anzahl: Ein volles erstes Fenster ist das Zeichen.
    assert!(!moeglich().await);
    ablegen(&kern, &mails[199..]);
    assert!(moeglich().await);
    // IMAP nennt sie.
    for (beim_server, soll) in [(200, false), (201, true)] {
        kern.speicher()
            .expect("Speicher")
            .verbindung()
            .execute(
                "UPDATE ordner SET server_anzahl = ?1 WHERE id = ?2",
                (beim_server, EINGANG),
            )
            .expect("Anzahl");
        assert_eq!(moeglich().await, soll, "{beim_server} beim Server");
    }
}

/// 20 000 Mails in einem Ordner, 2 je Gespräch, eine Seite von 100.
/// `cargo test --release -p mail-core --lib sortierung::tests::ladezeit --
/// --ignored --nocapture`
#[tokio::test]
#[ignore = "Messung, kein Urteil"]
async fn ladezeit_bei_zwanzigtausend_mails() {
    let (kern, _ordner) = postfach();
    let mails: Vec<_> = (0..20_000_u32)
        .map(|n| {
            let kunde = n.wrapping_mul(7_919) % 3_000;
            let mut mail = mail(
                EINGANG,
                n,
                &format!("t{}", n % 10_000),
                i64::from(n) * 1_000,
                &format!("Kunde{kunde} Nachname{}", kunde % 700),
            );
            mail.gelesen = n % 50 != 0;
            mail.markiert = n % 200 == 0;
            mail
        })
        .collect();
    ablegen(&kern, &mails);
    let mitte = |mut zeiten: Vec<std::time::Duration>| {
        zeiten.sort();
        zeiten[zeiten.len() / 2]
    };
    let mut zeiten = Vec::new();
    for _ in 0..21 {
        let beginn = std::time::Instant::now();
        let seite = kern.threads(EINGANG.into(), None, 100).await;
        zeiten.push(beginn.elapsed());
        assert_eq!(seite.expect("Liste").zeilen.len(), 100);
    }
    println!("threads (wie bisher): {:?}", mitte(zeiten));
    for sortierung in [
        Sortierung::NeuesteZuerst,
        Sortierung::AeltesteZuerst,
        Sortierung::Absender,
    ] {
        setzen(&kern, EINGANG, sortierung).await;
        for filter in [
            Listenfilter::Alle,
            Listenfilter::Ungelesen,
            Listenfilter::Markiert,
        ] {
            let mut zeiten = Vec::new();
            for _ in 0..21 {
                let beginn = std::time::Instant::now();
                let seite = kern
                    .gespraechsliste(EINGANG.into(), filter, None, 100, None)
                    .await;
                zeiten.push(beginn.elapsed());
                assert!(!seite.expect("Liste").zeilen.is_empty());
            }
            println!("{sortierung:?}, {filter:?}: {:?}", mitte(zeiten));
        }
    }
}

/// #11760: Die Liste zählt, was die Leseansicht zeigt — samt den eigenen
/// Antworten aus „Gesendet“. Eine Kopie an sich selbst zählt einmal. Und
/// die Ansicht liefert dieselben Nachrichten, älteste zuerst.
#[tokio::test]
async fn anzahl_zaehlt_eigene_antworten_aus_gesendet_mit() {
    let (kern, _ordner) = postfach();
    let mut kopie_an_mich = mail(EINGANG, 5, "t1", 40, ICH);
    kopie_an_mich.message_id = Some(format!("4@{GESENDET}"));
    let mails = [
        mail(EINGANG, 1, "t1", 10, "Eva"),
        mail(GESENDET, 2, "t1", 20, ICH),
        mail(EINGANG, 3, "t1", 30, "Eva"),
        mail(GESENDET, 4, "t1", 40, ICH),
        kopie_an_mich,
        mail(EINGANG, 6, "t2", 50, "Max"),
        // Ein anderes Gespräch in „Gesendet“ zählt nirgends mit.
        mail(GESENDET, 7, "t3", 60, ICH),
    ];
    ablegen(&kern, &mails);
    {
        let mut speicher = kern.speicher().expect("Speicher");
        for zeile in &mails {
            speicher
                .koerper_schreiben(&zeile.id, Some("Text"), None, b"")
                .expect("Körper");
        }
    }

    let seite = kern
        .gespraechsliste(EINGANG.into(), Listenfilter::Alle, None, 10, None)
        .await
        .expect("Liste");
    let anzahl: Vec<(&str, u32)> = seite
        .zeilen
        .iter()
        .map(|zeile| (zeile.thread_id.as_str(), zeile.anzahl))
        .collect();
    assert_eq!(anzahl, [("t2", 1), ("t1", 4)]);

    let gespraech = kern
        .gespraech(EINGANG.into(), "t1".into())
        .await
        .expect("Gespräch");
    let folge: Vec<(i64, bool)> = gespraech
        .iter()
        .map(|nachricht| (nachricht.gesendet_am, nachricht.von_mir))
        .collect();
    assert_eq!(
        folge,
        [(10, false), (20, true), (30, false), (40, true)],
        "älteste zuerst, die Kopie an mich nur einmal"
    );
    assert_eq!(gespraech.len() as u32, anzahl[1].1);

    // In „Gesendet“ selbst zählt nur, was dort liegt.
    let gesendet = kern
        .gespraechsliste(GESENDET.into(), Listenfilter::Alle, None, 10, None)
        .await
        .expect("Liste");
    let t1 = gesendet
        .zeilen
        .iter()
        .find(|zeile| zeile.thread_id == "t1")
        .expect("t1");
    assert_eq!(t1.anzahl, 2);
}

/// #11760: Was kostet es, dass die Anzahl „Gesendet“ mitzählt? 2 000
/// Gespräche, je 3 Mails im Eingang und 2 eigene Antworten in „Gesendet“.
/// Gemessen: die erste Seite (100) und die ganze Liste in Seiten zu 100.
/// `cargo test --release -p mail-core --lib sortierung::tests::ladezeit_mit_gesendet
/// -- --ignored --nocapture`
#[tokio::test]
#[ignore = "Messung, kein Urteil"]
async fn ladezeit_mit_gesendet_bei_zweitausend_gespraechen() {
    let (kern, _ordner) = postfach();
    let mut mails = Vec::new();
    for gespraech in 0..2_000_u32 {
        for folge in 0..5_u32 {
            let nummer = gespraech * 5 + folge;
            let am = i64::from(nummer) * 1_000;
            let thread = format!("t{gespraech}");
            mails.push(if folge % 2 == 1 {
                mail(GESENDET, nummer, &thread, am, ICH)
            } else {
                mail(
                    EINGANG,
                    nummer,
                    &thread,
                    am,
                    &format!("Kunde{}", gespraech % 300),
                )
            });
        }
    }
    ablegen(&kern, &mails);
    let mitte = |mut zeiten: Vec<std::time::Duration>| {
        zeiten.sort();
        zeiten[zeiten.len() / 2]
    };

    let mut erste = Vec::new();
    for _ in 0..21 {
        let beginn = std::time::Instant::now();
        let seite = kern
            .gespraechsliste(EINGANG.into(), Listenfilter::Alle, None, 100, None)
            .await
            .expect("Liste");
        erste.push(beginn.elapsed());
        assert_eq!(seite.zeilen.len(), 100);
    }
    let mut ganz = Vec::new();
    for _ in 0..5 {
        let beginn = std::time::Instant::now();
        assert_eq!(
            alle(&kern, EINGANG, Listenfilter::Alle, 100).await.len(),
            2_000
        );
        ganz.push(beginn.elapsed());
    }
    // Die neue Abfrage allein, einmal je Gespräch.
    let beginn = std::time::Instant::now();
    {
        let speicher = kern.speicher().expect("Speicher");
        for gespraech in 0..2_000_u32 {
            let gezaehlt = speicher
                .gespraech_anzahl(EINGANG, Some(GESENDET), &format!("t{gespraech}"))
                .expect("zählen");
            assert_eq!(gezaehlt, 5);
        }
    }
    let je_abfrage = beginn.elapsed() / 2_000;
    // Vor und nach `gespraech_anzahl`, im selben Lauf und abwechselnd, damit
    // die Last der Maschine beide gleich trifft: die Listenabfrage des
    // Speichers allein, und dieselbe plus die Anzahl je Zeile.
    let (ohne_seite, mit_seite, ohne_ganz, mit_ganz) = {
        let speicher = kern.speicher().expect("Speicher");
        let liste = |nach: Option<&Listenmarke>| {
            speicher
                .gespraeche(
                    EINGANG,
                    mail_store::Listenfilter::Alle,
                    Zeitfolge::NeuesteZuerst,
                    nach,
                    None,
                    100,
                )
                .expect("Liste")
        };
        let zaehlen = |zeilen: &[Threadzeile]| {
            for zeile in zeilen {
                let gezaehlt = speicher
                    .gespraech_anzahl(EINGANG, Some(GESENDET), &zeile.thread_schluessel)
                    .expect("zählen");
                assert_eq!(gezaehlt, 5);
            }
        };
        let ganz = |mit: bool| {
            let mut nach: Option<Listenmarke> = None;
            let mut gesehen = 0;
            loop {
                let zeilen = liste(nach.as_ref());
                if mit {
                    zaehlen(&zeilen);
                }
                gesehen += zeilen.len();
                match zeilen.last() {
                    Some(letzte) if zeilen.len() == 100 => {
                        nach = Some(Listenmarke {
                            letzte_nachricht_am: letzte.letzte_nachricht_am,
                            thread_schluessel: letzte.thread_schluessel.clone(),
                        })
                    }
                    _ => break,
                }
            }
            assert_eq!(gesehen, 2_000);
        };
        let (mut ohne_seite, mut mit_seite, mut ohne_ganz, mut mit_ganz) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for _ in 0..41 {
            let beginn = std::time::Instant::now();
            liste(None);
            ohne_seite.push(beginn.elapsed());
            let beginn = std::time::Instant::now();
            zaehlen(&liste(None));
            mit_seite.push(beginn.elapsed());
            let beginn = std::time::Instant::now();
            ganz(false);
            ohne_ganz.push(beginn.elapsed());
            let beginn = std::time::Instant::now();
            ganz(true);
            mit_ganz.push(beginn.elapsed());
        }
        (
            mitte(ohne_seite),
            mitte(mit_seite),
            mitte(ohne_ganz),
            mitte(mit_ganz),
        )
    };
    println!(
        "Speicher, erste Seite: ohne Anzahl {ohne_seite:?}, mit {mit_seite:?}; \
         alle 20 Seiten: ohne {ohne_ganz:?}, mit {mit_ganz:?}"
    );
    let anzahl = kern
        .gespraechsliste(EINGANG.into(), Listenfilter::Alle, None, 1, None)
        .await
        .expect("Liste")
        .zeilen[0]
        .anzahl;
    println!(
        "erste Seite: {:?}, alle 20 Seiten: {:?}, Anzahl je Gespräch: {anzahl}, \
         gespraech_anzahl allein: {je_abfrage:?} je Gespräch",
        mitte(erste),
        mitte(ganz)
    );
}
