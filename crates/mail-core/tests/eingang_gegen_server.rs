//! Der lückenlose Eingang (#11680) gegen echte Server: IMAP mit GreenMail,
//! JMAP mit Stalwart.
//!
//! **Nur mit eigenen Containern.** Der IMAP-Test setzt GreenMail über seine
//! HTTP-Schnittstelle zurück, weil nur so eine neue UIDVALIDITY für INBOX
//! entsteht, und löscht damit alle Postfächer darin.
//!
//! ```sh
//! docker run -d --name rustymail-greenmail-beweis \
//!   -p 127.0.0.1:5993:3993 -p 127.0.0.1:5080:8080 \
//!   -e GREENMAIL_OPTS='-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0
//!      -Dgreenmail.users=beweis-eingang:geheim@localhost' greenmail/standalone:latest
//! docker run -d --name rustymail-stalwart-beweis -p 127.0.0.1:18181:8080 \
//!   stalwartlabs/stalwart:latest   # Startkennwort: docker logs
//!
//! RUSTYMAIL_GREENMAIL_PORT=5993 RUSTYMAIL_GREENMAIL_API=5080 \
//! RUSTYMAIL_STALWART_PORT=18181 RUSTYMAIL_STALWART_PASSWORT=… \
//!   cargo test -p mail-core --test eingang_gegen_server -- --ignored --nocapture --test-threads=1
//! ```

mod hilfe;

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use hilfe::{Merker, Taschentresor, zaehlende_leitung};
use mail_abholer::eingang::{self, Eingangslesung, Eingangsstelle};
use mail_abholer::postfach::Anschluss;
use mail_core::{
    Anmeldeart, Einrichtung, Kern, Kontoentwurf, Protokoll, Verbindungsdaten, Verschluesselung,
};
use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use mail_proto::{Kontobackend, pruefsumme};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn umgebung(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} setzen, siehe Kopf dieser Datei"))
}

fn port(name: &str) -> u16 {
    umgebung(name).parse().expect("Port")
}

struct Aufbau {
    kern: Arc<Kern>,
    konto: String,
    /// Was der Server dem Kern schickt.
    bytes: Arc<AtomicU64>,
    _verzeichnis: tempfile::TempDir,
}

impl Aufbau {
    async fn neu(protokoll: Protokoll, ziel: u16, benutzer: &str, geheimnis: String) -> Self {
        let (hier, bytes) = zaehlende_leitung(ziel).await;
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
                beschriftung: "Eingang".into(),
                adresse: format!("{benutzer}@localhost"),
                protokoll,
                verbindung: Verbindungsdaten {
                    host: "localhost".into(),
                    port: hier,
                    benutzer: benutzer.into(),
                    verschluesselung: Verschluesselung::Tls,
                    anmeldeart: Anmeldeart::Passwort,
                    anbieter: None,
                    jmap_sitzung: Some(format!("http://localhost:{hier}")),
                    smtp_host: None,
                    smtp_port: None,
                },
                geheimnis,
            })
            .await
            .expect("anlegen");
        Self {
            kern,
            konto,
            bytes,
            _verzeichnis: verzeichnis,
        }
    }

    fn anschluss(&self) -> Anschluss {
        self.kern.anschluss(&self.konto).expect("Anschluss")
    }

    async fn vormerken(&self) -> Eingangsstelle {
        let vorher = self.bytes.load(Ordering::Relaxed);
        let stelle = eingang::vormerken(&self.anschluss()).await;
        let stelle = stelle.expect("vormerken");
        println!(
            "Einschalten mit {} Mails: {} Byte",
            stelle.bekannte.len(),
            self.bytes.load(Ordering::Relaxed) - vorher
        );
        stelle
    }

    /// Eine Runde samt Weiterreichen; die Prüfsummen in der Reihenfolge.
    async fn abholen(&self, stelle: &mut Eingangsstelle) -> Vec<String> {
        let runde = eingang::neue(&self.anschluss(), stelle).await;
        runde.expect("Runde");
        let mut ids = Vec::new();
        for mail in stelle.offen.clone() {
            match eingang::lesen(&*self.anschluss().backend, stelle, &mail).await {
                Ok(Eingangslesung::Post(post)) => ids.push(post.id),
                anderes => panic!("{anderes:?}"),
            }
            stelle.erledigt(&mail);
        }
        ids
    }

    /// Eine Runde, ohne die Mails zu holen: GreenMail braucht je Befehl 40 ms
    /// und mehr.
    async fn nur_auflisten(&self, stelle: &mut Eingangsstelle) -> usize {
        let runde = eingang::neue(&self.anschluss(), stelle).await;
        for mail in std::mem::take(&mut stelle.offen) {
            stelle.erledigt(&mail);
        }
        runde.expect("Runde").neue
    }

    /// Bytes einer Runde ohne neue Post. Die zweite: Die erste nach neuer
    /// Post rückt bei JMAP noch die Marke nach.
    async fn ruhige_runde(&self, stelle: &mut Eingangsstelle) -> u64 {
        assert!(self.abholen(stelle).await.is_empty());
        let vorher = self.bytes.load(Ordering::Relaxed);
        assert!(self.abholen(stelle).await.is_empty());
        let bytes = self.bytes.load(Ordering::Relaxed) - vorher;
        println!(
            "Ruhige Runde, {} bekannte: {bytes} Byte",
            stelle.bekannte.len()
        );
        bytes
    }
}

fn lauf() -> String {
    let jetzt = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    jetzt.as_nanos().to_string()
}

/// Mail Nummer `n` eines Laufs, je eine Minute nach der vorigen.
fn mail(lauf: &str, n: u32) -> (Vec<u8>, i64) {
    let am = 1_790_000_000 + i64::from(n) * 60;
    let datum = mail_parser::DateTime::from_timestamp(am).to_rfc822();
    let roh = format!(
        "From: Eva <eva@beispiel.de>\r\nTo: ich@localhost\r\nSubject: Mail {n}\r\n\
         Message-ID: <{lauf}-{n}@beispiel.de>\r\nDate: {datum}\r\n\r\nText {n}\r\n"
    );
    (roh.into_bytes(), am * 1_000)
}

async fn einlegen(
    geraet: &dyn Kontobackend,
    eingang: &str,
    lauf: &str,
    nummern: impl Iterator<Item = u32>,
) {
    for n in nummern {
        let (roh, am) = mail(lauf, n);
        geraet
            .anhaengen(eingang, &roh, am, &[])
            .await
            .expect("einlegen");
    }
}

/// Die Prüfsummen, wie der Server die Mails herausgibt — GreenMail und
/// Stalwart ändern beim Einlegen nichts.
fn soll(lauf: &str, nummern: impl Iterator<Item = u32>) -> Vec<String> {
    nummern.map(|n| pruefsumme(&mail(lauf, n).0)).collect()
}

fn jede_nur_einmal(ids: &[String]) {
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
}

fn greenmail() -> ImapBackend {
    ImapBackend::neu_ungeprueft(mail_proto::Zugang {
        host: "localhost".into(),
        port: port("RUSTYMAIL_GREENMAIL_PORT"),
        benutzer: "beweis-eingang".into(),
        geheimnis: "geheim".into(),
        verschluesselung: mail_proto::Verschluesselung::Tls,
        anmeldeart: mail_proto::Anmeldeart::Passwort,
        senden: None,
    })
}

async fn greenmail_zuruecksetzen() {
    let api = port("RUSTYMAIL_GREENMAIL_API");
    let mut strom = tokio::net::TcpStream::connect(("127.0.0.1", api))
        .await
        .expect("GreenMail-API");
    strom
        .write_all(
            b"POST /api/service/reset HTTP/1.1\r\nHost: localhost\r\n\
              Content-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await
        .expect("reset");
    let mut antwort = String::new();
    strom.read_to_string(&mut antwort).await.expect("Antwort");
    assert!(antwort.starts_with("HTTP/1.1 200"), "{antwort}");
}

#[tokio::test]
#[ignore = "braucht einen eigenen GreenMail-Container und setzt ihn zurück"]
async fn imap_pause_und_neue_uidvalidity() {
    greenmail_zuruecksetzen().await;
    let lauf = lauf();
    let ziel = port("RUSTYMAIL_GREENMAIL_PORT");
    einlegen(&greenmail(), "INBOX", &lauf, 1..=30).await;
    let aufbau = Aufbau::neu(Protokoll::Imap, ziel, "beweis-eingang", "geheim".into()).await;
    let mut stelle = aufbau.vormerken().await;

    einlegen(&greenmail(), "INBOX", &lauf, 31..=480).await;
    let ids = aufbau.abholen(&mut stelle).await;
    assert_eq!(
        ids,
        soll(&lauf, 31..=480),
        "450 Mails, jede einmal, in Reihenfolge"
    );
    jede_nur_einmal(&ids);
    let klein = aufbau.ruhige_runde(&mut stelle).await;

    // Der Server fängt neu an: alle 480 wieder da, dazu drei neue.
    let alter_bestand = stelle.bestand;
    greenmail_zuruecksetzen().await;
    einlegen(
        &greenmail(),
        "INBOX",
        &lauf,
        (481..=481).chain(1..=480).chain(482..=483),
    )
    .await;
    let ids = aufbau.abholen(&mut stelle).await;
    assert_ne!(
        stelle.bestand, alter_bestand,
        "GreenMail gab keine neue UIDVALIDITY"
    );
    assert_eq!(
        ids,
        soll(&lauf, 481..=483),
        "nichts doppelt, nichts verloren"
    );
    assert!(aufbau.abholen(&mut stelle).await.is_empty());

    einlegen(&greenmail(), "INBOX", &lauf, 484..=5_483).await;
    assert_eq!(aufbau.nur_auflisten(&mut stelle).await, 5_000);
    let gross = aufbau.ruhige_runde(&mut stelle).await;
    assert!(
        gross < klein + 100,
        "{klein} -> {gross}: wächst mit dem Ordner"
    );
    aufbau.vormerken().await;
}

#[tokio::test]
#[ignore = "braucht einen eigenen Stalwart-Container"]
async fn jmap_pause_und_hineinverschobenes() {
    let ziel = port("RUSTYMAIL_STALWART_PORT");
    let geheimnis = umgebung("RUSTYMAIL_STALWART_PASSWORT");
    let basis = format!("http://localhost:{ziel}");
    let geraet = JmapBackend::neu(basis, "admin".into(), geheimnis.clone());
    let ordner = geraet.ordner().await.expect("Ordner");
    let mit_rolle = |rolle: &str| {
        let gefunden = ordner.iter().find(|o| o.rolle.as_deref() == Some(rolle));
        gefunden.expect("Rolle").pfad.clone()
    };
    let (eingang, papierkorb) = (mit_rolle("inbox"), mit_rolle("trash"));

    let lauf = lauf();
    einlegen(&geraet, &eingang, &lauf, 1..=30).await;
    let aufbau = Aufbau::neu(Protokoll::Jmap, ziel, "admin", geheimnis).await;
    let mut stelle = aufbau.vormerken().await;
    assert!(stelle.bekannte.len() >= 30);

    // Eine, die danach in einem anderen Ordner landet, und 450 neue.
    einlegen(&geraet, &papierkorb, &lauf, 500..=500).await;
    einlegen(&geraet, &eingang, &lauf, 31..=480).await;
    let ids = aufbau.abholen(&mut stelle).await;
    assert_eq!(
        ids,
        soll(&lauf, 31..=480),
        "450 Mails, jede einmal, in Reihenfolge"
    );
    jede_nur_einmal(&ids);
    let klein = aufbau.ruhige_runde(&mut stelle).await;

    // Mit altem Datum hineinverschoben: neu. Eine Flagge: nicht neu.
    let alt = geraet.kennungen(&papierkorb).await.expect("Papierkorb");
    let alt = alt.kennungen.last().expect("eine Mail").clone();
    geraet
        .verschieben(&papierkorb, &alt, &eingang)
        .await
        .expect("verschieben");
    let bekannt = stelle.bekannte.keys().next().expect("bekannte").clone();
    geraet
        .flaggen_setzen(&eingang, &bekannt, &[mail_proto::Flagge::Markiert], &[])
        .await
        .expect("Flagge");
    assert_eq!(aufbau.abholen(&mut stelle).await, soll(&lauf, 500..=500));

    // Der Server vergisst die Marke: alles vergleichen, nichts doppelt.
    stelle.marke = None;
    assert!(aufbau.abholen(&mut stelle).await.is_empty());

    einlegen(&geraet, &eingang, &lauf, 1_001..=2_500).await;
    assert_eq!(aufbau.nur_auflisten(&mut stelle).await, 1_500);
    let gross = aufbau.ruhige_runde(&mut stelle).await;
    assert!(
        gross < klein + 100,
        "{klein} -> {gross}: wächst mit dem Ordner"
    );
    aufbau.vormerken().await;
}
