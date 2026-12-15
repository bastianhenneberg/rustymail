//! Entwürfe gegen einen echten IMAP-Server — Benutzer `abgleich` im
//! GreenMail-Container.
//!
//! ```sh
//! cargo test -p mail-core --test entwuerfe_gegen_greenmail -- --ignored --nocapture --test-threads=1
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core::{
    Datei, Einrichtung, Entwurfsinhalt, Ereignis, EreignisHoerer, Ergebnis, Kern, Kontoentwurf,
    Ordnerrolle, Protokoll, Schreibart, Tresor, Verbindungsdaten, Verschluesselung,
};
use mail_proto::{Flagge, Fundort, Kontobackend};

const BENUTZER: &str = "abgleich";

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
    entwuerfe: String,
    eingang: String,
    verzeichnis: tempfile::TempDir,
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
            beschriftung: "Entwürfe".into(),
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
    // Der erste Entwurf legt den Ordner an, falls der Server keinen hat.
    kern.entwurf_speichern("vorlauf".into(), 1, inhalt(&konto_id, "Vorlauf", "x"))
        .await
        .expect("Vorlauf");
    kern.entwuerfe_abgleichen(konto_id.clone())
        .await
        .expect("Vorlauf ablegen");
    kern.entwurf_verwerfen("vorlauf".into())
        .await
        .expect("Vorlauf weg");
    kern.entwuerfe_abgleichen(konto_id.clone())
        .await
        .expect("Vorlauf räumen");
    let ordner = kern.ordner(konto_id.clone()).await.expect("Ordner");
    let mit_rolle = |rolle: Ordnerrolle| {
        ordner
            .iter()
            .find(|ordner| ordner.rolle == rolle)
            .unwrap_or_else(|| panic!("kein Ordner mit Rolle {rolle:?}"))
            .id
            .clone()
    };
    Geraet {
        entwuerfe: mit_rolle(Ordnerrolle::Entwuerfe),
        eingang: mit_rolle(Ordnerrolle::Eingang),
        kern,
        konto_id,
        verzeichnis,
    }
}

fn inhalt(konto_id: &str, betreff: &str, text: &str) -> Entwurfsinhalt {
    Entwurfsinhalt {
        konto_id: konto_id.into(),
        art: Schreibart::Neu,
        bezug_nachricht_id: None,
        an: format!("{BENUTZER}@localhost"),
        kopie: String::new(),
        blindkopie: String::new(),
        betreff: betreff.into(),
        text: text.into(),
        mit_signatur: false,
        dokument: None,
    }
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

/// Was wirklich auf dem Server liegt: (UID, Flaggen, Rohfassung), nur mit
/// diesem Betreff.
async fn beim_server(pfad: &str, betreff: &str) -> Vec<(String, Vec<Flagge>, String)> {
    let server = server();
    let seite = server
        .kopfzeilen(pfad, None, u32::MAX)
        .await
        .expect("Bestand");
    let mut gefunden = Vec::new();
    for kopf in seite.kopfzeilen {
        if kopf.betreff == betreff {
            let roh = server
                .rohfassung(pfad, &kopf.kennung)
                .await
                .expect("Rohfassung");
            gefunden.push((
                kopf.kennung,
                kopf.flaggen,
                String::from_utf8_lossy(&roh).into_owned(),
            ));
        }
    }
    gefunden
}

fn pfad(ordner_id: &str) -> &str {
    ordner_id.split_once('/').expect("Konto/Pfad").1
}

fn betreff(was: &str) -> String {
    let jetzt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos();
    format!("{was} {jetzt}")
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn ein_entwurf_wird_abgelegt_ersetzt_und_verschwindet_beim_senden() {
    let g = geraet().await;
    let betreff = betreff("Entwurf");
    let ordner = pfad(&g.entwuerfe);

    g.kern
        .entwurf_speichern(
            "e".into(),
            1,
            inhalt(&g.konto_id, &betreff, "erste Fassung"),
        )
        .await
        .expect("speichern");
    g.kern
        .entwuerfe_abgleichen(g.konto_id.clone())
        .await
        .expect("ablegen");
    let liegt = beim_server(ordner, &betreff).await;
    assert_eq!(liegt.len(), 1);
    assert!(
        liegt[0].1.contains(&Flagge::Entwurf),
        "ohne \\Draft: {:?}",
        liegt[0].1
    );
    assert!(liegt[0].2.contains("erste Fassung"));

    g.kern
        .entwurf_speichern(
            "e".into(),
            2,
            inhalt(&g.konto_id, &betreff, "zweite Fassung"),
        )
        .await
        .expect("speichern");
    g.kern
        .entwurf_anhaengen(
            "e".into(),
            vec![Datei {
                dateiname: "plan.txt".into(),
                medientyp: None,
                inhalt: b"Der Plan".to_vec(),
            }],
        )
        .await
        .expect("anhängen");
    // Jeder Abgleich nimmt es mit, auch der eines anderen Ordners.
    g.kern
        .abgleichen(g.eingang.clone())
        .await
        .expect("Abgleich");
    let liegt = beim_server(ordner, &betreff).await;
    assert_eq!(liegt.len(), 1, "ersetzt, nicht verdoppelt");
    assert!(liegt[0].2.contains("zweite Fassung"));
    assert!(liegt[0].2.contains("plan.txt"));

    // Auch in der Liste genau einmal, nachdem der Ordner abgeglichen ist.
    g.kern
        .abgleichen(g.entwuerfe.clone())
        .await
        .expect("Abgleich");
    let zeilen = g.kern.entwuerfe(g.entwuerfe.clone()).await.expect("Liste");
    assert_eq!(zeilen.iter().filter(|z| z.betreff == betreff).count(), 1);

    g.kern.entwurf_senden("e".into()).await.expect("senden");
    g.kern
        .entwuerfe_abgleichen(g.konto_id.clone())
        .await
        .expect("räumen");
    assert!(beim_server(ordner, &betreff).await.is_empty());
    let mut angekommen = Vec::new();
    for _ in 0..20 {
        angekommen = beim_server("INBOX", &betreff).await;
        if !angekommen.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(angekommen.len(), 1);
    assert!(angekommen[0].2.contains("zweite Fassung"));
    assert!(angekommen[0].2.contains("plan.txt"));
    assert!(!angekommen[0].2.contains("Message-ID: <entwurf."));
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn zwei_geraete_schreiben_am_selben_entwurf() {
    let rechner = geraet().await;
    let telefon = geraet().await;
    let betreff = betreff("Zwei Geräte");
    let ordner = pfad(&rechner.entwuerfe);

    rechner
        .kern
        .entwurf_speichern(
            "r".into(),
            1,
            inhalt(&rechner.konto_id, &betreff, "am Rechner"),
        )
        .await
        .expect("speichern");
    rechner
        .kern
        .abgleichen(rechner.entwuerfe.clone())
        .await
        .expect("ablegen und sehen");

    let finden = |zeilen: Vec<mail_core::ThreadZeile>| {
        zeilen
            .into_iter()
            .filter(|zeile| zeile.betreff == betreff)
            .collect::<Vec<_>>()
    };
    telefon
        .kern
        .abgleichen(telefon.entwuerfe.clone())
        .await
        .expect("Abgleich");
    let zeilen = finden(
        telefon
            .kern
            .entwuerfe(telefon.entwuerfe.clone())
            .await
            .expect("Liste"),
    );
    assert_eq!(zeilen.len(), 1);
    let offen = telefon
        .kern
        .entwurf_oeffnen(telefon.entwuerfe.clone(), zeilen[0].thread_id.clone())
        .await
        .expect("öffnen");
    assert_eq!(offen.inhalt.text.trim_end(), "am Rechner");
    let mut weiter = offen.inhalt.clone();
    weiter.text = "am Telefon weiter".into();
    telefon
        .kern
        .entwurf_speichern(offen.id.clone(), offen.stand + 1, weiter)
        .await
        .expect("speichern");
    telefon
        .kern
        .entwuerfe_abgleichen(telefon.konto_id.clone())
        .await
        .expect("ersetzen");
    let liegt = beim_server(ordner, &betreff).await;
    assert_eq!(liegt.len(), 1, "der fremde wurde ersetzt");
    assert!(liegt[0].2.contains("am Telefon weiter"));

    // Der Rechner zeigt die neue Fassung, und seine alte nicht mehr.
    rechner
        .kern
        .abgleichen(rechner.entwuerfe.clone())
        .await
        .expect("Abgleich");
    let zeilen = finden(
        rechner
            .kern
            .entwuerfe(rechner.entwuerfe.clone())
            .await
            .expect("Liste"),
    );
    assert_eq!(zeilen.len(), 1);
    let offen = rechner
        .kern
        .entwurf_oeffnen(rechner.entwuerfe.clone(), zeilen[0].thread_id.clone())
        .await
        .expect("öffnen");
    assert_eq!(offen.inhalt.text.trim_end(), "am Telefon weiter");

    rechner
        .kern
        .entwurf_verwerfen(offen.id)
        .await
        .expect("verwerfen");
    rechner
        .kern
        .entwuerfe_abgleichen(rechner.konto_id.clone())
        .await
        .expect("räumen");
    assert!(beim_server(ordner, &betreff).await.is_empty());
}

/// Die App stirbt, nachdem der Server die Nachricht angenommen hat und bevor
/// sie das weiss.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn ein_abbruch_mitten_im_ablegen_hinterlaesst_keine_doppelten() {
    let g = geraet().await;
    let betreff = betreff("Abbruch");
    let ordner = pfad(&g.entwuerfe);
    g.kern
        .entwurf_speichern("e".into(), 1, inhalt(&g.konto_id, &betreff, "Text"))
        .await
        .expect("speichern");
    let message_id = "entwurf.e.abbruch@rustymail";
    mail_store::Speicher::oeffnen(&g.verzeichnis.path().join("postfach.sqlite3"))
        .expect("Datenbank")
        .entwurf_kopie_vormerken("e", &g.entwuerfe, message_id)
        .expect("vormerken");
    server()
        .anhaengen(
            ordner,
            format!(
                "From: {BENUTZER}@localhost\r\nSubject: {betreff}\r\n\
                 Message-ID: <{message_id}>\r\n\r\nText\r\n"
            )
            .as_bytes(),
            1_797_000_000_000,
            &[Flagge::Entwurf],
        )
        .await
        .expect("einlegen");

    g.kern
        .entwuerfe_abgleichen(g.konto_id.clone())
        .await
        .expect("nachholen");
    let liegt = beim_server(ordner, &betreff).await;
    assert_eq!(liegt.len(), 1);
    assert!(!liegt[0].2.contains(message_id), "die abgebrochene ist weg");
    g.kern.entwurf_verwerfen("e".into()).await.expect("weg");
    g.kern
        .entwuerfe_abgleichen(g.konto_id.clone())
        .await
        .expect("räumen");
}

/// Nach einem Umzug des Ordners zeigt dieselbe UID auf eine fremde Mail.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn bei_anderer_uidvalidity_wird_nichts_geloescht() {
    let g = geraet().await;
    let betreff = betreff("Fremd");
    let ordner = pfad(&g.entwuerfe);
    let server = server();
    let message_id = format!("fremd.{}@beispiel.de", betreff.replace(' ', "."));
    let fundort = server
        .anhaengen_und_finden(
            ordner,
            format!("Subject: {betreff}\r\nMessage-ID: <{message_id}>\r\n\r\nText\r\n").as_bytes(),
            1_797_000_000_000,
            &[],
            &message_id,
        )
        .await
        .expect("einlegen")
        .expect("GreenMail findet über die Message-Id");
    let verkehrt = Fundort {
        uidvalidity: fundort.uidvalidity.map(|wert| wert + 1),
        ..fundort.clone()
    };
    assert!(
        !server
            .endgueltig_loeschen(ordner, &verkehrt)
            .await
            .expect("ablehnen")
    );
    assert_eq!(beim_server(ordner, &betreff).await.len(), 1);
    assert!(
        server
            .endgueltig_loeschen(ordner, &fundort)
            .await
            .expect("löschen")
    );
    assert!(beim_server(ordner, &betreff).await.is_empty());
}
