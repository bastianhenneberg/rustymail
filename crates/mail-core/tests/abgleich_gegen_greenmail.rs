//! Der Abgleich gegen einen echten IMAP-Server — Benutzer `abgleich` im
//! GreenMail-Container, damit kein anderer Test dieselbe Post verbraucht.
//!
//! ```sh
//! cargo test -p mail-core --test abgleich_gegen_greenmail -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `--test-threads=1`, weil beide Tests denselben Eingang benutzen: Die
//! Messung zählt mit, was der andere Test gerade einliefert.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mail_core::{
    Einrichtung, Ereignis, EreignisHoerer, Ergebnis, Kern, Kontoentwurf, Protokoll, Tresor,
    Verbindungsdaten, Verschluesselung,
};
use mail_proto::Kontobackend;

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

/// Merkt sich, wie viele Kopfzeilen der letzte Abgleich geholt hat.
#[derive(Default)]
struct Zaehler {
    zuletzt_neue: Mutex<Option<u32>>,
}

impl EreignisHoerer for Zaehler {
    fn hoere(&self, ereignis: Ereignis) {
        if let Ereignis::AbgleichFertig { neue, .. } = ereignis {
            *self.zuletzt_neue.lock().unwrap() = Some(neue);
        }
    }
}

const BENUTZER: &str = "abgleich";

fn kern_bauen(verzeichnis: &tempfile::TempDir, zaehler: Arc<Zaehler>) -> Arc<Kern> {
    Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Taschentresor::default()),
        zaehler,
    )
    .expect("Kern")
}

fn entwurf() -> Kontoentwurf {
    Kontoentwurf {
        absendername: None,
        beschriftung: "Abgleich".into(),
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
            smtp_host: None,
            smtp_port: None,
        },
        geheimnis: "geheim".into(),
    }
}

/// Eine eigene Verbindung neben dem Kern — sie spielt „das Telefon", das
/// auf dem Server etwas ändert, während der Rechner nichts davon weiss.
fn fremdes_geraet() -> mail_proto::imap::ImapBackend {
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

fn rohnachricht(kennzeichen: &str, betreff: &str) -> String {
    format!(
        "From: absender@beispiel.de\r\n\
         To: {BENUTZER}@localhost\r\n\
         Subject: {betreff}\r\n\
         Message-ID: <{kennzeichen}@beispiel.de>\r\n\
         Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n\
         \r\n\
         Diese Nachricht gehört dem Abgleich-Test.\r\n"
    )
}

/// Füllt den Eingang auf mindestens `mindestens` Nachrichten. Läuft der Test
/// ein zweites Mal, ist nichts mehr zu tun.
async fn eingang_auffuellen(mindestens: usize) {
    let geraet = fremdes_geraet();
    let vorhanden = geraet
        .kopfzeilen("INBOX", None, u32::MAX)
        .await
        .expect("Bestand lesen")
        .kopfzeilen
        .len();
    for nummer in vorhanden..mindestens {
        let roh = rohnachricht(
            &format!("fuellung-{nummer}"),
            &format!("Füllpost Nummer {nummer}"),
        );
        geraet
            .anhaengen("INBOX", roh.as_bytes(), 1_765_706_400_000, &[])
            .await
            .expect("einliefern");
    }
}

fn median(mut werte: Vec<f64>) -> f64 {
    werte.sort_by(|a, b| a.partial_cmp(b).unwrap());
    werte[werte.len() / 2]
}

/// Was ein Abgleich kostet, bei dem sich nichts geändert hat.
///
/// Gemessen wird der fünfte bis vierzehnte Abgleich: Der erste liest den
/// Ordner überhaupt erst ein, und die gemerkte Verbindung soll stehen —
/// sonst misst man die TLS-Anmeldung und nicht den Abgleich.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn messung_abgleich_ohne_aenderung() {
    eingang_auffuellen(500).await;

    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let zaehler = Arc::new(Zaehler::default());
    let kern = kern_bauen(&verzeichnis, zaehler.clone());
    let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");
    let ordner = kern.ordner(id).await.expect("Ordner");
    let eingang = ordner
        .iter()
        .find(|o| o.pfad.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");

    let beginn = Instant::now();
    kern.abgleichen(eingang.id.clone())
        .await
        .expect("erster Abgleich");
    let erster_ms = beginn.elapsed().as_secs_f64() * 1000.0;
    let erster_kopfzeilen = zaehler.zuletzt_neue.lock().unwrap().unwrap_or(0);

    for _ in 0..3 {
        kern.abgleichen(eingang.id.clone()).await.expect("Vorlauf");
    }

    let mut dauern = Vec::new();
    let mut kopfzeilen = Vec::new();
    for _ in 0..10 {
        let beginn = Instant::now();
        kern.abgleichen(eingang.id.clone()).await.expect("Abgleich");
        dauern.push(beginn.elapsed().as_secs_f64() * 1000.0);
        kopfzeilen.push(zaehler.zuletzt_neue.lock().unwrap().unwrap_or(0));
    }

    println!(
        "MESSUNG erster Abgleich: {erster_ms:.1} ms, {erster_kopfzeilen} Kopfzeilen; \
         ohne Änderung (10 Läufe): Median {:.1} ms, min {:.1}, max {:.1}; Kopfzeilen je Lauf {:?}",
        median(dauern.clone()),
        dauern.iter().cloned().fold(f64::MAX, f64::min),
        dauern.iter().cloned().fold(0.0, f64::max),
        kopfzeilen
    );
}

/// Was die Datenbank über eine Nachricht weiss: (gelesen, markiert), oder
/// `None`, wenn sie dort nicht steht. Direkt aus der Datei gelesen — die
/// Gesprächsliste fasst zusammen und könnte einen Fehler verdecken.
fn in_der_datenbank(
    verzeichnis: &tempfile::TempDir,
    ordner_id: &str,
    kennung: &str,
) -> (Option<(bool, bool)>, usize) {
    let speicher = mail_store::Speicher::oeffnen(&verzeichnis.path().join("postfach.sqlite3"))
        .expect("Datenbank");
    let zeile = speicher
        .verbindung()
        .query_row(
            "SELECT gelesen, markiert FROM nachrichten
             WHERE ordner_id = ?1 AND server_kennung = ?2",
            [ordner_id, kennung],
            |z| Ok((z.get::<_, bool>(0)?, z.get::<_, bool>(1)?)),
        )
        .ok();
    let anzahl = speicher
        .server_kennungen(ordner_id)
        .expect("Kennungen")
        .len();
    (zeile, anzahl)
}

/// Neu, Flagge, gelöscht — jedes Mal auf einem „anderen Gerät" ausgelöst,
/// jedes Mal danach ein Abgleich, jedes Mal die Datenbank geprüft. Und
/// jedes Mal gezählt, wie viele Kopfzeilen über die Leitung gingen: Der
/// Test soll rot werden, wenn der Abgleich still wieder alles holt.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn neu_flagge_geloescht_kommen_an() {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let zaehler = Arc::new(Zaehler::default());
    let kern = kern_bauen(&verzeichnis, zaehler.clone());
    let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");
    let ordner = kern.ordner(id).await.expect("Ordner");
    let eingang = ordner
        .iter()
        .find(|o| o.pfad.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    let geraet = fremdes_geraet();

    // Den Eingang nicht leer lassen: Ohne bekannte Nachrichten nimmt der
    // Abgleich zu Recht den vollen Weg, und der Test prüfte nichts.
    eingang_auffuellen(3).await;
    kern.abgleichen(eingang.id.clone())
        .await
        .expect("erster Abgleich");
    let neue = || zaehler.zuletzt_neue.lock().unwrap().unwrap_or(u32::MAX);

    // Ruhe: nichts geändert, keine Kopfzeile.
    kern.abgleichen(eingang.id.clone())
        .await
        .expect("ruhiger Abgleich");
    assert_eq!(neue(), 0, "ohne Änderung wurden Kopfzeilen geholt");

    // 1. Neu.
    let kennzeichen = format!(
        "probe-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );
    let betreff = format!("Abgleich-Probe {kennzeichen}");
    geraet
        .anhaengen(
            "INBOX",
            rohnachricht(&kennzeichen, &betreff).as_bytes(),
            1_765_710_000_000,
            &[],
        )
        .await
        .expect("einliefern");
    let neueste = geraet
        .kopfzeilen("INBOX", None, 1)
        .await
        .expect("Kopfzeilen")
        .kopfzeilen
        .remove(0);
    assert_eq!(neueste.betreff, betreff, "die Probe ist nicht die neueste");
    let uid = neueste.kennung;

    let (_, anzahl_vorher) = in_der_datenbank(&verzeichnis, &eingang.id, &uid);
    kern.abgleichen(eingang.id.clone())
        .await
        .expect("Abgleich nach neu");
    assert_eq!(neue(), 1, "für eine neue Mail genau eine Kopfzeile");
    let (zeile, anzahl) = in_der_datenbank(&verzeichnis, &eingang.id, &uid);
    assert_eq!(
        zeile,
        Some((false, false)),
        "die neue Mail fehlt oder ist schon gelesen"
    );
    assert_eq!(anzahl, anzahl_vorher + 1);

    // 2. Flagge — gelesen und markiert, auf dem anderen Gerät.
    geraet
        .flaggen_setzen(
            "INBOX",
            &uid,
            &[mail_proto::Flagge::Gelesen, mail_proto::Flagge::Markiert],
            &[],
        )
        .await
        .expect("Flaggen setzen");
    kern.abgleichen(eingang.id.clone())
        .await
        .expect("Abgleich nach Flagge");
    assert_eq!(neue(), 0, "eine Flagge darf keine Kopfzeilen kosten");
    let (zeile, anzahl_nach_flagge) = in_der_datenbank(&verzeichnis, &eingang.id, &uid);
    assert_eq!(
        zeile,
        Some((true, true)),
        "die Flaggen sind nicht angekommen"
    );
    assert_eq!(anzahl_nach_flagge, anzahl);

    // Und die Oberfläche sieht es auch.
    let liste = kern
        .threads(eingang.id.clone(), None, 1000)
        .await
        .expect("Liste");
    let strang = liste
        .zeilen
        .iter()
        .find(|zeile| zeile.betreff == betreff)
        .expect("die Probe fehlt in der Liste");
    assert!(!strang.ungelesen && strang.markiert, "Liste: {strang:?}");

    // Flagge wieder weg.
    geraet
        .flaggen_setzen("INBOX", &uid, &[], &[mail_proto::Flagge::Markiert])
        .await
        .expect("Flagge löschen");
    kern.abgleichen(eingang.id.clone())
        .await
        .expect("Abgleich nach Entmarkieren");
    let (zeile, _) = in_der_datenbank(&verzeichnis, &eingang.id, &uid);
    assert_eq!(
        zeile,
        Some((true, false)),
        "das Entmarkieren ist nicht angekommen"
    );

    // 3. Gelöscht (EXPUNGE auf dem anderen Gerät).
    geraet
        .flaggen_setzen("INBOX", &uid, &[mail_proto::Flagge::Geloescht], &[])
        .await
        .expect("als gelöscht markieren");
    geraet.ausfegen("INBOX").await.expect("EXPUNGE");
    kern.abgleichen(eingang.id.clone())
        .await
        .expect("Abgleich nach Löschen");
    assert_eq!(neue(), 0, "ein Löschen darf keine Kopfzeilen kosten");
    let (zeile, anzahl_danach) = in_der_datenbank(&verzeichnis, &eingang.id, &uid);
    assert_eq!(
        zeile, None,
        "die gelöschte Mail steht noch in der Datenbank"
    );
    assert_eq!(anzahl_danach, anzahl - 1);
}

/// Auf einem anderen Gerät verschoben: Im Quellordner ist die Mail danach
/// weg, im Zielordner da — beides über den kurzen Weg, ohne die alten
/// Kopfzeilen neu zu holen.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn verschoben_auf_dem_server_kommt_an() {
    let geraet = fremdes_geraet();
    geraet
        .ordner_anlegen("Ablage")
        .await
        .expect("Ablage anlegen");
    eingang_auffuellen(3).await;

    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let zaehler = Arc::new(Zaehler::default());
    let kern = kern_bauen(&verzeichnis, zaehler.clone());
    let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");
    let ordner = kern.ordner(id).await.expect("Ordner");
    let finde = |pfad: &str| {
        ordner
            .iter()
            .find(|o| o.pfad.eq_ignore_ascii_case(pfad))
            .unwrap_or_else(|| panic!("{pfad} fehlt"))
            .id
            .clone()
    };
    let (eingang, ablage) = (finde("INBOX"), finde("Ablage"));
    kern.abgleichen(eingang.clone()).await.expect("Eingang");
    kern.abgleichen(ablage.clone()).await.expect("Ablage");
    let neue = || zaehler.zuletzt_neue.lock().unwrap().unwrap_or(u32::MAX);

    let kennzeichen = format!(
        "umzug-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );
    let betreff = format!("Umzugs-Probe {kennzeichen}");
    geraet
        .anhaengen(
            "INBOX",
            rohnachricht(&kennzeichen, &betreff).as_bytes(),
            1_765_710_000_000,
            &[],
        )
        .await
        .expect("einliefern");
    let uid = geraet
        .kopfzeilen("INBOX", None, 1)
        .await
        .expect("Kopfzeilen")
        .kopfzeilen
        .remove(0)
        .kennung;
    kern.abgleichen(eingang.clone())
        .await
        .expect("Eingang nach neu");
    assert_eq!(
        in_der_datenbank(&verzeichnis, &eingang, &uid).0,
        Some((false, false))
    );

    geraet
        .verschieben("INBOX", &uid, "Ablage")
        .await
        .expect("verschieben");

    kern.abgleichen(eingang.clone())
        .await
        .expect("Eingang nach Umzug");
    assert_eq!(
        neue(),
        0,
        "ein Umzug darf im Quellordner keine Kopfzeilen kosten"
    );
    assert_eq!(
        in_der_datenbank(&verzeichnis, &eingang, &uid).0,
        None,
        "die verschobene Mail steht noch im Eingang"
    );

    kern.abgleichen(ablage.clone())
        .await
        .expect("Ablage nach Umzug");
    assert_eq!(neue(), 1, "im Zielordner genau eine neue Kopfzeile");
    let liste = kern
        .threads(ablage.clone(), None, 1000)
        .await
        .expect("Liste");
    assert!(
        liste.zeilen.iter().any(|zeile| zeile.betreff == betreff),
        "die verschobene Mail fehlt in der Ablage"
    );
}

/// Ein Gespräch mit zwei ungelesenen Nachrichten, von denen eine aufgeklappt
/// wird: Nur sie ist danach gelesen — hier UND auf dem Server, sonst stünde
/// sie auf dem Telefon weiter als ungelesen da. Die andere bleibt es.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn eine_gelesene_nachricht_kommt_einzeln_auf_dem_server_an() {
    eingang_auffuellen(3).await;
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let kern = kern_bauen(&verzeichnis, Arc::new(Zaehler::default()));
    let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");
    let eingang = kern
        .ordner(id.clone())
        .await
        .expect("Ordner")
        .into_iter()
        .find(|o| o.pfad.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX")
        .id;
    let geraet = fremdes_geraet();

    let kennzeichen = format!(
        "einzeln-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );
    let betreff = format!("Einzel-Probe {kennzeichen}");
    let erste = rohnachricht(&kennzeichen, &betreff);
    let zweite = rohnachricht(&format!("{kennzeichen}-b"), &format!("Re: {betreff}")).replacen(
        "Date: Mon, 14 Dec 2026 10:00:00",
        &format!("In-Reply-To: <{kennzeichen}@beispiel.de>\r\nDate: Mon, 14 Dec 2026 10:05:00"),
        1,
    );
    for roh in [&erste, &zweite] {
        geraet
            .anhaengen("INBOX", roh.as_bytes(), 1_765_710_000_000, &[])
            .await
            .expect("einliefern");
    }

    kern.abgleichen(eingang.clone()).await.expect("Abgleich");
    let strang = kern
        .threads(eingang.clone(), None, 1000)
        .await
        .expect("Liste")
        .zeilen
        .into_iter()
        .find(|zeile| zeile.betreff.contains(&betreff))
        .expect("die Probe fehlt in der Liste")
        .thread_id;
    let gespraech = kern
        .gespraech(eingang.clone(), strang.clone())
        .await
        .expect("Gespräch");
    assert_eq!(gespraech.len(), 2);
    assert!(
        gespraech.iter().all(|nachricht| nachricht.ungelesen),
        "das Holen der Texte hat etwas als gelesen gesetzt"
    );

    kern.nachrichten_gelesen_setzen(
        eingang.clone(),
        strang.clone(),
        vec![gespraech[1].id.clone()],
        true,
    )
    .await
    .expect("gelesen setzen");
    assert_eq!(kern.offene_auftraege(id).await.expect("offen"), 0);

    let gelesen_auf_dem_server = || async {
        let mut seite = geraet
            .kopfzeilen("INBOX", None, 2)
            .await
            .expect("Kopfzeilen")
            .kopfzeilen;
        seite.sort_by_key(|kopf| kopf.betreff.starts_with("Re:"));
        assert!(seite.iter().all(|kopf| kopf.betreff.contains(&betreff)));
        seite
            .iter()
            .map(|kopf| kopf.flaggen.contains(&mail_proto::Flagge::Gelesen))
            .collect::<Vec<_>>()
    };
    assert_eq!(gelesen_auf_dem_server().await, [false, true]);

    // Und nach dem nächsten Abgleich steht es hier noch genauso.
    kern.abgleichen(eingang.clone()).await.expect("Abgleich");
    let danach: Vec<bool> = kern
        .gespraech(eingang, strang)
        .await
        .expect("Gespräch")
        .iter()
        .map(|nachricht| nachricht.ungelesen)
        .collect();
    assert_eq!(danach, [true, false]);

    // Aufräumen, damit der nächste Lauf nicht mehr Post vorfindet.
    for kopf in geraet
        .kopfzeilen("INBOX", None, 2)
        .await
        .expect("Kopfzeilen")
        .kopfzeilen
    {
        geraet
            .flaggen_setzen(
                "INBOX",
                &kopf.kennung,
                &[mail_proto::Flagge::Geloescht],
                &[],
            )
            .await
            .expect("als gelöscht markieren");
    }
    geraet.ausfegen("INBOX").await.expect("EXPUNGE");
}
