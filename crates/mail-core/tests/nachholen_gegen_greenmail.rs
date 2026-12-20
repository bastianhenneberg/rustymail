//! Ältere Kopfzeilen nachholen (#11666), gegen einen echten IMAP-Server.
//! Benutzer `nachholen` (Passwort `geheim`); jeder Test legt sich eigene
//! Ordner an und stört deshalb keinen anderen. Der Port steht in
//! `RUSTYMAIL_GREENMAIL_PORT`, sonst 3993.
//!
//! ```sh
//! cargo test -p mail-core --test nachholen_gegen_greenmail -- --ignored --nocapture
//! ```

mod hilfe;

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use hilfe::{Merker, Taschentresor};
use mail_core::{
    Anmeldeart, Einrichtung, Kern, Kontoentwurf, Listenfilter, Protokoll, Sortierung,
    Verbindungsdaten, Verschluesselung,
};
use mail_proto::imap::ImapBackend;
use mail_proto::{Flagge, Kontobackend};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const BENUTZER: &str = "nachholen";

fn port() -> u16 {
    std::env::var("RUSTYMAIL_GREENMAIL_PORT")
        .ok()
        .and_then(|wert| wert.parse().ok())
        .unwrap_or(3993)
}

/// „Das Telefon": ändert auf dem Server etwas, wovon der Kern nichts weiss.
fn fremdes_geraet() -> ImapBackend {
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
    konto: String,
    verzeichnis: tempfile::TempDir,
}

impl Aufbau {
    async fn neu(port: u16) -> Self {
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
                beschriftung: "Nachholen".into(),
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
            konto,
            verzeichnis,
        }
    }

    fn speicher(&self) -> mail_store::Speicher {
        mail_store::Speicher::oeffnen(&self.verzeichnis.path().join("postfach.sqlite3"))
            .expect("Datenbank")
    }

    fn uids(&self, ordner: &str) -> Vec<u32> {
        let mut uids: Vec<u32> = self
            .speicher()
            .server_kennungen(ordner)
            .expect("Kennungen")
            .iter()
            .map(|uid| uid.parse().unwrap())
            .collect();
        uids.sort_unstable();
        uids
    }

    async fn bis_zum_ende(&self, ordner: &str) -> Vec<u32> {
        let mut geholt = Vec::new();
        loop {
            let schub = self
                .kern
                .aeltere_nachholen(ordner.to_owned())
                .await
                .expect("Nachholen");
            geholt.push(schub.neue);
            assert!(geholt.len() < 1_000, "hört nicht auf");
            if !schub.weitere_beim_server {
                return geholt;
            }
        }
    }

    /// Alle Betreffs, wie eine Oberfläche sie erblättert.
    async fn geblaettert(&self, ordner: &str) -> Vec<String> {
        let mut betreffe = Vec::new();
        let mut marke = None;
        loop {
            let seite = self
                .kern
                .gespraechsliste(ordner.to_owned(), Listenfilter::Alle, marke, 100, None)
                .await
                .expect("Liste");
            betreffe.extend(seite.zeilen.into_iter().map(|zeile| zeile.betreff));
            marke = seite.weitere_marke;
            if marke.is_none() {
                return betreffe;
            }
        }
    }
}

fn eigener_ordner(zweck: &str) -> String {
    let jetzt = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    format!("{zweck}{}", jetzt.as_nanos())
}

/// Mail Nummer `n`, `n` Stunden nach dem Anfang.
async fn einlegen(geraet: &ImapBackend, pfad: &str, nummern: impl Iterator<Item = u32>) {
    for n in nummern {
        let am = 1_700_000_000 + i64::from(n) * 3_600;
        let roh = format!(
            "From: Eva <eva@beispiel.de>\r\nTo: {BENUTZER}@localhost\r\nSubject: Mail {n}\r\n\
             Message-ID: <{pfad}-{n}@beispiel.de>\r\nDate: {}\r\n\r\nText {n}\r\n",
            mail_parser::DateTime::from_timestamp(am).to_rfc822()
        );
        geraet
            .anhaengen(pfad, roh.as_bytes(), am * 1_000, &[Flagge::Gelesen])
            .await
            .expect("einlegen");
    }
}

/// 650 Mails: bis zur ältesten, lückenlos, keine doppelt. Danach ändert ein
/// anderes Gerät an einer der ältesten die Flagge und löscht eine andere.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn sechshundertfuenfzig_mails_bis_zur_aeltesten() {
    let geraet = fremdes_geraet();
    let pfad = eigener_ordner("Alt");
    geraet.ordner_anlegen(&pfad).await.expect("Ordner");
    einlegen(&geraet, &pfad, 1..=650).await;

    let aufbau = Aufbau::neu(port()).await;
    let ordner = format!("{}/{pfad}", aufbau.konto);
    aufbau.kern.abgleichen(ordner.clone()).await.expect("ab");
    let beim_server: Vec<u32> = {
        let seite = geraet.kopfzeilen(&pfad, None, u32::MAX).await.expect("alle");
        let mut uids: Vec<u32> = seite
            .kopfzeilen
            .iter()
            .map(|kopf| kopf.kennung.parse().unwrap())
            .collect();
        uids.sort_unstable();
        uids
    };
    assert_eq!(beim_server.len(), 650);
    assert_eq!(aufbau.uids(&ordner), beim_server[450..]);

    assert_eq!(aufbau.bis_zum_ende(&ordner).await, [200, 200, 50]);
    assert_eq!(aufbau.uids(&ordner), beim_server);
    let erwartet: Vec<String> = (1..=650).rev().map(|n| format!("Mail {n}")).collect();
    assert_eq!(aufbau.geblaettert(&ordner).await, erwartet);

    // Flagge an Mail 2, Mail 5 gelöscht.
    geraet
        .flaggen_setzen(
            &pfad,
            &beim_server[1].to_string(),
            &[Flagge::Markiert],
            &[Flagge::Gelesen],
        )
        .await
        .expect("Flagge");
    geraet
        .flaggen_setzen(
            &pfad,
            &beim_server[4].to_string(),
            &[Flagge::Geloescht],
            &[],
        )
        .await
        .expect("löschen");
    geraet.ausfegen(&pfad).await.expect("EXPUNGE");
    aufbau.kern.abgleichen(ordner.clone()).await.expect("ab");

    aufbau
        .kern
        .sortierung_setzen(ordner.clone(), Sortierung::AeltesteZuerst)
        .await
        .expect("sortieren");
    let seite = aufbau
        .kern
        .gespraechsliste(ordner.clone(), Listenfilter::Alle, None, 5, None)
        .await
        .expect("Liste");
    let betreffe: Vec<_> = seite.zeilen.iter().map(|z| z.betreff.as_str()).collect();
    assert_eq!(betreffe, ["Mail 1", "Mail 2", "Mail 3", "Mail 4", "Mail 6"]);
    assert!(seite.zeilen[1].markiert && seite.zeilen[1].ungelesen);
    assert!(!seite.aeltere_beim_server);
    let nochmal = aufbau.kern.aeltere_nachholen(ordner).await.expect("Ende");
    assert_eq!((nochmal.neue, nochmal.weitere_beim_server), (0, false));
}

/// Der Ordner ist beim Server ein anderer geworden, während hier schon
/// Älteres liegt: Der alte Bestand geht, dann kommt wieder alles.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn nach_neuer_uidvalidity_kommt_wieder_alles() {
    let geraet = fremdes_geraet();
    let pfad = eigener_ordner("Neu");
    geraet.ordner_anlegen(&pfad).await.expect("Ordner");
    einlegen(&geraet, &pfad, 1..=450).await;
    let aufbau = Aufbau::neu(port()).await;
    let ordner = format!("{}/{pfad}", aufbau.konto);
    aufbau.kern.abgleichen(ordner.clone()).await.expect("ab");
    aufbau
        .kern
        .aeltere_nachholen(ordner.clone())
        .await
        .expect("Nachholen");
    assert_eq!(aufbau.uids(&ordner).len(), 400);

    // GreenMail vergibt keine neue auf Wunsch; hier steht dafür die alte
    // falsch. Für den Vergleich ist das dasselbe.
    let speicher = aufbau.speicher();
    let echte = speicher.uidvalidity(&ordner).expect("lesen").expect("da");
    speicher
        .uidvalidity_merken(&ordner, echte ^ 1)
        .expect("verstellen");
    let schub = aufbau
        .kern
        .aeltere_nachholen(ordner.clone())
        .await
        .expect("Nachholen");
    assert_eq!(aufbau.uids(&ordner).len(), 200, "{schub:?}");
    assert!(schub.weitere_beim_server);
    assert_eq!(aufbau.bis_zum_ende(&ordner).await, [200, 50]);
    let uids = aufbau.uids(&ordner);
    assert_eq!(uids.iter().collect::<HashSet<_>>().len(), 450);
}

/// Leitet durch und zählt, was der Server schickt.
async fn zaehlende_leitung(ziel: u16) -> (u16, Arc<AtomicU64>) {
    let horcher = TcpListener::bind("127.0.0.1:0").await.expect("binden");
    let hier = horcher.local_addr().expect("Adresse").port();
    let zaehler = Arc::new(AtomicU64::new(0));
    let summe = zaehler.clone();
    tokio::spawn(async move {
        while let Ok((kunde, _)) = horcher.accept().await {
            let server = TcpStream::connect(("127.0.0.1", ziel)).await.expect("Ziel");
            let (mut vom_kunden, mut zum_kunden) = kunde.into_split();
            let (mut vom_server, mut zum_server) = server.into_split();
            tokio::spawn(async move { tokio::io::copy(&mut vom_kunden, &mut zum_server).await });
            let summe = summe.clone();
            tokio::spawn(async move {
                let mut puffer = vec![0; 64 * 1024];
                while let Ok(n @ 1..) = vom_server.read(&mut puffer).await {
                    summe.fetch_add(n as u64, Ordering::Relaxed);
                    if zum_kunden.write_all(&puffer[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (hier, zaehler)
}

async fn messen(was: &str, bytes: &AtomicU64, arbeit: impl Future<Output = ()>) {
    let vorher = bytes.load(Ordering::Relaxed);
    let beginn = Instant::now();
    arbeit.await;
    println!(
        "{was}: {:.0} ms, {:.1} KB",
        beginn.elapsed().as_secs_f64() * 1e3,
        (bytes.load(Ordering::Relaxed) - vorher) as f64 / 1024.0
    );
}

/// Was es kostet, in grossen Ordnern nachzuholen und danach abzugleichen.
/// Die Ordner stehen in `RUSTYMAIL_MESSORDNER`, durch Komma getrennt, und
/// sind vorher zu füllen; `RUSTYMAIL_MESSRUNDEN` sagt, wie oft nachgeholt
/// wird.
#[tokio::test]
#[ignore = "Messung, kein Urteil"]
async fn messung_nachholen() {
    let Ok(ordner) = std::env::var("RUSTYMAIL_MESSORDNER") else {
        println!("RUSTYMAIL_MESSORDNER fehlt");
        return;
    };
    let runden: usize = std::env::var("RUSTYMAIL_MESSRUNDEN")
        .ok()
        .and_then(|wert| wert.parse().ok())
        .unwrap_or(10);
    for pfad in ordner.split(',') {
        let (leitung, bytes) = zaehlende_leitung(port()).await;
        let aufbau = Aufbau::neu(leitung).await;
        let ordner = format!("{}/{pfad}", aufbau.konto);
        let abgleich = || async {
            let fertig = aufbau.kern.abgleichen(ordner.clone()).await;
            fertig.expect("Abgleich");
        };
        let nachholen = || async {
            let schub = aufbau.kern.aeltere_nachholen(ordner.clone()).await;
            assert_eq!(schub.expect("Nachholen").neue, 200);
        };
        messen(&format!("{pfad} erster Abgleich"), &bytes, abgleich()).await;
        messen(&format!("{pfad} Abgleich mit 200"), &bytes, abgleich()).await;
        for runde in 1..=runden {
            let was = format!("{pfad} Nachholen {runde}");
            messen(&was, &bytes, nachholen()).await;
        }
        let hier = aufbau.uids(&ordner).len();
        let was = format!("{pfad} Abgleich mit {hier}");
        messen(&was, &bytes, abgleich()).await;
        let datei = aufbau.verzeichnis.path().join("postfach.sqlite3");
        aufbau
            .speicher()
            .verbindung()
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
            .ok();
        println!(
            "{pfad} Datenbank mit {hier}: {:.1} MB",
            std::fs::metadata(datei).expect("Datei").len() as f64 / 1e6
        );
    }
}
