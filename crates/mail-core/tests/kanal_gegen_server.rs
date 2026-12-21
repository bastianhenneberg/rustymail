//! Die Bausteine für den nanohive-Anschluss gegen echte Server: eine Antwort
//! als Entwurf ablegen (GreenMail) und die Marke (Dovecot, weil GreenMail
//! kein METADATA kann). Eigene Container, nicht der gemeinsame:
//!
//! ```sh
//! docker run -d --name rustymail-greenmail-antwort \
//!   -p 127.0.0.1:4465:3465 -p 127.0.0.1:4993:3993 \
//!   -e GREENMAIL_OPTS='-Dgreenmail.setup.test.all -Dgreenmail.users=antwort-marke:geheim@localhost -Dgreenmail.hostname=0.0.0.0' \
//!   greenmail/standalone:latest
//!
//! printf 'protocol imap {\n  imap_metadata = yes\n}\n' > metadata.conf
//! docker create --name rustymail-dovecot -p 127.0.0.1:6993:31993 \
//!   -e USER_PASSWORD='{PLAIN}geheim' dovecot/dovecot:latest
//! docker cp metadata.conf rustymail-dovecot:/etc/dovecot/conf.d/metadata.conf
//! docker start rustymail-dovecot
//!
//! cargo test -p mail-core --test kanal_gegen_server -- --ignored --test-threads=1
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_abholer::entwurf::{self, Antwortablage};
use mail_abholer::marke::{self, Einschaltung, Markenstand};
use mail_core::{
    Antwortauftrag, Einrichtung, Ereignis, EreignisHoerer, Ergebnis, Kern, Kontoentwurf,
    Ordnerrolle, Protokoll, Tresor, Verbindungsdaten, Verschluesselung,
};
use mail_proto::{Flagge, Kontobackend};

const BENUTZER: &str = "antwort-marke";
const GREENMAIL: u16 = 4993;
const GREENMAIL_SMTP: u16 = 4465;
const DOVECOT: u16 = 6993;
const SIGNATURMARKE: &str = "data-rustymail-signatur";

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

/// Ein Gerät: eigener Kern, eigenes Datenverzeichnis, dasselbe Postfach.
struct Geraet {
    kern: Arc<Kern>,
    konto_id: String,
    _verzeichnis: tempfile::TempDir,
}

async fn geraet(port: u16) -> Geraet {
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
            absendername: Some("Bastian Henneberg".into()),
            beschriftung: "Kanal".into(),
            adresse: format!("{BENUTZER}@localhost"),
            protokoll: Protokoll::Imap,
            verbindung: Verbindungsdaten {
                host: "localhost".into(),
                port,
                benutzer: BENUTZER.into(),
                verschluesselung: Verschluesselung::Tls,
                anmeldeart: mail_core::Anmeldeart::Passwort,
                anbieter: None,
                jmap_sitzung: None,
                smtp_host: Some("localhost".into()),
                smtp_port: Some(GREENMAIL_SMTP),
            },
            geheimnis: "geheim".into(),
        })
        .await
        .expect("anlegen");
    Geraet {
        kern,
        konto_id,
        _verzeichnis: verzeichnis,
    }
}

impl Geraet {
    async fn entwuerfe_ordner(&self) -> String {
        self.kern
            .ordner(self.konto_id.clone())
            .await
            .expect("Ordner")
            .into_iter()
            .find(|ordner| ordner.rolle == Ordnerrolle::Entwuerfe)
            .expect("Entwürfe-Ordner")
            .id
    }

    fn backend(&self) -> Arc<dyn Kontobackend> {
        self.kern
            .anschluss(&self.konto_id)
            .expect("Anschluss")
            .backend
    }

    async fn ablegen(&self, auftrag: Antwortauftrag) -> Antwortablage {
        let entwurf = self.kern.antwort_bauen(&auftrag).expect("bauen");
        entwurf::ablegen(&*self.backend(), &entwurf)
            .await
            .expect("ablegen")
    }

    async fn liegt(&self, aktion_id: &str) -> bool {
        let message_id = entwurf::message_id(aktion_id).expect("Id");
        entwurf::liegt(&*self.backend(), &message_id)
            .await
            .expect("nachsehen")
    }

    async fn gilt(&self, kennung: Option<String>) -> bool {
        marke::gilt(&*self.backend(), kennung.as_deref())
            .await
            .expect("gilt")
    }

    async fn einschalten(&self, name: &str, uebernehmen: bool) -> Einschaltung {
        marke::einschalten(&*self.backend(), name, "mail", uebernehmen)
            .await
            .expect("einschalten")
    }

    async fn stand(&self) -> Markenstand {
        marke::stand(&*self.backend()).await.expect("Stand")
    }

    async fn entfernen(&self) -> bool {
        marke::entfernen(&*self.backend()).await.expect("entfernen")
    }
}

fn server(port: u16) -> mail_proto::imap::ImapBackend {
    mail_proto::imap::ImapBackend::neu_ungeprueft(mail_proto::Zugang {
        host: "localhost".to_owned(),
        port,
        benutzer: BENUTZER.to_owned(),
        geheimnis: "geheim".to_owned(),
        verschluesselung: mail_proto::Verschluesselung::Tls,
        anmeldeart: mail_proto::Anmeldeart::Passwort,
        senden: None,
    })
}

async fn beim_server(pfad: &str, betreff: &str) -> Vec<(Vec<Flagge>, Vec<u8>)> {
    let server = server(GREENMAIL);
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
            gefunden.push((kopf.flaggen, roh));
        }
    }
    gefunden
}

fn eindeutig(was: &str) -> String {
    format!("{was}-{}", uuid_aus_uhr())
}

fn uuid_aus_uhr() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos()
}

fn auftrag(konto_id: &str, aktion_id: &str, betreff: &str) -> Antwortauftrag {
    Antwortauftrag {
        konto_id: konto_id.into(),
        aktion_id: aktion_id.into(),
        an: format!("Kundin <{BENUTZER}@localhost>"),
        betreff: betreff.into(),
        text: "Guten Tag,\r\n\r\nder Termin passt.".into(),
        antwort_auf: Some("<frage@beispiel.de>".into()),
        kette: vec!["anfang@beispiel.de".into()],
    }
}

/// Text, HTML und Bezug einer Mail: (Text, HTML, In-Reply-To, References).
fn gelesen(roh: &[u8]) -> (String, String, Vec<String>, Vec<String>) {
    let mail = mail_parser::MessageParser::default()
        .parse(roh)
        .expect("zerlegbar");
    let ids = |liste: Option<Vec<String>>| liste.unwrap_or_default();
    (
        mail.body_text(0).unwrap_or_default().replace("\r\n", "\n"),
        mail.body_html(0).unwrap_or_default().into_owned(),
        ids(mail
            .in_reply_to()
            .map(|liste| liste.iter().map(|id| id.to_string()).collect())),
        ids(mail
            .references()
            .map(|liste| liste.iter().map(|id| id.to_string()).collect())),
    )
}

#[tokio::test]
#[ignore = "braucht den eigenen GreenMail-Container (siehe Kopf)"]
async fn eine_antwort_wird_einmal_abgelegt_anderswo_geaendert_und_gesendet() {
    let dienst = geraet(GREENMAIL).await;
    let telefon = geraet(GREENMAIL).await;
    for (geraet, html) in [
        (&dienst, "<p>Signatur vom Dienst</p>"),
        (&telefon, "<p>Signatur vom Telefon</p>"),
    ] {
        geraet
            .kern
            .html_signatur_setzen(geraet.konto_id.clone(), html.into())
            .await
            .expect("Signatur");
    }
    let frage = eindeutig("Termin");
    let betreff = format!("Re: {frage}");
    let aktion = eindeutig("a");

    assert!(!dienst.liegt(&aktion).await);
    for _ in 0..2 {
        let ablage = dienst
            .ablegen(auftrag(&dienst.konto_id, &aktion, &frage))
            .await;
        assert_eq!(ablage, Antwortablage::Abgelegt);
    }
    assert!(dienst.liegt(&aktion).await);

    let ordner_id = telefon.entwuerfe_ordner().await;
    let pfad = ordner_id.split_once('/').expect("Konto/Pfad").1;
    let liegt = beim_server(pfad, &betreff).await;
    assert_eq!(liegt.len(), 1, "zweimal gerufen, einmal abgelegt");
    let (flaggen, roh) = &liegt[0];
    assert!(flaggen.contains(&Flagge::Entwurf), "{flaggen:?}");
    let (text, html, bezug, kette) = gelesen(roh);
    assert_eq!(html.matches(SIGNATURMARKE).count(), 1, "{html}");
    assert_eq!(text.matches("Signatur vom Dienst").count(), 1, "{text}");
    assert_eq!(bezug, ["frage@beispiel.de"]);
    assert_eq!(kette, ["anfang@beispiel.de", "frage@beispiel.de"]);

    // Das andere Gerät hat nichts als das Postfach.
    telefon
        .kern
        .abgleichen(ordner_id.clone())
        .await
        .expect("Abgleich");
    let zeile = telefon
        .kern
        .entwuerfe(ordner_id.clone())
        .await
        .expect("Liste")
        .into_iter()
        .find(|zeile| zeile.betreff == betreff)
        .expect("der Entwurf auf dem Telefon");
    let offen = telefon
        .kern
        .entwurf_oeffnen(ordner_id.clone(), zeile.thread_id)
        .await
        .expect("öffnen");
    assert_eq!(offen.inhalt.text, "Guten Tag,\n\nder Termin passt.");
    assert!(offen.inhalt.mit_signatur);
    assert_eq!(offen.inhalt.an, format!("Kundin <{BENUTZER}@localhost>"));

    let mut geaendert = offen.inhalt.clone();
    geaendert.text = "Guten Tag,\n\nder Termin passt nicht.".into();
    telefon
        .kern
        .entwurf_speichern(offen.id.clone(), offen.stand + 1, geaendert)
        .await
        .expect("speichern");
    telefon.kern.entwurf_senden(offen.id).await.expect("senden");
    telefon
        .kern
        .entwuerfe_abgleichen(telefon.konto_id.clone())
        .await
        .expect("räumen");
    assert!(beim_server(pfad, &betreff).await.is_empty());
    assert!(!dienst.liegt(&aktion).await, "gesendet, also nicht mehr da");

    let mut angekommen = Vec::new();
    for _ in 0..40 {
        angekommen = beim_server("INBOX", &betreff).await;
        if !angekommen.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(angekommen.len(), 1);
    let (text, html, bezug, kette) = gelesen(&angekommen[0].1);
    assert!(text.contains("der Termin passt nicht."), "{text}");
    assert_eq!(html.matches(SIGNATURMARKE).count(), 1, "{html}");
    for teil in [&text, &html] {
        assert_eq!(teil.matches("Signatur vom Telefon").count(), 1, "{teil}");
        assert!(!teil.contains("Signatur vom Dienst"), "{teil}");
    }
    assert_eq!(bezug, ["frage@beispiel.de"]);
    assert_eq!(kette, ["anfang@beispiel.de", "frage@beispiel.de"]);
}

#[tokio::test]
#[ignore = "braucht den eigenen GreenMail-Container (siehe Kopf)"]
async fn eine_klartext_signatur_steht_einmal_unter_dem_text() {
    let dienst = geraet(GREENMAIL).await;
    dienst
        .kern
        .signatur_setzen(dienst.konto_id.clone(), Some("Bastian\nTel. 123".into()))
        .await
        .expect("Signatur");
    let frage = eindeutig("Klartext");
    dienst
        .ablegen(auftrag(&dienst.konto_id, &eindeutig("a"), &frage))
        .await;
    let ordner_id = dienst.entwuerfe_ordner().await;
    dienst
        .kern
        .abgleichen(ordner_id.clone())
        .await
        .expect("Abgleich");
    let zeile = dienst
        .kern
        .entwuerfe(ordner_id.clone())
        .await
        .expect("Liste")
        .into_iter()
        .find(|zeile| zeile.betreff == format!("Re: {frage}"))
        .expect("der Entwurf");
    let offen = dienst
        .kern
        .entwurf_oeffnen(ordner_id, zeile.thread_id)
        .await
        .expect("öffnen");
    assert_eq!(
        offen.inhalt.text.trim_end(),
        "Guten Tag,\n\nder Termin passt.\n\n-- \nBastian\nTel. 123"
    );
    assert!(!offen.inhalt.mit_signatur, "sonst käme eine zweite dazu");
}

#[tokio::test]
#[ignore = "braucht den eigenen GreenMail-Container (siehe Kopf)"]
async fn ohne_metadata_gibt_es_keine_marke() {
    let dienst = geraet(GREENMAIL).await;
    assert_eq!(dienst.stand().await, Markenstand::Unbekannt);
    assert_eq!(
        dienst.einschalten("codingmachine", false).await,
        Einschaltung::OhneMarke
    );
    assert!(dienst.gilt(None).await);
    assert!(!dienst.entfernen().await);
}

async fn ordner_und_mails(port: u16) -> Vec<(String, usize)> {
    let server = server(port);
    let mut alle = Vec::new();
    for ordner in server.ordner().await.expect("Ordner") {
        let seite = server
            .kopfzeilen(&ordner.pfad, None, u32::MAX)
            .await
            .expect("Bestand");
        alle.push((ordner.pfad, seite.kopfzeilen.len()));
    }
    alle.sort();
    alle
}

#[tokio::test]
#[ignore = "braucht den Dovecot-Container mit METADATA (siehe Kopf)"]
async fn die_marke_wandert_und_hinterlaesst_im_postfach_nichts() {
    let a = geraet(DOVECOT).await;
    let b = geraet(DOVECOT).await;
    a.entfernen().await;
    let vorher = ordner_und_mails(DOVECOT).await;

    let Einschaltung::An(erste) = a.einschalten("Büro \"1\"", false).await else {
        panic!("nicht eingeschaltet");
    };
    assert_eq!(
        b.stand().await,
        Markenstand::An(erste.clone()),
        "das andere Gerät sieht Name, Kanal und Zeit"
    );
    assert_eq!(erste.geraet, "Büro \"1\"");
    assert_eq!(
        b.einschalten("laptop", false).await,
        Einschaltung::Belegt(erste.clone())
    );
    assert!(a.gilt(Some(erste.kennung.clone())).await);

    let Einschaltung::An(zweite) = b.einschalten("laptop", true).await else {
        panic!("nicht übernommen");
    };
    assert!(!a.gilt(Some(erste.kennung)).await, "das erste hört auf");
    assert!(b.gilt(Some(zweite.kennung.clone())).await);
    assert_eq!(ordner_und_mails(DOVECOT).await, vorher, "nichts Sichtbares");

    // Abschalten geht vom anderen Gerät aus.
    assert!(
        a.entfernen().await
    );
    assert!(!b.gilt(Some(zweite.kennung)).await);
}

/// Beide fangen im selben Augenblick an. Danach darf genau eines abholen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "braucht den Dovecot-Container mit METADATA (siehe Kopf)"]
async fn zwei_geraete_gleichzeitig_und_genau_eines_bleibt() {
    let a = Arc::new(geraet(DOVECOT).await);
    let b = Arc::new(geraet(DOVECOT).await);
    let mut beide_schrieben = 0;
    for runde in 0..50 {
        a.entfernen().await;
        // Beide Verbindungen sind danach warm.
        b.stand().await;
        let start = Arc::new(tokio::sync::Barrier::new(2));
        let einschalten = |geraet: &Arc<Geraet>, name: &'static str| {
            let (geraet, start) = (geraet.clone(), start.clone());
            tokio::spawn(async move {
                start.wait().await;
                geraet.einschalten(name, false).await
            })
        };
        let (bei_a, bei_b) = (einschalten(&a, "a"), einschalten(&b, "b"));
        let (bei_a, bei_b) = (bei_a.await.expect("a"), bei_b.await.expect("b"));

        let mut holen_ab = 0;
        for (geraet, ergebnis) in [(&a, &bei_a), (&b, &bei_b)] {
            if let Einschaltung::An(marke) = ergebnis {
                holen_ab += u32::from(geraet.gilt(Some(marke.kennung.clone())).await);
            }
        }
        assert_eq!(holen_ab, 1, "Runde {runde}: {bei_a:?} / {bei_b:?}");
        let an = |e: &Einschaltung| matches!(e, Einschaltung::An(_));
        beide_schrieben += u32::from(an(&bei_a) && an(&bei_b));
    }
    println!("In {beide_schrieben} von 50 Runden meldeten zunächst beide „an“.");
    a.entfernen().await;
}
