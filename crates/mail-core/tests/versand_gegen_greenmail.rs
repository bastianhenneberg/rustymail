//! Bug #1851: Stirbt die App mitten im Senden, darf ein zweiter Druck auf
//! „Senden" nie eine zweite Mail erzeugen. Gegen einen echten Server —
//! Benutzer `abgleich` im GreenMail-Container, der sich selbst schreibt.
//!
//! ```sh
//! cargo test -p mail-core --test versand_gegen_greenmail -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Der Absturz wird an jeder Stelle des Sendewegs nachgestellt
//! (`absturz_vormerken`): Der Kern bricht dort ab, ohne aufzuräumen, und ein
//! neuer Kern startet auf derselben Datenbank — wie nach einem Neustart.

mod hilfe;

use std::sync::Arc;
use std::time::Duration;

use hilfe::{Merker, Taschentresor};
use mail_core::entwurf::VERSAND_UNKLAR;
use mail_core::{
    Einrichtung, Entwurfsinhalt, Fehler, Kern, Kontoentwurf, Ordnerrolle, Protokoll, Schreibart,
    Sendestelle, Verbindungsdaten, Verschluesselung, absturz_vormerken,
};
use mail_proto::Kontobackend;

const BENUTZER: &str = "abgleich";

fn kern(verzeichnis: &std::path::Path, tresor: &Arc<Taschentresor>) -> Arc<Kern> {
    Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.to_string_lossy().into_owned(),
        },
        tresor.clone(),
        Arc::new(Merker::default()),
    )
    .expect("Kern")
}

async fn konto(kern: &Kern) -> String {
    kern.konto_anlegen(Kontoentwurf {
        absendername: None,
        beschriftung: "Versand".into(),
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
    .expect("anlegen")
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

/// Wie viele Mails mit diesem Betreff im Eingang liegen. Wartet, bis
/// `mindestens` da sind (höchstens 5 s), und schaut danach noch einmal: Eine
/// zweite Mail soll nicht unterwegs sein, wenn gezählt wird.
async fn im_eingang(betreff: &str, mindestens: usize) -> usize {
    let zaehlen = || async {
        server()
            .kopfzeilen("INBOX", None, u32::MAX)
            .await
            .expect("Bestand")
            .kopfzeilen
            .into_iter()
            .filter(|kopf| kopf.betreff == betreff)
            .count()
    };
    for _ in 0..20 {
        if zaehlen().await >= mindestens {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    tokio::time::sleep(Duration::from_millis(750)).await;
    zaehlen().await
}

fn betreff(was: &str) -> String {
    let jetzt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos();
    format!("{was} {jetzt}")
}

fn inhalt(konto_id: &str, betreff: &str) -> Entwurfsinhalt {
    Entwurfsinhalt {
        konto_id: konto_id.into(),
        art: Schreibart::Neu,
        bezug_nachricht_id: None,
        an: format!("{BENUTZER}@localhost"),
        kopie: String::new(),
        blindkopie: String::new(),
        betreff: betreff.into(),
        text: "Nur einmal, bitte.".into(),
        mit_signatur: false,
        dokument: None,
    }
}

/// Was nach dem Neustart von dem Entwurf zu sehen ist: (in der Liste,
/// Vorschau, `versand_unklar_seit`).
async fn nach_dem_neustart(kern: &Kern, konto_id: &str, id: &str) -> Option<(String, Option<i64>)> {
    let ordner = kern.ordner(konto_id.to_owned()).await.expect("Ordner");
    let entwuerfe = ordner
        .iter()
        .find(|ordner| ordner.rolle == Ordnerrolle::Entwuerfe)
        .expect("Entwürfe")
        .id
        .clone();
    let zeile = kern
        .entwuerfe(entwuerfe.clone())
        .await
        .expect("Liste")
        .into_iter()
        .find(|zeile| zeile.thread_id == format!("entwurf:{id}"))?;
    let offen = kern
        .entwurf_oeffnen(entwuerfe, zeile.thread_id)
        .await
        .expect("öffnen");
    Some((zeile.vorschau, offen.versand_unklar_seit))
}

/// Ein Durchgang: Senden, Absturz an `stelle`, Neustart, Abgleich, und die
/// Person drückt noch einmal „Senden". Gibt zurück, was dieser zweite Druck
/// ergab, und den Zustand dazwischen.
struct Durchgang {
    kern: Arc<Kern>,
    konto_id: String,
    id: String,
    betreff: String,
    nach_neustart: Option<(String, Option<i64>)>,
    zweiter_druck: Result<(), Fehler>,
    _verzeichnis: tempfile::TempDir,
}

async fn durchgang(stelle: Sendestelle) -> Durchgang {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let tresor = Arc::new(Taschentresor::default());
    let erster = kern(verzeichnis.path(), &tresor);
    let konto_id = konto(&erster).await;
    let betreff = betreff(&format!("Versand {stelle:?}"));
    let id = format!("absturz-{stelle:?}");
    erster
        .entwurf_speichern(id.clone(), 1, inhalt(&konto_id, &betreff))
        .await
        .expect("speichern");
    erster
        .entwuerfe_abgleichen(konto_id.clone())
        .await
        .expect("ablegen");

    absturz_vormerken(&id, stelle);
    let abgestuerzt = erster.entwurf_senden(id.clone()).await;
    assert!(
        matches!(&abgestuerzt, Err(Fehler::Speicher { grund }) if grund.contains("Absturz")),
        "{stelle:?}: der Absturz kam nicht: {abgestuerzt:?}"
    );
    drop(erster);

    // Neustart auf derselben Datenbank; der erste Abgleich läuft.
    let kern = kern(verzeichnis.path(), &tresor);
    kern.entwuerfe_abgleichen(konto_id.clone())
        .await
        .expect("Abgleich nach dem Neustart");
    let nach_neustart = nach_dem_neustart(&kern, &konto_id, &id).await;

    // Die Person sieht den Entwurf (oder nicht) und drückt noch einmal.
    let zweiter_druck = kern.entwurf_senden(id.clone()).await;
    Durchgang {
        kern,
        konto_id,
        id,
        betreff,
        nach_neustart,
        zweiter_druck,
        _verzeichnis: verzeichnis,
    }
}

/// Die Kopie des Entwurfs in „Drafts“ wegräumen — sonst sammeln sich dort
/// die Reste jedes Laufs.
async fn aufraeumen(d: &Durchgang) {
    d.kern
        .entwuerfe_abgleichen(d.konto_id.clone())
        .await
        .expect("räumen");
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn absturz_vor_dem_einliefern_die_person_entscheidet_und_es_kommt_eine_an() {
    let d = durchgang(Sendestelle::Vorgemerkt).await;
    let (vorschau, seit) = d.nach_neustart.clone().expect("der Entwurf steht noch");
    assert_eq!(vorschau, VERSAND_UNKLAR);
    assert!(seit.is_some());
    assert!(
        matches!(d.zweiter_druck, Err(Fehler::VersandUnklar { .. })),
        "{:?}",
        d.zweiter_druck
    );
    assert_eq!(im_eingang(&d.betreff, 0).await, 0, "nichts still gesendet");

    // „Nicht angekommen" — dann sendet sie ausdrücklich.
    d.kern
        .entwurf_versand_klaeren(d.id.clone(), false)
        .await
        .expect("klären");
    d.kern.entwurf_senden(d.id.clone()).await.expect("senden");
    assert_eq!(im_eingang(&d.betreff, 1).await, 1);
    aufraeumen(&d).await;
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn absturz_nach_dem_einliefern_sendet_nie_ein_zweites_mal() {
    let d = durchgang(Sendestelle::Eingeliefert).await;
    let (vorschau, seit) = d.nach_neustart.clone().expect("der Entwurf steht noch");
    assert_eq!(vorschau, VERSAND_UNKLAR);
    assert!(seit.is_some());
    assert!(
        matches!(d.zweiter_druck, Err(Fehler::VersandUnklar { .. })),
        "{:?}",
        d.zweiter_druck
    );
    assert_eq!(im_eingang(&d.betreff, 1).await, 1, "genau eine");

    // „Ist angekommen" — der Entwurf geht.
    d.kern
        .entwurf_versand_klaeren(d.id.clone(), true)
        .await
        .expect("klären");
    assert!(
        nach_dem_neustart(&d.kern, &d.konto_id, &d.id)
            .await
            .is_none()
    );
    assert_eq!(im_eingang(&d.betreff, 1).await, 1);
    aufraeumen(&d).await;
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn absturz_nach_der_ablage_schliesst_den_entwurf_von_selbst() {
    let d = durchgang(Sendestelle::Abgelegt).await;
    assert_eq!(
        d.nach_neustart, None,
        "in „Gesendet“ gefunden, also beendet"
    );
    assert!(
        matches!(d.zweiter_druck, Err(Fehler::NichtGefunden { .. })),
        "{:?}",
        d.zweiter_druck
    );
    assert_eq!(im_eingang(&d.betreff, 1).await, 1, "genau eine");
    aufraeumen(&d).await;
}

/// Ohne Absturz bleibt alles wie vorher: eine Mail, kein Entwurf, und die
/// Kopie in „Gesendet" trägt die Message-Id des Versuchs.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn ohne_absturz_eine_mail_und_ihre_kopie_in_gesendet() {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let tresor = Arc::new(Taschentresor::default());
    let kern = kern(verzeichnis.path(), &tresor);
    let konto_id = konto(&kern).await;
    let betreff = betreff("Versand glatt");
    kern.entwurf_speichern("glatt".into(), 1, inhalt(&konto_id, &betreff))
        .await
        .expect("speichern");
    kern.entwurf_senden("glatt".into()).await.expect("senden");
    assert_eq!(im_eingang(&betreff, 1).await, 1);
    assert!(nach_dem_neustart(&kern, &konto_id, "glatt").await.is_none());

    let ordner = server().ordner().await.expect("Ordner");
    let gesendet = ordner
        .iter()
        // GreenMail kennt kein SPECIAL-USE; der Kern legt „Sent" an.
        .find(|ordner| ordner.rolle.as_deref() == Some("sent") || ordner.pfad == "Sent")
        .expect("Gesendet")
        .pfad
        .clone();
    let kopf = server()
        .kopfzeilen(&gesendet, None, u32::MAX)
        .await
        .expect("Bestand")
        .kopfzeilen
        .into_iter()
        .find(|kopf| kopf.betreff == betreff)
        .expect("Kopie in Gesendet");
    let roh = server()
        .rohfassung(&gesendet, &kopf.kennung)
        .await
        .expect("Rohfassung");
    assert!(
        String::from_utf8_lossy(&roh).contains("Message-ID: <versand.glatt."),
        "die Kopie trägt die Kennung des Versuchs"
    );
}
