//! Eigene Dateien anhängen, gegen einen echten Server: senden → abgleichen
//! → der Anhang liegt byte-gleich im Eingang UND in „Gesendet".
//!
//! Gebraucht wird der GreenMail-Container mit dem Benutzer `anhaenge`
//! (Passwort `geheim`) und dessen Ordner „Gesendet". GreenMail legt nur
//! INBOX an; „Gesendet" einmal per IMAP-CREATE anlegen. Ein eigener
//! Benutzer, damit dieser Test nicht mit `konto_gegen_greenmail` um
//! denselben Bestand konkurriert.
//!
//! ```sh
//! cargo test -p mail-core --test anhaenge_gegen_greenmail -- --ignored --nocapture
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core::{
    Datei, Einrichtung, Ereignis, EreignisHoerer, Ergebnis, Kern, Kontoentwurf, Protokoll,
    Schreibart, Sendeauftrag, Tresor, Verbindungsdaten, Verschluesselung,
};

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

/// Merkt sich Störungen. Eine fehlgeschlagene Kopie in „Gesendet" meldet
/// der Kern nicht als Fehler von `senden` (die Mail ist ja unterwegs),
/// sondern als Störung — die soll der Test sehen.
#[derive(Default)]
struct Ohr {
    stoerungen: Mutex<Vec<String>>,
}

impl EreignisHoerer for Ohr {
    fn hoere(&self, ereignis: Ereignis) {
        if let Ereignis::Stoerung { text } = ereignis {
            self.stoerungen.lock().unwrap().push(text);
        }
    }
}

fn entwurf() -> Kontoentwurf {
    Kontoentwurf {
        absendername: Some("Anhangtest".into()),
        beschriftung: "Anhänge".into(),
        adresse: "anhaenge@localhost".into(),
        protokoll: Protokoll::Imap,
        verbindung: Verbindungsdaten {
            host: "localhost".into(),
            port: 3993,
            benutzer: "anhaenge".into(),
            verschluesselung: Verschluesselung::Tls,
            anmeldeart: mail_core::Anmeldeart::Passwort,
            anbieter: None,
            jmap_sitzung: None,
            smtp_host: Some("localhost".into()),
            smtp_port: Some(3465),
        },
        geheimnis: "geheim".into(),
    }
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `anhaenge`"]
async fn eigene_dateien_kommen_an_und_liegen_in_gesendet() {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let ohr = Arc::new(Ohr::default());
    let kern = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Taschentresor::default()),
        ohr.clone(),
    )
    .expect("Kern");
    let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");

    let ordner = kern.ordner(id.clone()).await.expect("Ordner");
    let eingang = ordner
        .iter()
        .find(|o| o.pfad.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX")
        .id
        .clone();
    let gesendet = ordner
        .iter()
        .find(|o| o.pfad.eq_ignore_ascii_case("Gesendet"))
        .expect("Ordner „Gesendet“ fehlt — einmal per IMAP-CREATE anlegen")
        .id
        .clone();

    // Ein eindeutiger Betreff je Lauf: Der Testserver sammelt an.
    let kennzeichen = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos();
    let betreff = format!("Anhangtest {kennzeichen}");

    // Binär, mit jedem Bytewert und Zeilenenden, die eine falsche Kodierung
    // verbiegen würde; dazu eine Textdatei mit Umlauten im Namen.
    let binaer: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
    let text = "Zeile 1\r\nZeile 2 mit ä\n.\nEnde".as_bytes().to_vec();
    kern.senden(Sendeauftrag {
        konto_id: id.clone(),
        art: Schreibart::Neu,
        bezug_nachricht_id: None,
        an: "anhaenge@localhost".into(),
        kopie: String::new(),
        blindkopie: String::new(),
        betreff: betreff.clone(),
        text: "Anbei zwei Dateien.".into(),
        dateien: vec![
            Datei {
                dateiname: "messwerte.bin".into(),
                medientyp: None,
                inhalt: binaer.clone(),
            },
            Datei {
                dateiname: "Übersicht März.txt".into(),
                medientyp: None,
                inhalt: text.clone(),
            },
        ],
    })
    .await
    .expect("senden");

    let stoerungen = ohr.stoerungen.lock().unwrap().clone();
    assert!(
        stoerungen.is_empty(),
        "Störungen beim Senden: {stoerungen:?}"
    );

    for (ordner_id, wo) in [(&eingang, "Eingang"), (&gesendet, "Gesendet")] {
        // GreenMail stellt zu, sobald SMTP fertig ist — aber nicht
        // zwingend, bevor die Antwort beim Client ist. Ein paar Versuche.
        let mut gefunden = None;
        for _ in 0..20 {
            kern.abgleichen(ordner_id.clone()).await.expect("Abgleich");
            let seite = kern
                .threads(ordner_id.clone(), None, 200)
                .await
                .expect("Liste");
            gefunden = seite.zeilen.into_iter().find(|z| z.betreff == betreff);
            if gefunden.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        let zeile = gefunden.unwrap_or_else(|| panic!("Mail fehlt in {wo}"));

        let nachrichten = kern
            .gespraech(ordner_id.clone(), zeile.thread_id.clone())
            .await
            .expect("Gespräch");
        let anhaenge: Vec<_> = nachrichten[0]
            .anhaenge
            .iter()
            .filter(|a| !a.inline)
            .collect();
        let namen: Vec<&str> = anhaenge.iter().map(|a| a.dateiname.as_str()).collect();
        assert_eq!(namen, ["messwerte.bin", "Übersicht März.txt"], "{wo}");

        let erster = kern.anhang(anhaenge[0].id.clone()).await.expect("Anhang 1");
        assert_eq!(erster.medientyp, "application/octet-stream", "{wo}");
        assert!(
            erster.inhalt == binaer,
            "{wo}: Binärdatei nicht byte-gleich"
        );

        let zweiter = kern.anhang(anhaenge[1].id.clone()).await.expect("Anhang 2");
        assert!(
            zweiter.medientyp.starts_with("text/plain"),
            "{wo}: {}",
            zweiter.medientyp
        );
        assert_eq!(zweiter.inhalt, text, "{wo}: Textdatei nicht byte-gleich");
        println!(
            "{wo}: beide Anhänge byte-gleich ({} + {} Bytes)",
            erster.inhalt.len(),
            zweiter.inhalt.len()
        );
    }
}
