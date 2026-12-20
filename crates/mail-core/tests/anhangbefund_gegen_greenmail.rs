//! Die Büroklammer in der Liste (#11665), gegen einen echten IMAP-Server.
//! Benutzer `anhang` (Passwort `geheim`); jeder Test legt sich einen eigenen
//! Ordner an. Der Port steht in `RUSTYMAIL_GREENMAIL_PORT`, sonst 3993.
//!
//! ```sh
//! cargo test -p mail-core --test anhangbefund_gegen_greenmail -- --ignored --nocapture
//! ```

mod hilfe;

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use hilfe::{Merker, Taschentresor, messen, zaehlende_leitung};
use mail_core::{
    Anmeldeart, Einrichtung, Kern, Kontoentwurf, Listenfilter, Protokoll, Verbindungsdaten,
    Verschluesselung,
};
use mail_proto::imap::ImapBackend;
use mail_proto::{Flagge, Kontobackend};

const BENUTZER: &str = "anhang";

fn port() -> u16 {
    std::env::var("RUSTYMAIL_GREENMAIL_PORT")
        .ok()
        .and_then(|wert| wert.parse().ok())
        .unwrap_or(3993)
}

fn geraet() -> ImapBackend {
    ImapBackend::neu_ungeprueft(mail_proto::Zugang {
        host: "localhost".into(),
        port: port(),
        benutzer: BENUTZER.into(),
        geheimnis: "geheim".into(),
        verschluesselung: mail_proto::Verschluesselung::Tls,
        anmeldeart: mail_proto::Anmeldeart::Passwort,
        senden: None,
    })
}

struct Aufbau {
    kern: Arc<Kern>,
    ordner: String,
    verzeichnis: tempfile::TempDir,
}

impl Aufbau {
    async fn neu(pfad: &str) -> Self {
        Self::ueber(port(), pfad).await
    }

    async fn ueber(port: u16, pfad: &str) -> Self {
        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = Kern::neu(
            Einrichtung {
                datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
            },
            Arc::new(Taschentresor::default()),
            Arc::new(Merker::default()),
        )
        .expect("Kern");
        let konto = kern
            .konto_anlegen(Kontoentwurf {
                absendername: None,
                beschriftung: "Anhang".into(),
                adresse: format!("{BENUTZER}@localhost"),
                protokoll: Protokoll::Imap,
                verbindung: Verbindungsdaten {
                    host: "localhost".into(),
                    port,
                    benutzer: BENUTZER.into(),
                    verschluesselung: Verschluesselung::Tls,
                    anmeldeart: Anmeldeart::Passwort,
                    anbieter: None,
                    jmap_sitzung: None,
                    smtp_host: None,
                    smtp_port: None,
                },
                geheimnis: "geheim".into(),
            })
            .await
            .expect("anlegen");
        Self {
            kern,
            ordner: format!("{konto}/{pfad}"),
            verzeichnis,
        }
    }

    async fn abgleichen(&self) {
        let fertig = self.kern.abgleichen(self.ordner.clone()).await;
        fertig.expect("Abgleich");
    }

    /// Betreff und Büroklammer, neueste zuerst.
    async fn liste(&self, filter: Listenfilter) -> Vec<(String, bool)> {
        let mut zeilen = Vec::new();
        let mut marke = None;
        loop {
            let seite = self
                .kern
                .gespraechsliste(self.ordner.clone(), filter, marke, 3, None)
                .await
                .expect("Liste");
            zeilen.extend(
                seite
                    .zeilen
                    .into_iter()
                    .map(|zeile| (zeile.betreff, zeile.hat_anhang)),
            );
            marke = seite.weitere_marke;
            if marke.is_none() {
                return zeilen;
            }
        }
    }

    fn sql(&self, befehl: &str) -> usize {
        mail_store::Speicher::oeffnen(&self.verzeichnis.path().join("postfach.sqlite3"))
            .expect("Datenbank")
            .verbindung()
            .execute(befehl, [])
            .expect(befehl)
    }
}

const TEXT: &str = "Content-Type: text/plain; charset=utf-8\r\n\r\nHallo\r\n";
const HTML: &str =
    "Content-Type: text/html; charset=utf-8\r\n\r\n<p>Hallo <img src=\"cid:logo@x\"></p>\r\n";
const LOGO: &str = "Content-Type: image/png; name=\"logo.png\"\r\nContent-ID: <logo@x>\r\n\
     Content-Disposition: inline; filename=\"logo.png\"\r\nContent-Transfer-Encoding: base64\r\n\r\n\
     iVBORw0K\r\n";

fn mehrteilig(art: &str, teile: &[&str]) -> String {
    let teile: String = teile
        .iter()
        .map(|teil| format!("--{art}\r\n{teil}\r\n"))
        .collect();
    format!("Content-Type: multipart/{art}; boundary=\"{art}\"\r\n\r\n{teile}--{art}--\r\n")
}

fn datei(typ: &str, name: &str, dazu: &str) -> String {
    format!(
        "Content-Type: {typ}; name=\"{name}\"\r\n{dazu}Content-Disposition: attachment; \
         filename=\"{name}\"\r\nContent-Transfer-Encoding: base64\r\n\r\nVGVzdA==\r\n"
    )
}

/// Name, Inhalt, und ob er eine Büroklammer trägt.
fn faelle() -> Vec<(&'static str, String, bool)> {
    let pdf = datei("application/pdf", "Rechnung.pdf", "");
    let gmail = datei("application/pdf", "Gmail.pdf", "Content-ID: <f_m1x>\r\n");
    let p7s = datei("application/pkcs7-signature", "smime.p7s", "");
    let mit_logo = mehrteilig(
        "related",
        &[&mehrteilig("alternative", &[TEXT, HTML]), LOGO],
    );
    let innen = format!(
        "Content-Type: message/rfc822\r\n\r\nSubject: innen\r\nMIME-Version: 1.0\r\n{mit_logo}"
    );
    vec![
        ("nur Text", TEXT.to_owned(), false),
        ("PDF", mehrteilig("mixed", &[TEXT, &pdf]), true),
        ("Logo", mit_logo.clone(), false),
        (
            "Logo und PDF",
            mehrteilig("mixed", &[&mit_logo, &pdf]),
            true,
        ),
        ("Weiterleitung", mehrteilig("mixed", &[TEXT, &innen]), true),
        ("SMIME", mehrteilig("signed", &[TEXT, &p7s]), false),
        ("Gmail", mehrteilig("mixed", &[TEXT, &gmail]), true),
    ]
}

async fn ordner_mit(zweck: &str, mails: &[(String, String)]) -> String {
    let jetzt = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let pfad = format!("{zweck}{}", jetzt.as_nanos());
    let geraet = geraet();
    geraet.ordner_anlegen(&pfad).await.expect("Ordner");
    for (n, (betreff, inhalt)) in mails.iter().enumerate() {
        let am = 1_700_000_000 + n as i64 * 3_600;
        let roh = format!(
            "From: Eva <eva@beispiel.de>\r\nTo: {BENUTZER}@localhost\r\nSubject: {betreff}\r\n\
             Message-ID: <{pfad}-{n}@beispiel.de>\r\nDate: {}\r\nMIME-Version: 1.0\r\n{inhalt}",
            mail_parser::DateTime::from_timestamp(am).to_rfc822()
        );
        geraet
            .anhaengen(&pfad, roh.as_bytes(), am * 1_000, &[Flagge::Gelesen])
            .await
            .expect("einlegen");
    }
    pfad
}

async fn mit_faellen(zweck: &str) -> (Aufbau, Vec<(String, bool)>) {
    let mails: Vec<_> = faelle()
        .into_iter()
        .map(|(name, inhalt, _)| (name.to_owned(), inhalt))
        .collect();
    let aufbau = Aufbau::neu(&ordner_mit(zweck, &mails).await).await;
    let soll = faelle()
        .into_iter()
        .rev()
        .map(|(name, _, hat_anhang)| (name.to_owned(), hat_anhang))
        .collect();
    (aufbau, soll)
}

/// Gleich nach dem Abgleich, ohne eine Mail zu öffnen — und nach dem Laden
/// aller Körper unverändert: Server und Mail sagen dasselbe.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn die_bueroklammer_steht_nach_dem_abgleich_und_bleibt_beim_oeffnen() {
    let (aufbau, soll) = mit_faellen("Faelle").await;
    aufbau.abgleichen().await;
    assert_eq!(aufbau.liste(Listenfilter::Alle).await, soll);
    let mit_anhang: Vec<_> = soll.iter().filter(|(_, hat)| *hat).cloned().collect();
    assert_eq!(aufbau.liste(Listenfilter::MitAnhang).await, mit_anhang);

    let geladen = aufbau.kern.vorladen(aufbau.ordner.clone(), 50).await;
    assert_eq!(geladen.expect("Körper"), soll.len() as u32);
    assert_eq!(aufbau.liste(Listenfilter::Alle).await, soll);
}

/// Was der Server über den Aufbau sagt, gilt nur, bis die Mail selbst da ist.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn der_geladene_koerper_berichtigt_in_beide_richtungen() {
    let (aufbau, soll) = mit_faellen("Beide").await;
    aufbau.abgleichen().await;
    aufbau.sql("UPDATE nachrichten SET hat_anhang = 1 - hat_anhang");
    let verkehrt: Vec<_> = soll
        .iter()
        .map(|(name, hat)| (name.clone(), !hat))
        .collect();
    // Ein weiterer Abgleich fragt nicht noch einmal.
    aufbau.abgleichen().await;
    assert_eq!(aufbau.liste(Listenfilter::Alle).await, verkehrt);
    aufbau
        .kern
        .vorladen(aufbau.ordner.clone(), 50)
        .await
        .expect("Körper");
    assert_eq!(aufbau.liste(Listenfilter::Alle).await, soll);
}

/// 450 Mails, jede dritte mit PDF: Das Gerät kennt 400 davon aus der Zeit vor
/// dieser Fassung. Ein Abgleich trägt alle nach, auch die nachgeholten.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn der_bestand_wird_einmal_nachgetragen() {
    let pdf = mehrteilig("mixed", &[TEXT, &datei("application/pdf", "a.pdf", "")]);
    let mails: Vec<_> = (0..450)
        .map(|n| {
            let inhalt = if n % 3 == 0 {
                pdf.clone()
            } else {
                TEXT.to_owned()
            };
            (format!("Mail {n}"), inhalt)
        })
        .collect();
    let aufbau = Aufbau::neu(&ordner_mit("Bestand", &mails).await).await;
    aufbau.abgleichen().await;
    let nachholen = || async {
        let schub = aufbau.kern.aeltere_nachholen(aufbau.ordner.clone()).await;
        schub.expect("Nachholen").neue
    };
    assert_eq!(nachholen().await, 200);
    let erwartet = |ab: usize| -> Vec<(String, bool)> {
        (ab..450)
            .rev()
            .filter(|n| n % 3 == 0)
            .map(|n| (format!("Mail {n}"), true))
            .collect()
    };
    assert_eq!(aufbau.liste(Listenfilter::MitAnhang).await, erwartet(50));

    // So sieht es auf einem Gerät nach der Wanderung aus.
    aufbau.sql("UPDATE nachrichten SET hat_anhang = 0, anhang_bekannt = 0");
    assert!(aufbau.liste(Listenfilter::MitAnhang).await.is_empty());
    aufbau.abgleichen().await;
    assert_eq!(aufbau.liste(Listenfilter::MitAnhang).await, erwartet(50));

    assert_eq!(nachholen().await, 50);
    assert_eq!(aufbau.liste(Listenfilter::MitAnhang).await, erwartet(0));
    assert_eq!(
        aufbau.sql("UPDATE nachrichten SET anhang_bekannt = 1 WHERE anhang_bekannt = 0"),
        0
    );
}

/// Was es kostet, den Bestand eines Ordners nachzutragen. Der Ordner steht in
/// `RUSTYMAIL_MESSORDNER` und ist vorher zu füllen.
#[tokio::test]
#[ignore = "Messung, kein Urteil"]
async fn messung_nachtragen() {
    let Ok(pfad) = std::env::var("RUSTYMAIL_MESSORDNER") else {
        println!("RUSTYMAIL_MESSORDNER fehlt");
        return;
    };
    let (leitung, bytes) = zaehlende_leitung(port()).await;
    let aufbau = Aufbau::ueber(leitung, &pfad).await;
    aufbau.abgleichen().await;
    while aufbau
        .kern
        .aeltere_nachholen(aufbau.ordner.clone())
        .await
        .expect("Nachholen")
        .weitere_beim_server
    {}
    for _ in 0..5 {
        messen("ruhiger Abgleich", &bytes, aufbau.abgleichen()).await;
        let offen = aufbau.sql("UPDATE nachrichten SET hat_anhang = 0, anhang_bekannt = 0");
        messen(&format!("{offen} nachtragen"), &bytes, aufbau.abgleichen()).await;
    }
    println!(
        "{} mit Anhang",
        aufbau.liste(Listenfilter::MitAnhang).await.len()
    );
}
