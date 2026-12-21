//! „Gesendet“ im Hintergrund abgleichen, ohne dass es etwas kostet (#11547).
//!
//! Gegen GreenMail mit einem eigenen Benutzer: GreenMail legt ihn beim
//! ersten SMTP-Empfang selbst an, Passwort ist die Adresse. So berührt der
//! Test weder `test` noch `abgleich` und braucht keine Änderung am Container.
//!
//! ```sh
//! cargo test -p mail-core --test gesendet_gegen_greenmail -- --ignored --nocapture --test-threads=1
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mail_core::{
    Einrichtung, Ereignis, EreignisHoerer, Ergebnis, Kern, Kontoentwurf, Protokoll, Tresor,
    Verbindungsdaten, Verschluesselung,
};
use mail_proto::Kontobackend;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const ADRESSE: &str = "fadenprobe@localhost";
/// So viele liegen in „Gesendet“: mehr als die 200, die ein voller Abgleich
/// holt — ein voller Lauf ist damit an seinen 200 Kopfzeilen zu erkennen.
const GESENDET: usize = 300;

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

/// Merkt sich je Ordner, wie viele Kopfzeilen der letzte Abgleich übers Netz
/// geholt hat, und wann welcher Abgleich fertig war.
#[derive(Default)]
struct Protokoll_ {
    neue: Mutex<HashMap<String, u32>>,
    fertig: Mutex<Vec<(String, Instant)>>,
}

impl EreignisHoerer for Protokoll_ {
    fn hoere(&self, ereignis: Ereignis) {
        if let Ereignis::AbgleichFertig {
            ordner_id, neue, ..
        } = ereignis
        {
            self.neue.lock().unwrap().insert(ordner_id.clone(), neue);
            self.fertig
                .lock()
                .unwrap()
                .push((ordner_id, Instant::now()));
        }
    }
}

fn fremdes_geraet() -> mail_proto::imap::ImapBackend {
    mail_proto::imap::ImapBackend::neu_ungeprueft(mail_proto::Zugang {
        host: "localhost".to_owned(),
        port: 3993,
        benutzer: ADRESSE.to_owned(),
        geheimnis: ADRESSE.to_owned(),
        verschluesselung: mail_proto::Verschluesselung::Tls,
        anmeldeart: mail_proto::Anmeldeart::Passwort,
        senden: None,
    })
}

/// Eine Mail über SMTP (3025, Klartext). Beim ersten Mal legt GreenMail
/// damit den Benutzer an.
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
            if zeile.as_bytes().get(3) != Some(&b'-') {
                return;
            }
        }
    }
    antwort(&mut lesen, &mut zeile).await;
    for befehl in [
        "HELO test\r\n".to_owned(),
        "MAIL FROM:<absender@beispiel.example>\r\n".to_owned(),
        format!("RCPT TO:<{ADRESSE}>\r\n"),
        "DATA\r\n".to_owned(),
        format!(
            "From: absender@beispiel.example\r\nTo: {ADRESSE}\r\nSubject: {betreff}\r\n\
             Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n\r\nGehört dem Gesendet-Test.\r\n.\r\n"
        ),
        "QUIT\r\n".to_owned(),
    ] {
        schreiben.write_all(befehl.as_bytes()).await.expect("SMTP");
        antwort(&mut lesen, &mut zeile).await;
    }
}

fn gesendete(nummer: usize) -> String {
    format!(
        "From: {ADRESSE}\r\nTo: kunde@beispiel.example\r\nSubject: Antwort {nummer}\r\n\
         Message-ID: <gesendet-{nummer}@fadenprobe>\r\n\
         Date: Tue, 15 Dec 2026 10:00:00 +0000\r\n\r\nEigene Antwort {nummer}.\r\n"
    )
}

/// Eingang mit mindestens 50, „Gesendet“ mit genau `GESENDET` Nachrichten —
/// beim zweiten Lauf ist nichts mehr zu tun.
async fn postfach_fuellen() -> mail_proto::imap::ImapBackend {
    if fremdes_geraet().ordner().await.is_err() {
        einliefern("Benutzer anlegen").await;
    }
    let geraet = fremdes_geraet();
    let im_eingang = geraet
        .kopfzeilen("INBOX", None, u32::MAX)
        .await
        .expect("Eingang lesen")
        .kopfzeilen
        .len();
    for nummer in im_eingang..50 {
        einliefern(&format!("Eingang {nummer}")).await;
    }
    geraet.ordner_sicherstellen("Sent").await.expect("Sent");
    let im_gesendet = geraet
        .kopfzeilen("Sent", None, u32::MAX)
        .await
        .expect("Gesendet lesen")
        .kopfzeilen
        .len();
    for nummer in im_gesendet..GESENDET {
        geraet
            .anhaengen(
                "Sent",
                gesendete(nummer).as_bytes(),
                1_765_792_800_000,
                &[mail_proto::Flagge::Gelesen],
            )
            .await
            .expect("Gesendet füllen");
    }
    geraet
}

struct Aufbau {
    kern: Arc<Kern>,
    protokoll: Arc<Protokoll_>,
    konto: String,
    eingang: String,
    gesendet: String,
    _verzeichnis: tempfile::TempDir,
}

/// Ein frischer Kern mit eigenem Datenverzeichnis: Jeder Abgleich darin ist
/// ein erster.
async fn aufbauen() -> Aufbau {
    aufbauen_ueber(3993).await
}

/// Wie `aufbauen`, der Kern spricht aber über `port` — den Lauscher.
async fn aufbauen_ueber(port: u16) -> Aufbau {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let protokoll = Arc::new(Protokoll_::default());
    let kern = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Taschentresor::default()),
        protokoll.clone(),
    )
    .expect("Kern");
    let konto = kern
        .konto_anlegen(Kontoentwurf {
            absendername: None,
            beschriftung: "Fadenprobe".into(),
            adresse: ADRESSE.into(),
            protokoll: Protokoll::Imap,
            verbindung: Verbindungsdaten {
                host: "localhost".into(),
                port,
                benutzer: ADRESSE.into(),
                verschluesselung: Verschluesselung::Tls,
                anmeldeart: mail_core::Anmeldeart::Passwort,
                anbieter: None,
                jmap_sitzung: None,
                smtp_host: None,
                smtp_port: None,
            },
            geheimnis: ADRESSE.into(),
        })
        .await
        .expect("anlegen");
    // Wie der Desktop: erst die Ordnerliste. Dabei merkt sich der Kern,
    // welcher Ordner „Gesendet“ ist.
    let ordner = kern.ordner(konto.clone()).await.expect("Ordner");
    let id = |pfad: &str| {
        ordner
            .iter()
            .find(|o| o.pfad.eq_ignore_ascii_case(pfad))
            .unwrap_or_else(|| panic!("{pfad} fehlt"))
            .id
            .clone()
    };
    Aufbau {
        eingang: id("INBOX"),
        gesendet: id("Sent"),
        kern,
        protokoll,
        konto,
        _verzeichnis: verzeichnis,
    }
}

fn neue(aufbau: &Aufbau, ordner_id: &str) -> u32 {
    *aufbau
        .protokoll
        .neue
        .lock()
        .unwrap()
        .get(ordner_id)
        .expect("kein AbgleichFertig")
}

fn median(mut werte: Vec<f64>) -> f64 {
    werte.sort_by(|a, b| a.partial_cmp(b).unwrap());
    werte[werte.len() / 2]
}

/// Nur der erste Abgleich holt Kopfzeilen; danach geht übers Netz, was
/// neu ist — nichts, oder die eine neue eigene Antwort.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn gesendet_holt_nach_dem_ersten_mal_nur_aenderungen() {
    let geraet = postfach_fuellen().await;
    let aufbau = aufbauen().await;

    let beginn = Instant::now();
    assert!(
        aufbau
            .kern
            .gesendet_abgleichen(aufbau.konto.clone())
            .await
            .expect("erster Abgleich"),
        "Gesendet nicht erkannt"
    );
    let erster_ms = beginn.elapsed().as_secs_f64() * 1000.0;
    let erster = neue(&aufbau, &aufbau.gesendet);
    assert_eq!(erster, 200, "der erste Abgleich ist der volle");

    let mut dauern = Vec::new();
    for _ in 0..5 {
        let beginn = Instant::now();
        aufbau
            .kern
            .gesendet_abgleichen(aufbau.konto.clone())
            .await
            .expect("Abgleich");
        dauern.push(beginn.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(
            neue(&aufbau, &aufbau.gesendet),
            0,
            "ohne Änderung geht keine Kopfzeile übers Netz"
        );
    }

    // Eine neue eigene Antwort, von einem anderen Gerät verschickt.
    let nummer = GESENDET + rand_nummer();
    geraet
        .anhaengen(
            "Sent",
            gesendete(nummer).as_bytes(),
            1_765_792_800_000,
            &[mail_proto::Flagge::Gelesen],
        )
        .await
        .expect("neue Antwort");
    aufbau
        .kern
        .gesendet_abgleichen(aufbau.konto.clone())
        .await
        .expect("Abgleich nach neuer Antwort");
    assert_eq!(neue(&aufbau, &aufbau.gesendet), 1, "genau die neue");
    // Wieder aufräumen, damit der nächste Lauf mit `GESENDET` beginnt.
    let fundorte = geraet
        .nach_message_id("Sent", &format!("gesendet-{nummer}@fadenprobe"))
        .await
        .expect("finden")
        .fundorte();
    for fundort in fundorte {
        geraet
            .endgueltig_loeschen("Sent", &fundort)
            .await
            .expect("aufräumen");
    }

    println!(
        "MESSUNG Gesendet: erster Abgleich {erster_ms:.0} ms, {erster} Kopfzeilen; \
         ohne Änderung Median {:.1} ms, 0 Kopfzeilen; nach einer neuen Antwort 1 Kopfzeile",
        median(dauern)
    );
}

/// Wer die Mail bekam, steht nach dem Abgleich in der Liste — mit Namen und
/// ohne dass eine einzige Rohfassung geholt wurde (#11648).
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn gesendet_nennt_den_empfaenger_schon_nach_dem_abgleich() {
    let geraet = postfach_fuellen().await;
    let nummer = GESENDET + rand_nummer();
    let betreff = format!("Empfängerprobe {nummer}");
    let mail = format!(
        "From: {ADRESSE}\r\nTo: =?utf-8?q?=C3=96zlem_=C3=9Cnal?= <oezlem@beispiel.example>,\r\n \
         \"Muster, Max\" <max@beispiel.example>\r\nCc: kopie@beispiel.example\r\n\
         Subject: =?utf-8?q?Empf=C3=A4ngerprobe_{nummer}?=\r\n\
         Message-ID: <gesendet-{nummer}@fadenprobe>\r\n\
         Date: Wed, 16 Dec 2026 10:00:00 +0000\r\n\r\nText.\r\n"
    );
    geraet
        .anhaengen(
            "Sent",
            mail.as_bytes(),
            1_765_879_200_000,
            &[mail_proto::Flagge::Gelesen],
        )
        .await
        .expect("ablegen");
    let aufbau = aufbauen().await;
    aufbau
        .kern
        .gesendet_abgleichen(aufbau.konto.clone())
        .await
        .expect("Abgleich");
    let zeilen = aufbau
        .kern
        .threads(aufbau.gesendet.clone(), None, 200)
        .await
        .expect("Liste")
        .zeilen;
    // Erst aufräumen, dann urteilen: Der nächste Lauf beginnt mit `GESENDET`.
    for fundort in geraet
        .nach_message_id("Sent", &format!("gesendet-{nummer}@fadenprobe"))
        .await
        .expect("finden")
        .fundorte()
    {
        geraet
            .endgueltig_loeschen("Sent", &fundort)
            .await
            .expect("aufräumen");
    }

    let probe = zeilen
        .iter()
        .find(|zeile| zeile.betreff == betreff)
        .expect("die Probe fehlt");
    assert_eq!(probe.beteiligte, ["An: Özlem Ünal, Max M."]);
    assert_eq!(probe.absenderbild.as_ref().expect("Bild").initialen, "ÖÜ");
    for zeile in zeilen.iter().filter(|zeile| zeile.betreff.starts_with("Antwort")) {
        assert_eq!(zeile.beteiligte, ["An: kunde@beispiel.example"]);
    }
}

/// Der Eingang ist nicht später da, weil „Gesendet“ mit abgeglichen wird.
///
/// Beide teilen sich eine IMAP-Verbindung. Gegenprobe (Reihenfolge der
/// beiden `spawn` vertauscht): Kommt „Gesendet“ zuerst dran, braucht der
/// erste Eingangs-Abgleich etwa das Doppelte, und dieser Test schlägt fehl.
/// Der Desktop wartet deshalb mit „Gesendet“, bis der Eingang fertig ist;
/// hier steht der härtere Fall: beide fast gleichzeitig, der Eingang zuerst.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn der_eingang_wartet_nicht_auf_gesendet() {
    postfach_fuellen().await;

    let mut allein = Vec::new();
    let mut mit_gesendet = Vec::new();
    let mut eingang_zuerst = 0;
    for _ in 0..5 {
        let aufbau = aufbauen().await;
        let beginn = Instant::now();
        aufbau
            .kern
            .abgleichen(aufbau.eingang.clone())
            .await
            .expect("Eingang");
        allein.push(beginn.elapsed().as_secs_f64() * 1000.0);

        let aufbau = aufbauen().await;
        let beginn = Instant::now();
        let kern = aufbau.kern.clone();
        let eingang = aufbau.eingang.clone();
        let eingang_auftrag = tokio::spawn(async move { kern.abgleichen(eingang).await });
        let kern = aufbau.kern.clone();
        let konto = aufbau.konto.clone();
        let gesendet_auftrag = tokio::spawn(async move { kern.gesendet_abgleichen(konto).await });
        eingang_auftrag.await.expect("Auftrag").expect("Eingang");
        mit_gesendet.push(beginn.elapsed().as_secs_f64() * 1000.0);
        gesendet_auftrag.await.expect("Auftrag").expect("Gesendet");

        let fertig = aufbau.protokoll.fertig.lock().unwrap().clone();
        let stelle = |ordner: &str| fertig.iter().position(|(id, _)| id == ordner);
        if stelle(&aufbau.eingang) < stelle(&aufbau.gesendet) {
            eingang_zuerst += 1;
        }
    }

    let allein_ms = median(allein.clone());
    let mit_ms = median(mit_gesendet.clone());
    println!(
        "MESSUNG erster Eingangs-Abgleich (5 Läufe, je frischer Kern): allein Median {allein_ms:.0} ms {allein:.0?}; \
         gleichzeitig mit Gesendet Median {mit_ms:.0} ms {mit_gesendet:.0?}; Eingang zuerst fertig: {eingang_zuerst}/5"
    );
    assert_eq!(
        eingang_zuerst, 5,
        "der Eingang muss vor „Gesendet“ fertig sein"
    );
    // Grosszügig, weil der Rechner unter Last steht: Ein Abgleich von
    // „Gesendet“ VOR dem Eingang (200 Kopfzeilen) würde ihn ein Vielfaches
    // kosten, nicht ein paar Prozent.
    assert!(
        mit_ms <= allein_ms * 1.5 + 50.0,
        "Eingang mit Gesendet {mit_ms:.0} ms gegen allein {allein_ms:.0} ms"
    );
}

/// Eine Nummer, die kein anderer Lauf gerade benutzt.
fn rand_nummer() -> usize {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|zeit| zeit.subsec_nanos() as usize % 100_000)
        .unwrap_or(0)
        + 1
}

// ---------------------------------------------------------------------
// Mitschnitt auf Protokollebene
// ---------------------------------------------------------------------

/// Was über die Leitung ging, seit dem letzten `leeren`.
#[derive(Default, Clone)]
struct Zaehlung {
    /// Befehle des Kerns, Anmeldung unkenntlich.
    befehle: Vec<String>,
    /// Bytes vom Kern zum Server und zurück (Klartext, ohne TLS-Rahmen).
    hin: usize,
    zurueck: usize,
    /// Unmarkierte `* n FETCH`-Antworten: je eine Nachricht, deren Daten
    /// (Kopfzeilen oder nur Flaggen) übertragen wurden.
    fetch_antworten: usize,
    /// Davon mit Kopfzeilen (`BODY[HEADER…]`), also teuer.
    mit_kopfzeilen: usize,
}

type Mitschnitt = Arc<Mutex<Zaehlung>>;

/// Sitzt zwischen Kern und GreenMail und sieht den Klartext: zum Kern hin
/// TLS mit dem Testzertifikat aus mail-proto (der Kern prüft mit
/// `test-support` nicht), zu GreenMail hin TLS ohne Prüfung.
async fn lauscher(mitschnitt: Mitschnitt) -> u16 {
    use std::sync::Arc as A;
    mail_proto::tls::anbieter_sicherstellen();
    let zertifikat = include_bytes!("../../mail-proto/tests/zertifikat/zertifikat.der").to_vec();
    let schluessel = include_bytes!("../../mail-proto/tests/zertifikat/schluessel.der").to_vec();
    let server = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![zertifikat.into()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(schluessel.into()),
        )
        .expect("Testzertifikat");
    let annehmen = tokio_rustls::TlsAcceptor::from(A::new(server));
    let verbinden = tokio_rustls::TlsConnector::from(
        mail_proto::tls::einrichtung(mail_proto::tls::Vertrauen::Ungeprueft).expect("TLS"),
    );
    let horcher = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("binden");
    let port = horcher.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((innen, _)) = horcher.accept().await {
            let annehmen = annehmen.clone();
            let verbinden = verbinden.clone();
            let mitschnitt = mitschnitt.clone();
            tokio::spawn(async move {
                let Ok(innen) = annehmen.accept(innen).await else {
                    return;
                };
                let aussen = tokio::net::TcpStream::connect(("127.0.0.1", 3993))
                    .await
                    .expect("GreenMail");
                let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
                let aussen = verbinden
                    .connect(name, aussen)
                    .await
                    .expect("TLS zu GreenMail");
                let (mut innen_lesen, mut innen_schreiben) = tokio::io::split(innen);
                let (mut aussen_lesen, mut aussen_schreiben) = tokio::io::split(aussen);
                let hin = {
                    let mitschnitt = mitschnitt.clone();
                    async move {
                        let mut puffer = vec![0u8; 64 * 1024];
                        let mut rest = String::new();
                        while let Ok(n) = innen_lesen.read(&mut puffer).await {
                            if n == 0 {
                                break;
                            }
                            rest.push_str(&String::from_utf8_lossy(&puffer[..n]));
                            {
                                let mut zaehlung = mitschnitt.lock().unwrap();
                                zaehlung.hin += n;
                                while let Some(ende) = rest.find("\r\n") {
                                    let zeile: String = rest.drain(..ende + 2).collect();
                                    let zeile = zeile.trim_end().to_owned();
                                    let gross = zeile.to_ascii_uppercase();
                                    zaehlung.befehle.push(
                                        if gross.contains(" LOGIN ")
                                            || gross.contains("AUTHENTICATE")
                                        {
                                            "<Anmeldung>".to_owned()
                                        } else {
                                            zeile
                                        },
                                    );
                                }
                            }
                            if aussen_schreiben.write_all(&puffer[..n]).await.is_err() {
                                break;
                            }
                        }
                    }
                };
                let zurueck = async move {
                    let mut puffer = vec![0u8; 64 * 1024];
                    let mut zeilenanfang = true;
                    let mut zeile = String::new();
                    while let Ok(n) = aussen_lesen.read(&mut puffer).await {
                        if n == 0 {
                            break;
                        }
                        {
                            let mut zaehlung = mitschnitt.lock().unwrap();
                            zaehlung.zurueck += n;
                            // Nur Zeilenanfänge ansehen: Literale (die
                            // Kopfzeilen selbst) enthalten auch „FETCH“.
                            for &byte in &puffer[..n] {
                                if zeilenanfang {
                                    zeile.clear();
                                }
                                zeilenanfang = byte == b'\n';
                                if zeile.len() < 200 {
                                    zeile.push(byte as char);
                                }
                                if zeilenanfang
                                    && zeile.starts_with("* ")
                                    && zeile.contains(" FETCH (")
                                {
                                    zaehlung.fetch_antworten += 1;
                                    if zeile.to_ascii_uppercase().contains("BODY[HEADER") {
                                        zaehlung.mit_kopfzeilen += 1;
                                    }
                                }
                            }
                        }
                        if innen_schreiben.write_all(&puffer[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                tokio::join!(hin, zurueck);
            });
        }
    });
    port
}

fn leeren(mitschnitt: &Mitschnitt) -> Zaehlung {
    std::mem::take(&mut *mitschnitt.lock().unwrap())
}

fn fetch_befehle(zaehlung: &Zaehlung) -> Vec<&String> {
    zaehlung
        .befehle
        .iter()
        .filter(|befehl| befehl.to_ascii_uppercase().contains("FETCH"))
        .collect()
}

/// (1) Auf der Leitung: Was kostet ein Abgleich von „Gesendet“ ohne neue
/// Mail, verglichen mit dem ersten — Befehle, FETCH-Antworten, Bytes.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn mitschnitt_gesendet_zweiter_abgleich() {
    let geraet = postfach_fuellen().await;
    let mitschnitt = Mitschnitt::default();
    let port = lauscher(mitschnitt.clone()).await;
    let aufbau = aufbauen_ueber(port).await;
    leeren(&mitschnitt);

    let bericht = |name: &str, zaehlung: &Zaehlung| {
        println!(
            "MITSCHNITT {name}: {} Befehle, davon FETCH {:?}; {} FETCH-Antworten, davon {} mit Kopfzeilen; \
             {} Bytes hin, {} Bytes zurück",
            zaehlung.befehle.len(),
            fetch_befehle(zaehlung),
            zaehlung.fetch_antworten,
            zaehlung.mit_kopfzeilen,
            zaehlung.hin,
            zaehlung.zurueck
        );
        println!("MITSCHNITT {name} Befehle: {:?}", zaehlung.befehle);
    };

    aufbau
        .kern
        .gesendet_abgleichen(aufbau.konto.clone())
        .await
        .expect("erster");
    let erster = leeren(&mitschnitt);
    bericht("erster Abgleich", &erster);

    aufbau
        .kern
        .gesendet_abgleichen(aufbau.konto.clone())
        .await
        .expect("zweiter");
    let zweiter = leeren(&mitschnitt);
    bericht("zweiter Abgleich, keine neue Mail", &zweiter);

    let nummer = GESENDET + rand_nummer();
    geraet
        .anhaengen(
            "Sent",
            gesendete(nummer).as_bytes(),
            1_765_792_800_000,
            &[mail_proto::Flagge::Gelesen],
        )
        .await
        .expect("neue Antwort");
    leeren(&mitschnitt);
    aufbau
        .kern
        .gesendet_abgleichen(aufbau.konto.clone())
        .await
        .expect("dritter");
    let dritter = leeren(&mitschnitt);
    bericht("dritter Abgleich, eine neue Mail", &dritter);
    for fundort in geraet
        .nach_message_id("Sent", &format!("gesendet-{nummer}@fadenprobe"))
        .await
        .expect("finden")
        .fundorte()
    {
        geraet
            .endgueltig_loeschen("Sent", &fundort)
            .await
            .expect("aufräumen");
    }

    assert_eq!(erster.mit_kopfzeilen, 200, "der erste holt 200 Kopfzeilen");
    assert_eq!(zweiter.mit_kopfzeilen, 0, "ohne neue Mail keine Kopfzeile");
    assert_eq!(dritter.mit_kopfzeilen, 1, "mit einer neuen Mail genau eine");
    assert!(
        zweiter.zurueck * 4 < erster.zurueck,
        "zweiter {} Bytes gegen erster {}",
        zweiter.zurueck,
        erster.zurueck
    );
}

/// (2) Im Beobachter: Wer kommt im Takt zuerst dran? Gemessen an den
/// fertigen Abgleichen und an den geöffneten Ordnern auf der Leitung.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn mitschnitt_beobachter_eingang_zuerst() {
    postfach_fuellen().await;
    let mitschnitt = Mitschnitt::default();
    let port = lauscher(mitschnitt.clone()).await;
    let aufbau = aufbauen_ueber(port).await;
    // Wie im Alltag: Eingang und „Gesendet“ waren schon einmal da.
    aufbau
        .kern
        .abgleichen(aufbau.eingang.clone())
        .await
        .expect("Eingang");
    aufbau
        .kern
        .gesendet_abgleichen(aufbau.konto.clone())
        .await
        .expect("Gesendet");
    aufbau.protokoll.fertig.lock().unwrap().clear();
    leeren(&mitschnitt);

    let beginn = Instant::now();
    let takt = std::time::Duration::from_millis(400);
    let beobachtung = aufbau
        .kern
        .clone()
        .beobachten_mit(aufbau.konto.clone(), takt, false)
        .await
        .expect("beobachten");
    tokio::time::sleep(std::time::Duration::from_millis(4500)).await;
    drop(beobachtung);

    let fertig = aufbau.protokoll.fertig.lock().unwrap().clone();
    let name = |id: &str| {
        if id == aufbau.eingang {
            "Eingang"
        } else if id == aufbau.gesendet {
            "Gesendet"
        } else {
            "anderer"
        }
    };
    let folge: Vec<String> = fertig
        .iter()
        .map(|(id, wann)| {
            format!(
                "{} +{} ms",
                name(id),
                wann.duration_since(beginn).as_millis()
            )
        })
        .collect();
    println!("BEOBACHTER fertig (Folge): {folge:?}");
    let zaehlung = leeren(&mitschnitt);
    let geoeffnet: Vec<&String> = zaehlung
        .befehle
        .iter()
        .filter(|befehl| {
            let gross = befehl.to_ascii_uppercase();
            gross.contains(" EXAMINE ") || gross.contains(" SELECT ")
        })
        .collect();
    println!("BEOBACHTER geöffnet (Folge): {geoeffnet:?}");
    println!(
        "BEOBACHTER gesamt: {} FETCH-Antworten, davon {} mit Kopfzeilen; {} Bytes zurück",
        zaehlung.fetch_antworten, zaehlung.mit_kopfzeilen, zaehlung.zurueck
    );

    // Jede Runde mit „Gesendet“: Vor ihm ist der Eingang dieser Runde fertig.
    let mut runden_mit_gesendet = 0;
    for (stelle, (id, _)) in fertig.iter().enumerate() {
        if *id == aufbau.gesendet {
            runden_mit_gesendet += 1;
            assert!(
                stelle > 0 && fertig[stelle - 1].0 == aufbau.eingang,
                "„Gesendet“ ohne Eingang davor: {folge:?}"
            );
        }
    }
    assert!(
        runden_mit_gesendet >= 1,
        "„Gesendet“ kam im Takt nicht dran: {folge:?}"
    );
    assert_eq!(zaehlung.mit_kopfzeilen, 0, "ohne neue Mail keine Kopfzeile");
}
