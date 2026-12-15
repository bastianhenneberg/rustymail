//! Neue Post kommt von selbst — gegen GreenMail, Benutzer `abgleich`.
//!
//! Der Kern hängt über einen Zwischenstecker am Server: Der leitet nur
//! weiter, kann aber alle Verbindungen auf einmal kappen. So stirbt die
//! IDLE-Verbindung, wie sie im Alltag stirbt — das Ende kommt aus dem Netz,
//! nicht aus einem Testschalter im Code.
//!
//! ```sh
//! cargo test -p mail-core --test beobachter_gegen_greenmail -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `--test-threads=1`: Alle Tests liefern in denselben Eingang ein.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mail_core::{
    Einrichtung, Ereignis, EreignisHoerer, Ergebnis, Kern, Kontoentwurf, Protokoll, Tresor,
    Verbindungsdaten, Verschluesselung,
};
use mail_proto::{Flagge, Kontobackend};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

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

/// Reicht die Ereignisse des Kerns in einen Kanal — wie der Desktop.
struct Kanal(mpsc::UnboundedSender<Ereignis>);

impl EreignisHoerer for Kanal {
    fn hoere(&self, ereignis: Ereignis) {
        let _ = self.0.send(ereignis);
    }
}

/// Leitet an GreenMail (IMAPS 3993) weiter; `kappen` reisst alle
/// bestehenden Verbindungen ab, neue gehen weiter durch.
struct Zwischenstecker {
    port: u16,
    leitungen: Arc<Mutex<Vec<tokio::task::AbortHandle>>>,
}

impl Zwischenstecker {
    async fn starten() -> Self {
        let horcher = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binden");
        let port = horcher.local_addr().unwrap().port();
        let leitungen = Arc::new(Mutex::new(Vec::new()));
        let liste = leitungen.clone();
        tokio::spawn(async move {
            while let Ok((mut innen, _)) = horcher.accept().await {
                let aufgabe = tokio::spawn(async move {
                    let Ok(mut aussen) = tokio::net::TcpStream::connect(("127.0.0.1", 3993)).await
                    else {
                        return;
                    };
                    let _ = tokio::io::copy_bidirectional(&mut innen, &mut aussen).await;
                });
                liste.lock().unwrap().push(aufgabe.abort_handle());
            }
        });
        Self { port, leitungen }
    }

    fn kappen(&self) -> usize {
        let mut leitungen = self.leitungen.lock().unwrap();
        let anzahl = leitungen.iter().filter(|l| !l.is_finished()).count();
        for leitung in leitungen.drain(..) {
            leitung.abort();
        }
        anzahl
    }
}

fn entwurf(port: u16) -> Kontoentwurf {
    Kontoentwurf {
        absendername: None,
        beschriftung: "Beobachter".into(),
        adresse: format!("{BENUTZER}@localhost"),
        protokoll: Protokoll::Imap,
        verbindung: Verbindungsdaten {
            host: "127.0.0.1".into(),
            port,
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

/// „Ein anderes Gerät" — direkt am Server, nicht über den Zwischenstecker.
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

/// Liefert eine Mail über SMTP (GreenMail 3025, Klartext) ein — so, wie
/// Post wirklich ankommt.
async fn einliefern(betreff: &str) {
    let strom = tokio::net::TcpStream::connect(("127.0.0.1", 3025))
        .await
        .expect("SMTP erreichbar");
    let (lesen, mut schreiben) = strom.into_split();
    let mut lesen = BufReader::new(lesen);
    let mut zeile = String::new();
    async fn antwort(lesen: &mut BufReader<tokio::net::tcp::OwnedReadHalf>, zeile: &mut String) {
        loop {
            zeile.clear();
            lesen.read_line(zeile).await.expect("SMTP-Antwort");
            assert!(
                zeile.starts_with('2') || zeile.starts_with('3'),
                "SMTP: {zeile}"
            );
            // Mehrzeilige Antworten: „250-…" bis „250 …".
            if zeile.as_bytes().get(3) != Some(&b'-') {
                return;
            }
        }
    }
    antwort(&mut lesen, &mut zeile).await;
    for befehl in [
        "HELO test\r\n".to_owned(),
        "MAIL FROM:<absender@beispiel.de>\r\n".to_owned(),
        format!("RCPT TO:<{BENUTZER}@localhost>\r\n"),
        "DATA\r\n".to_owned(),
        format!(
            "From: absender@beispiel.de\r\nTo: {BENUTZER}@localhost\r\nSubject: {betreff}\r\n\
             Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n\r\nGehört dem Beobachter-Test.\r\n.\r\n"
        ),
        "QUIT\r\n".to_owned(),
    ] {
        schreiben.write_all(befehl.as_bytes()).await.expect("SMTP");
        antwort(&mut lesen, &mut zeile).await;
    }
}

struct Aufbau {
    kern: Arc<Kern>,
    ereignisse: mpsc::UnboundedReceiver<Ereignis>,
    konto: String,
    eingang: String,
    stecker: Zwischenstecker,
    _verzeichnis: tempfile::TempDir,
}

async fn aufbauen() -> Aufbau {
    let stecker = Zwischenstecker::starten().await;
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let (sender, ereignisse) = mpsc::unbounded_channel();
    let kern = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Taschentresor::default()),
        Arc::new(Kanal(sender)),
    )
    .expect("Kern");
    let konto = kern
        .konto_anlegen(entwurf(stecker.port))
        .await
        .expect("anlegen");
    let eingang = kern
        .ordner(konto.clone())
        .await
        .expect("Ordner")
        .into_iter()
        .find(|o| o.pfad.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX")
        .id;
    kern.abgleichen(eingang.clone())
        .await
        .expect("erster Abgleich");
    Aufbau {
        kern,
        ereignisse,
        konto,
        eingang,
        stecker,
        _verzeichnis: verzeichnis,
    }
}

impl Aufbau {
    /// Wartet auf ein `AbgleichFertig` des Eingangs mit Änderung, nach dem
    /// `betreff` in der Liste steht. Gibt die Zeit zurück, oder `None` nach
    /// `hoechstens`.
    async fn bis_sichtbar(&mut self, betreff: &str, hoechstens: Duration) -> Option<Duration> {
        let start = Instant::now();
        loop {
            let rest = hoechstens.checked_sub(start.elapsed())?;
            let ereignis = tokio::time::timeout(rest, self.ereignisse.recv())
                .await
                .ok()??;
            if let Ereignis::AbgleichFertig {
                ordner_id,
                geaendert: true,
                ..
            } = ereignis
                && ordner_id == self.eingang
            {
                let zeilen = self
                    .kern
                    .threads(self.eingang.clone(), None, 5000)
                    .await
                    .expect("Liste")
                    .zeilen;
                if zeilen.iter().any(|z| z.betreff == betreff) {
                    return Some(start.elapsed());
                }
            }
        }
    }

    fn leeren(&mut self) {
        while self.ereignisse.try_recv().is_ok() {}
    }
}

fn kennzeichen() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "braucht den GreenMail-Container"]
async fn neue_post_kommt_ueber_idle_und_nach_dem_kappen_wieder() {
    let mut aufbau = aufbauen().await;
    // Takt 5 s statt 60: Flaggen eines anderen Geräts meldet GreenMail im
    // IDLE nicht, die kommen über den Takt des gezeigten Ordners. Neue Post
    // muss trotzdem weit unter dem Takt da sein — sonst kam sie nicht über
    // die Klingel.
    let takt = Duration::from_secs(5);
    let beobachtung = aufbau
        .kern
        .clone()
        .beobachten_mit(aufbau.konto.clone(), takt, true)
        .await
        .expect("beobachten");
    beobachtung.ordner_zeigen(Some(aufbau.eingang.clone()));
    // Die Klingel braucht eine Anmeldung; danach gleicht der Beobachter
    // einmal nach.
    tokio::time::sleep(Duration::from_secs(2)).await;
    aufbau.leeren();

    // 1. Neue Post, per SMTP.
    let betreff = format!("Neu per IDLE {}", kennzeichen());
    let start = Instant::now();
    einliefern(&betreff).await;
    let smtp = start.elapsed();
    let dauer = aufbau
        .bis_sichtbar(&betreff, Duration::from_secs(10))
        .await
        .expect("neue Post ohne Klick sichtbar");
    println!(
        "MESSUNG IDLE: sichtbar {} ms nach Beginn des Einlieferns (SMTP selbst {} ms)",
        (smtp + dauer).as_millis(),
        smtp.as_millis()
    );
    assert!(
        smtp + dauer < Duration::from_millis(1500),
        "nicht über die Klingel"
    );

    // 1b. Zwei Mails kurz hintereinander. Die zweite kommt, während die
    // Klingel nach der ersten DONE sagt oder der Abgleich läuft — ihr
    // EXISTS trifft dann außerhalb eines IDLE ein und darf nicht verloren
    // gehen (gefunden am 14.12.2026 in der Oberfläche).
    tokio::time::sleep(Duration::from_millis(500)).await;
    aufbau.leeren();
    let erste = format!("Schub eins {}", kennzeichen());
    let zweite = format!("Schub zwei {}", kennzeichen());
    let start = Instant::now();
    einliefern(&erste).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    einliefern(&zweite).await;
    let mut beide = None;
    while start.elapsed() < takt - Duration::from_secs(1) {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let zeilen = aufbau
            .kern
            .threads(aufbau.eingang.clone(), None, 5000)
            .await
            .unwrap()
            .zeilen;
        if zeilen.iter().any(|z| z.betreff == erste) && zeilen.iter().any(|z| z.betreff == zweite) {
            beide = Some(start.elapsed());
            break;
        }
    }
    let beide = beide.expect("beide Mails eines Schubs über die Klingel, nicht erst im Takt");
    println!(
        "MESSUNG Schub: beide sichtbar nach {} ms",
        beide.as_millis()
    );

    // 2. Auf einem anderen Gerät gelesen.
    let kennung = fremdes_geraet()
        .kopfzeilen("INBOX", None, 5)
        .await
        .expect("Kopfzeilen")
        .kopfzeilen
        .into_iter()
        .find(|k| k.betreff == betreff)
        .expect("die neue Mail")
        .kennung;
    aufbau.leeren();
    let start = Instant::now();
    fremdes_geraet()
        .flaggen_setzen("INBOX", &kennung, &[Flagge::Gelesen], &[])
        .await
        .expect("gelesen setzen");
    let gelesen = loop {
        let Ok(Some(ereignis)) = tokio::time::timeout(takt * 2, aufbau.ereignisse.recv()).await
        else {
            break None;
        };
        if let Ereignis::AbgleichFertig {
            geaendert: true, ..
        } = ereignis
        {
            let zeilen = aufbau
                .kern
                .threads(aufbau.eingang.clone(), None, 5000)
                .await
                .unwrap()
                .zeilen;
            if zeilen.iter().any(|z| z.betreff == betreff && !z.ungelesen) {
                break Some(start.elapsed());
            }
        }
    };
    let gelesen = gelesen.expect("gelesen auf dem anderen Gerät kommt an");
    println!(
        "MESSUNG Takt {} s: „gelesen“ eines anderen Geräts nach {} ms",
        takt.as_secs(),
        gelesen.as_millis()
    );

    // 3. Die Leitung reisst ab — Klingel und gemerkte Sitzung zugleich.
    let gekappt = aufbau.stecker.kappen();
    println!("gekappt: {gekappt} Verbindungen");
    assert!(gekappt >= 1, "die Klingel hing am Zwischenstecker");
    tokio::time::sleep(Duration::from_millis(500)).await;
    aufbau.leeren();
    let betreff = format!("Nach dem Kappen {}", kennzeichen());
    let start = Instant::now();
    einliefern(&betreff).await;
    let dauer = aufbau
        .bis_sichtbar(&betreff, Duration::from_secs(15))
        .await
        .expect("der Beobachter hat sich erholt");
    let gesamt = start.elapsed().min(dauer + Duration::from_secs(1));
    println!(
        "MESSUNG nach dem Kappen: sichtbar {} ms nach Beginn des Einlieferns",
        gesamt.as_millis()
    );
    // Unter dem Takt: über die NEUE Klingel, nicht über den Rückfall.
    assert!(
        gesamt < Duration::from_millis(1500),
        "neue Klingel läutet nicht"
    );

    beobachtung.beenden();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "braucht den GreenMail-Container"]
async fn ohne_klingel_kommt_neue_post_im_takt() {
    let mut aufbau = aufbauen().await;
    let takt = Duration::from_secs(2);
    let beobachtung = aufbau
        .kern
        .clone()
        .beobachten_mit(aufbau.konto.clone(), takt, false)
        .await
        .expect("beobachten");
    tokio::time::sleep(Duration::from_millis(500)).await;
    aufbau.leeren();

    let betreff = format!("Im Takt {}", kennzeichen());
    let start = Instant::now();
    einliefern(&betreff).await;
    let dauer = aufbau
        .bis_sichtbar(&betreff, takt * 3)
        .await
        .expect("neue Post im Takt sichtbar");
    println!(
        "MESSUNG Takt {} s: sichtbar nach {} ms",
        takt.as_secs(),
        (start.elapsed().min(dauer + takt)).as_millis()
    );
    assert!(dauer <= takt + Duration::from_secs(1));
    beobachtung.beenden();
}

/// Die Ereignisse seit dem letzten Abruf: die Betreffs je `NeuePost`, und
/// ob ein `AbgleichFertig` mit Änderung dabei war.
fn neue_post_seit(aufbau: &mut Aufbau) -> (Vec<Vec<String>>, bool) {
    let mut neue_post = Vec::new();
    let mut geaendert = false;
    while let Ok(ereignis) = aufbau.ereignisse.try_recv() {
        match ereignis {
            Ereignis::NeuePost { nachrichten, .. } => {
                neue_post.push(nachrichten.into_iter().map(|neu| neu.betreff).collect())
            }
            Ereignis::AbgleichFertig {
                geaendert: true, ..
            } => geaendert = true,
            _ => {}
        }
    }
    (neue_post, geaendert)
}

/// `NeuePost` gegen einen echten IMAP-Server: Eine eingelieferte Mail meldet
/// sich, einmal. Gelesen und markiert auf einem anderen Gerät ändern den
/// Bestand (`AbgleichFertig` mit Änderung — die Gegenprobe, dass der
/// Abgleich sie gesehen hat), melden aber keine neue Post.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "braucht den GreenMail-Container"]
async fn neue_post_nur_fuer_neues_nicht_fuer_flaggen() {
    let mut aufbau = aufbauen().await;
    aufbau.leeren();
    let betreff = format!("Benachrichtigung {}", kennzeichen());

    einliefern(&betreff).await;
    aufbau
        .kern
        .abgleichen(aufbau.eingang.clone())
        .await
        .expect("Abgleich");
    let (neue_post, geaendert) = neue_post_seit(&mut aufbau);
    assert!(geaendert);
    assert_eq!(neue_post, [[betreff.clone()]], "die neue Mail meldet sich");

    aufbau
        .kern
        .abgleichen(aufbau.eingang.clone())
        .await
        .expect("Abgleich");
    assert!(neue_post_seit(&mut aufbau).0.is_empty(), "nur einmal");

    let kennung = fremdes_geraet()
        .kopfzeilen("INBOX", None, 5)
        .await
        .expect("Kopfzeilen")
        .kopfzeilen
        .into_iter()
        .find(|k| k.betreff == betreff)
        .expect("die neue Mail")
        .kennung;
    for flagge in [Flagge::Gelesen, Flagge::Markiert] {
        fremdes_geraet()
            .flaggen_setzen("INBOX", &kennung, std::slice::from_ref(&flagge), &[])
            .await
            .expect("Flagge setzen");
        aufbau
            .kern
            .abgleichen(aufbau.eingang.clone())
            .await
            .expect("Abgleich");
        let (neue_post, geaendert) = neue_post_seit(&mut aufbau);
        assert!(geaendert, "{flagge:?} beim Abgleich angekommen");
        assert!(neue_post.is_empty(), "{flagge:?} ist keine neue Post");
    }
}
