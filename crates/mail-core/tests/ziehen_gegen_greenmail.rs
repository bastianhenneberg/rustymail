//! Ziehen und Schlummern gegen einen echten IMAP-Server — Benutzer `test`
//! im GreenMail-Container. Nicht gleichzeitig mit `konto_gegen_greenmail`
//! laufen lassen (derselbe Benutzer).
//!
//! ```sh
//! cargo test -p mail-core --test ziehen_gegen_greenmail -- --ignored --nocapture --test-threads=1
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mail_core::{
    Einrichtung, Ereignis, EreignisHoerer, Ergebnis, Kern, Kontoentwurf, Ordnerrolle, Protokoll,
    ThreadZeile, Tresor, Verbindungsdaten, Verschluesselung,
};
use mail_proto::{Flagge, Kontobackend};

const BENUTZER: &str = "test";

#[derive(Default)]
struct Taschentresor {
    inhalt: Mutex<HashMap<String, String>>,
}

impl Tresor for Taschentresor {
    fn lies(&self, kennung: String) -> Ergebnis<Option<String>> {
        Ok(self.inhalt.lock().unwrap().get(&kennung).cloned())
    }

    fn schreib(&self, kennung: String, geheimnis: String) -> Ergebnis<()> {
        self.inhalt.lock().unwrap().insert(kennung, geheimnis);
        Ok(())
    }

    fn loesche(&self, kennung: String) -> Ergebnis<()> {
        self.inhalt.lock().unwrap().remove(&kennung);
        Ok(())
    }
}

struct Taub;

impl EreignisHoerer for Taub {
    fn hoere(&self, _ereignis: Ereignis) {}
}

/// Ein Gerät: eigener Kern, eigene Datenbank, dasselbe Postfach.
struct Geraet {
    kern: Arc<Kern>,
    konto_id: String,
    eingang: String,
    _verzeichnis: tempfile::TempDir,
}

async fn geraet() -> Geraet {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let kern = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Taschentresor::default()),
        Arc::new(Taub),
    )
    .expect("Kern");
    let konto_id = kern
        .konto_anlegen(Kontoentwurf {
            absendername: None,
            beschriftung: "Ziehen".into(),
            adresse: format!("{BENUTZER}@localhost"),
            protokoll: Protokoll::Imap,
            verbindung: Verbindungsdaten {
                host: "localhost".into(),
                port: 3993,
                benutzer: BENUTZER.into(),
                verschluesselung: Verschluesselung::Tls,
                anmeldeart: mail_core::Anmeldeart::Passwort,
                anbieter: None,
                jmap_sitzung: None,
                smtp_host: Some("localhost".into()),
                smtp_port: Some(3465),
            },
            geheimnis: "geheim".into(),
        })
        .await
        .expect("anlegen");
    let eingang = ordner_mit(&kern, &konto_id, Ordnerrolle::Eingang).await;
    Geraet {
        kern,
        konto_id,
        eingang,
        _verzeichnis: verzeichnis,
    }
}

async fn ordner_mit(kern: &Kern, konto_id: &str, rolle: Ordnerrolle) -> String {
    kern.ordner(konto_id.to_owned())
        .await
        .expect("Ordner")
        .into_iter()
        .find(|ordner| ordner.rolle == rolle)
        .unwrap_or_else(|| panic!("kein Ordner mit Rolle {rolle:?}"))
        .id
}

fn server() -> mail_proto::imap::ImapBackend {
    mail_proto::imap::ImapBackend::neu_ungeprueft(mail_proto::Zugang {
        host: "localhost".to_owned(),
        port: 3993,
        benutzer: BENUTZER.to_owned(),
        geheimnis: "geheim".to_owned(),
        verschluesselung: mail_proto::Verschluesselung::Tls,
        anmeldeart: mail_proto::Anmeldeart::Passwort,
        senden: None,
    })
}

fn jetzt_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn rohnachricht(message_id: &str, betreff: &str) -> String {
    format!(
        "From: Absender <absender@localhost>\r\n\
         To: {BENUTZER}@localhost\r\n\
         Subject: {betreff}\r\n\
         Date: Mon, 1 Dec 2025 10:00:00 +0100\r\n\
         Message-ID: {message_id}\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         \r\n\
         Probe für Ziehen und Schlummern.\r\n"
    )
}

/// Wie oft die Nachricht in diesem Ordner beim Server liegt, mit Flaggen.
async fn beim_server(pfad: &str, message_id: &str) -> Vec<Vec<Flagge>> {
    let server = server();
    let mut gefunden = Vec::new();
    for fundort in server
        .nach_message_id(pfad, message_id)
        .await
        .expect("Suche")
        .fundorte()
    {
        let seite = server
            .kopfzeilen(pfad, None, 200)
            .await
            .expect("Kopfzeilen");
        if let Some(kopf) = seite
            .kopfzeilen
            .into_iter()
            .find(|kopf| kopf.kennung == fundort.kennung)
        {
            gefunden.push(kopf.flaggen);
        }
    }
    gefunden
}

async fn zeilen(kern: &Kern, ordner_id: &str) -> Vec<ThreadZeile> {
    kern.abgleichen(ordner_id.to_owned())
        .await
        .expect("Abgleich");
    kern.threads(ordner_id.to_owned(), None, 100_000)
        .await
        .expect("Liste")
        .zeilen
}

fn finde<'a>(zeilen: &'a [ThreadZeile], betreff: &str) -> Option<&'a ThreadZeile> {
    zeilen.iter().find(|zeile| zeile.betreff == betreff)
}

#[tokio::test]
#[ignore = "braucht GreenMail auf localhost:3993"]
async fn ziehen_in_einen_ordner_und_zuruecknehmen() {
    let a = geraet().await;
    let kennzeichen = jetzt_ms();
    let eins = (
        format!("<ziehen-eins-{kennzeichen}@rustymail>"),
        format!("Ziehen eins {kennzeichen}"),
    );
    let zwei = (
        format!("<ziehen-zwei-{kennzeichen}@rustymail>"),
        format!("Ziehen zwei {kennzeichen}"),
    );
    for (message_id, betreff) in [&eins, &zwei] {
        server()
            .anhaengen(
                "INBOX",
                rohnachricht(message_id, betreff).as_bytes(),
                1_764_579_600_000,
                &[],
            )
            .await
            .expect("einliefern");
    }

    // Das Ziel legt der neue Weg an — und ein zweites Anlegen ist kein Fehler.
    let pfad = Kontobackend::ordner_sicherstellen(&server(), "Ziehziel")
        .await
        .expect("anlegen");
    assert_eq!(
        Kontobackend::ordner_sicherstellen(&server(), "Ziehziel")
            .await
            .expect("nochmal"),
        pfad
    );
    let ziel = format!("{}/{pfad}", a.konto_id);

    let vorher = zeilen(&a.kern, &a.eingang).await;
    let t1 = finde(&vorher, &eins.1)
        .expect("eins in der Liste")
        .thread_id
        .clone();
    let t2 = finde(&vorher, &zwei.1)
        .expect("zwei in der Liste")
        .thread_id
        .clone();

    let start = std::time::Instant::now();
    let quittung = a
        .kern
        .gespraeche_verschieben(a.eingang.clone(), vec![t1, t2], ziel.clone())
        .await
        .expect("verschieben");
    println!("verschoben in {:?}: {quittung:?}", start.elapsed());
    assert_eq!(quittung.gespraeche, 2);
    assert_eq!(quittung.message_ids.len(), 2);
    assert_eq!(quittung.ohne_kennung, 0);

    let nach_umzug = a
        .kern
        .threads(a.eingang.clone(), None, 100_000)
        .await
        .unwrap()
        .zeilen;
    assert!(
        finde(&nach_umzug, &eins.1).is_none(),
        "lokal noch im Eingang"
    );
    for (message_id, _) in [&eins, &zwei] {
        assert_eq!(
            beim_server("INBOX", message_id).await.len(),
            0,
            "beim Server noch im Eingang"
        );
        assert_eq!(
            beim_server(&pfad, message_id).await.len(),
            1,
            "nicht im Ziel"
        );
    }
    let im_ziel = zeilen(&a.kern, &ziel).await;
    assert!(finde(&im_ziel, &eins.1).is_some() && finde(&im_ziel, &zwei.1).is_some());

    // Zurück.
    let start = std::time::Instant::now();
    a.kern
        .verschieben_rueckgaengig(quittung)
        .await
        .expect("rückgängig");
    println!("zurückgenommen in {:?}", start.elapsed());
    for (message_id, _) in [&eins, &zwei] {
        assert_eq!(
            beim_server("INBOX", message_id).await.len(),
            1,
            "nicht zurück im Eingang"
        );
        assert_eq!(
            beim_server(&pfad, message_id).await.len(),
            0,
            "noch im Ziel"
        );
    }
    let zurueck = a
        .kern
        .threads(a.eingang.clone(), None, 100_000)
        .await
        .unwrap()
        .zeilen;
    assert!(finde(&zurueck, &eins.1).is_some(), "lokal nicht zurück");
    assert!(finde(&zurueck, &zwei.1).is_some(), "lokal nicht zurück");
    let im_ziel = a
        .kern
        .threads(ziel.clone(), None, 100_000)
        .await
        .unwrap()
        .zeilen;
    assert!(finde(&im_ziel, &eins.1).is_none(), "lokal noch im Ziel");

    // Ein zweites Rückgängig findet nichts mehr und schadet nicht.
    assert_eq!(
        a.kern.offene_auftraege(a.konto_id.clone()).await.unwrap(),
        0
    );
}

#[tokio::test]
#[ignore = "braucht GreenMail auf localhost:3993"]
async fn schlummern_wecken_und_ein_zweites_geraet() {
    let a = geraet().await;
    // Was ein abgebrochener früherer Lauf in „Schlummern" liegen ließ und
    // längst fällig ist, weckt dieser Aufruf — dann zählt danach nur das
    // Eigene.
    a.kern
        .schlummer_wecken(a.konto_id.clone())
        .await
        .expect("Altlasten");
    let kennzeichen = jetzt_ms();
    let message_id = format!("<schlummer-{kennzeichen}@rustymail>");
    let betreff = format!("Schlummer-Probe {kennzeichen}");
    // Gelesen eingeliefert: Nach dem Wecken muss sie wieder ungelesen sein.
    server()
        .anhaengen(
            "INBOX",
            rohnachricht(&message_id, &betreff).as_bytes(),
            1_764_579_600_000,
            &[Flagge::Gelesen],
        )
        .await
        .expect("einliefern");
    let vorher = zeilen(&a.kern, &a.eingang).await;
    let thread = finde(&vorher, &betreff)
        .expect("in der Liste")
        .thread_id
        .clone();
    assert!(!finde(&vorher, &betreff).unwrap().ungelesen);

    let bis = jetzt_ms() + 4_000;
    let quittung = a
        .kern
        .schlummern(a.eingang.clone(), vec![thread], bis)
        .await
        .expect("schlummern");
    let schlummer = quittung.nach_ordner_id.clone();
    let schlummer_pfad = schlummer.split_once('/').unwrap().1.to_owned();
    let wort = quittung.schluesselwort.clone().expect("Schlüsselwort");
    println!("geschlummert bis {bis} nach {schlummer}: {wort}");

    // Beim Server: aus dem Eingang, in „Schlummern", mit der Zeit als Wort.
    assert_eq!(beim_server("INBOX", &message_id).await.len(), 0);
    let dort = beim_server(&schlummer_pfad, &message_id).await;
    assert_eq!(dort.len(), 1, "nicht in Schlummern");
    assert!(
        dort[0]
            .iter()
            .any(|f| matches!(f, Flagge::Eigen(w) if w.eq_ignore_ascii_case(&wort))),
        "Schlüsselwort fehlt beim Server: {:?}",
        dort[0]
    );
    // In der Seitenleiste als eigener Ordner, in der Liste mit Zeit.
    let ordner = a.kern.ordner(a.konto_id.clone()).await.unwrap();
    assert_eq!(
        ordner
            .iter()
            .find(|o| o.id == schlummer)
            .map(|o| o.rolle.clone()),
        Some(Ordnerrolle::Schlummern)
    );
    let liste = a
        .kern
        .threads(schlummer.clone(), None, 100_000)
        .await
        .unwrap()
        .zeilen;
    let zeile = finde(&liste, &betreff).expect("in der Liste von Schlummern");
    assert_eq!(zeile.schlummert_bis, Some(bis / 1000 * 1000));
    assert!(
        finde(
            &a.kern
                .threads(a.eingang.clone(), None, 100_000)
                .await
                .unwrap()
                .zeilen,
            &betreff
        )
        .is_none()
    );

    // Ein zweites Gerät erfährt die Zeit vom Server.
    let b = geraet().await;
    assert_eq!(
        b.kern
            .schlummer_wecken(b.konto_id.clone())
            .await
            .expect("B früh"),
        0
    );
    assert_eq!(
        b.kern.naechste_weckzeit(b.konto_id.clone()).await.unwrap(),
        Some(bis / 1000 * 1000),
        "B kennt die Weckzeit nicht"
    );

    // Noch nicht fällig.
    assert_eq!(
        a.kern.schlummer_wecken(a.konto_id.clone()).await.unwrap(),
        0
    );

    tokio::time::sleep(Duration::from_millis(
        (bis - jetzt_ms()).max(0) as u64 + 1_200,
    ))
    .await;
    let start = std::time::Instant::now();
    assert_eq!(
        a.kern
            .schlummer_wecken(a.konto_id.clone())
            .await
            .expect("wecken"),
        1
    );
    println!("geweckt in {:?}", start.elapsed());

    let zurueck = beim_server("INBOX", &message_id).await;
    assert_eq!(zurueck.len(), 1, "nicht zurück im Eingang");
    assert!(
        !zurueck[0].contains(&Flagge::Gelesen),
        "nicht wieder ungelesen"
    );
    assert!(
        !zurueck[0]
            .iter()
            .any(|f| matches!(f, Flagge::Eigen(w) if w.starts_with("$schlummer"))),
        "Schlüsselwort noch da: {:?}",
        zurueck[0]
    );
    assert_eq!(beim_server(&schlummer_pfad, &message_id).await.len(), 0);

    let eingang = a
        .kern
        .threads(a.eingang.clone(), None, 100_000)
        .await
        .unwrap()
        .zeilen;
    let oben = eingang.first().expect("Eingang leer");
    assert_eq!(oben.betreff, betreff, "geweckt, aber nicht oben");
    assert!(oben.ungelesen);
    assert!(oben.letzte_nachricht_am >= bis);

    // B ist später dran und findet nichts mehr — es entsteht keine Kopie.
    b.kern
        .schlummer_wecken(b.konto_id.clone())
        .await
        .expect("B spät");
    assert_eq!(
        beim_server("INBOX", &message_id).await.len(),
        1,
        "doppelt im Eingang"
    );
    assert_eq!(
        b.kern.offene_auftraege(b.konto_id.clone()).await.unwrap(),
        0
    );
}

#[tokio::test]
#[ignore = "braucht GreenMail auf localhost:3993"]
async fn schlummern_zuruecknehmen() {
    let a = geraet().await;
    let kennzeichen = jetzt_ms();
    let message_id = format!("<schlummer-zurueck-{kennzeichen}@rustymail>");
    let betreff = format!("Schlummer zurueck {kennzeichen}");
    server()
        .anhaengen(
            "INBOX",
            rohnachricht(&message_id, &betreff).as_bytes(),
            1_764_579_600_000,
            &[],
        )
        .await
        .expect("einliefern");
    let vorher = zeilen(&a.kern, &a.eingang).await;
    let thread = finde(&vorher, &betreff)
        .expect("in der Liste")
        .thread_id
        .clone();

    let quittung = a
        .kern
        .schlummern(a.eingang.clone(), vec![thread], jetzt_ms() + 3_600_000)
        .await
        .expect("schlummern");
    a.kern
        .verschieben_rueckgaengig(quittung)
        .await
        .expect("rückgängig");

    let zurueck = beim_server("INBOX", &message_id).await;
    assert_eq!(zurueck.len(), 1);
    assert!(
        !zurueck[0]
            .iter()
            .any(|f| matches!(f, Flagge::Eigen(w) if w.starts_with("$schlummer")))
    );
    assert_eq!(
        a.kern.naechste_weckzeit(a.konto_id.clone()).await.unwrap(),
        None
    );
    let liste = a
        .kern
        .threads(a.eingang.clone(), None, 100_000)
        .await
        .unwrap()
        .zeilen;
    assert!(finde(&liste, &betreff).is_some());
}
