//! Suche beim Server, gegen einen echten: Eine Mail in einem Ordner, der nie
//! abgeglichen wurde, findet die lokale Suche nicht — „Auch auf dem Server
//! suchen" findet sie, legt sie ab und zeigt sie über die lokale Suche.
//!
//! Gebraucht wird der GreenMail-Container mit dem Benutzer `anhaenge`
//! (Passwort `geheim`). Der Test legt seinen Ordner selbst an und eine Mail
//! mit eindeutigen Wörtern hinein; der Testserver sammelt an, gesucht wird
//! nur nach den Wörtern dieses Laufs.
//!
//! ```sh
//! cargo test -p mail-core --test suche_gegen_greenmail -- --ignored --nocapture
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core::{
    Einrichtung, Ereignis, EreignisHoerer, Ergebnis, Kern, Kontoentwurf, Protokoll, Tresor,
    Verbindungsdaten, Verschluesselung,
};
use mail_proto::imap::ImapBackend;
use mail_proto::{Anmeldeart, Kontobackend, Zugang};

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

fn entwurf() -> Kontoentwurf {
    Kontoentwurf {
        absendername: Some("Suchtest".into()),
        beschriftung: "Suche".into(),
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

fn postfach() -> ImapBackend {
    ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".into(),
        port: 3993,
        benutzer: "anhaenge".into(),
        geheimnis: "geheim".into(),
        verschluesselung: mail_proto::Verschluesselung::Tls,
        anmeldeart: Anmeldeart::Passwort,
        senden: None,
    })
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `anhaenge`"]
async fn eine_nie_abgeglichene_mail_findet_nur_die_suche_beim_server() {
    let kennzeichen = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos();
    // Nur im Text, nicht im Betreff — und eines mit Umlaut, das als Literal
    // mit CHARSET UTF-8 hinausgeht.
    let wort = format!("Kellerfund{kennzeichen}");
    let umlautwort = format!("Größenänderung{kennzeichen}");
    let ordner = "Serversuche";

    // Eine alte Mail direkt beim Server ablegen, an der App vorbei: wie
    // Post von 2019, die der Abgleich nie holt.
    let server = postfach();
    server.ordner_anlegen(ordner).await.expect("Ordner anlegen");
    let roh = format!(
        "From: Archiv <archiv@localhost>\r\n\
         To: anhaenge@localhost\r\n\
         Subject: Alte Unterlagen\r\n\
         Date: Mon, 4 Mar 2019 09:00:00 +0100\r\n\
         Message-ID: <suche.{kennzeichen}@localhost>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         Content-Transfer-Encoding: 8bit\r\n\
         \r\n\
         Im Keller lag noch etwas: {wort}.\r\n\
         Dazu die {umlautwort} vom Frühjahr.\r\n"
    );
    server
        .anhaengen(ordner, roh.as_bytes(), 1_551_686_400_000, &[])
        .await
        .expect("einlegen");

    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let kern = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Taschentresor::default()),
        Arc::new(Taub),
    )
    .expect("Kern");
    let konto = kern.konto_anlegen(entwurf()).await.expect("anlegen");

    // Gegenprobe: lokal liegt nichts davon.
    let lokal = kern
        .suchen(konto.clone(), wort.clone(), 50)
        .await
        .expect("lokal suchen");
    assert!(lokal.nur_lokal);
    assert_eq!(lokal.treffer.len(), 0, "lokal darf sie nicht liegen");

    // Beim Server: gefunden, im richtigen Ordner, mit Ausschnitt.
    let beim_server = kern
        .suchen_auf_server(konto.clone(), wort.clone(), 50)
        .await
        .expect("beim Server suchen");
    assert!(!beim_server.nur_lokal);
    assert_eq!(beim_server.abfrage, wort);
    println!(
        "Serversuche: {} Treffer, nicht durchsucht: {:?}",
        beim_server.treffer.len(),
        beim_server.nicht_durchsucht
    );
    assert_eq!(beim_server.treffer.len(), 1);
    let treffer = &beim_server.treffer[0];
    assert_eq!(treffer.ordner_id, format!("{konto}/{ordner}"));
    assert_eq!(treffer.zeile.betreff, "Alte Unterlagen");
    assert!(
        treffer.ausschnitt.iter().any(|stueck| stueck.hervorgehoben
            && stueck.text.to_lowercase().contains(&wort.to_lowercase())),
        "Körper geholt, Wort hervorgehoben: {:?}",
        treffer.ausschnitt
    );
    assert!(beim_server.nicht_durchsucht.is_empty());

    // Danach liegt sie hier: Die lokale Suche findet sie ohne Netz.
    let danach = kern
        .suchen(konto.clone(), wort.clone(), 50)
        .await
        .expect("wieder lokal");
    assert_eq!(danach.treffer.len(), 1);

    // Mit Umlaut, so wie getippt.
    let umlaut = kern
        .suchen_auf_server(konto.clone(), umlautwort.clone(), 50)
        .await
        .expect("Umlaut beim Server");
    assert_eq!(umlaut.treffer.len(), 1, "{umlautwort} beim Server");
    assert_eq!(umlaut.treffer[0].ordner_id, format!("{konto}/{ordner}"));

    // Zweimal gesucht legt nichts doppelt an.
    let noch_einmal = kern
        .suchen_auf_server(konto.clone(), wort.clone(), 50)
        .await
        .expect("noch einmal");
    assert_eq!(noch_einmal.treffer.len(), 1);
    assert_eq!(noch_einmal.treffer[0].zeile.anzahl, 1);
}
