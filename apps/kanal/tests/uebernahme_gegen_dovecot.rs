//! Zwei Geräte an einem echten Mailserver, jedes mit dem gebauten Programm und
//! einem eigenen gespielten nanohive (#11714). Das zweite übernimmt, während
//! das erste mitten in einer Runde ist. Am Ende hat genau eines jede Mail.
//!
//! Braucht DOVECOT_IMAPS und läuft deshalb nur über
//! `scripts/gegen-dovecot.sh`.

#[allow(dead_code)]
mod hilfe;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use hilfe::attrappe::{Attrappe, Stoerung};
use mail_proto::Kontobackend;

struct Beendet(Child);

impl Beendet {
    /// Hält das Programm an oder lässt es weiterlaufen, wie ein Ruhezustand.
    fn signal(&self, name: &str) {
        let id = self.0.id().to_string();
        let kill = Command::new("kill").args(["-s", name, &id]).status();
        assert!(kill.unwrap().success());
    }
}

impl Drop for Beendet {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn port() -> String {
    std::env::var("DOVECOT_IMAPS").unwrap()
}

struct Geraet {
    ort: tempfile::TempDir,
    name: &'static str,
    adresse: String,
    nanohive: Attrappe,
}

impl Geraet {
    async fn neu(name: &'static str, benutzer: &str) -> Self {
        let ort = tempfile::tempdir().unwrap();
        let nanohive = Attrappe::neu(&ort.path().join("nanohive.sock")).await;
        let geraet = Self {
            ort,
            name,
            adresse: format!("{benutzer}@example.org"),
            nanohive,
        };
        let kontodatei = geraet.ort.path().join("konto");
        let mut datei = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&kontodatei)
            .unwrap();
        write!(
            datei,
            "adresse={}\nprotokoll=imap\nhost=localhost\nport={}\npasswort=geheim\n",
            geraet.adresse,
            port()
        )
        .unwrap();
        let pfad = kontodatei.to_str().unwrap();
        geraet.befehl(&["konto", "einrichten", pfad]).unwrap();
        geraet
    }

    fn programm(&self) -> Command {
        let mut befehl = Command::new(env!("CARGO_BIN_EXE_rustymail-kanal"));
        befehl
            .arg("--daten")
            .arg(self.ort.path().join("daten"))
            .arg("--socket")
            .arg(self.ort.path().join("nanohive.sock"))
            .args(["--geraet", self.name]);
        befehl
    }

    fn befehl(&self, worte: &[&str]) -> Result<String, String> {
        let ausgang = self.programm().args(worte).output().unwrap();
        if ausgang.status.success() {
            Ok(String::from_utf8(ausgang.stdout).unwrap())
        } else {
            Err(String::from_utf8(ausgang.stderr).unwrap())
        }
    }

    fn an(&self, optionen: &[&str]) -> Result<String, String> {
        self.befehl(&[&["konto", "an", self.adresse.as_str()], optionen].concat())
    }

    fn protokoll(&self) -> PathBuf {
        self.ort.path().join("protokoll")
    }

    fn dienst(&self) -> Beendet {
        let protokoll = File::options()
            .create(true)
            .append(true)
            .open(self.protokoll())
            .unwrap();
        Beendet(
            self.programm()
                .args(["--takt", "1", "dienst"])
                .stderr(protokoll)
                .spawn()
                .unwrap(),
        )
    }

    fn datenbank(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.ort.path().join("daten/kanal.sqlite3")).unwrap()
    }

    /// Verkürzt die drei Minuten nach dem Übernehmen.
    fn wartezeit_kuerzen(&self, auf: Duration) {
        // Eine Fassung ohne Wartezeit hat die Spalte nicht (Gegenprobe).
        let _ = self.datenbank().execute(
            "UPDATE konten SET ab = unixepoch('subsec') * 1000 + ?1 WHERE ab IS NOT NULL",
            [auf.as_millis() as i64],
        );
    }
}

fn server(benutzer: &str) -> mail_proto::imap::ImapBackend {
    mail_proto::imap::ImapBackend::neu(mail_proto::Zugang {
        host: "localhost".into(),
        port: port().parse().unwrap(),
        benutzer: format!("{benutzer}@example.org"),
        geheimnis: "geheim".into(),
        verschluesselung: mail_proto::Verschluesselung::Tls,
        anmeldeart: mail_proto::Anmeldeart::Passwort,
        senden: None,
    })
}

async fn mail(server: &mail_proto::imap::ImapBackend, nummer: usize) {
    let roh = format!(
        "From: Erika <erika@example.org>\r\nSubject: {nummer:03}\r\n\
         Message-ID: <{nummer}@example.org>\r\nDate: Fri, 18 Dec 2026 22:04:00 +0100\r\n\r\nx"
    );
    server
        .anhaengen("INBOX", roh.as_bytes(), 1_797_000_000_000, &[])
        .await
        .unwrap();
}

async fn bis(was: &str, sekunden: u64, bedingung: impl Fn() -> bool) {
    let ende = Instant::now() + Duration::from_secs(sekunden);
    while !bedingung() {
        assert!(Instant::now() < ende, "{was} kam nicht");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Wie oft welche Mail bei einem der beiden nanohive ankam.
fn zaehlen(geraete: [&Geraet; 2]) -> BTreeMap<String, usize> {
    let mut anzahl = BTreeMap::new();
    for betreff in geraete.iter().flat_map(|g| g.nanohive.betreffe()) {
        *anzahl.entry(betreff).or_default() += 1;
    }
    anzahl
}

/// Jede der `alle` Mails genau einmal, bei welchem der beiden auch immer.
fn genau_einmal(alt: &Geraet, neu: &Geraet, alle: usize) {
    let anzahl = zaehlen([alt, neu]);
    let doppelt: Vec<_> = anzahl.iter().filter(|(_, n)| **n > 1).collect();
    let verloren: Vec<_> = (1..=alle)
        .map(|n| format!("{n:03}"))
        .filter(|n| !anzahl.contains_key(n))
        .collect();
    let lage = format!(
        "alt {}, neu {}\n{}\n{}",
        alt.nanohive.betreffe().len(),
        neu.nanohive.betreffe().len(),
        neu.befehl(&["status"]).unwrap(),
        std::fs::read_to_string(neu.protokoll()).unwrap_or_default()
    );
    assert!(doppelt.is_empty(), "DOPPELT {doppelt:?}\n{lage}");
    assert!(verloren.is_empty(), "VERLOREN {verloren:?}\n{lage}");
}

const VORHER: usize = 12;
const ALLE: usize = 24;

/// Post kommt an, während das alte Gerät weitergibt und das neue übernimmt.
/// `nach`: So viele Mails hat das alte dann schon weitergegeben.
async fn wechsel(benutzer: &str, nach: usize, kuerzen: Option<Duration>) -> (Geraet, Geraet) {
    let alt = Geraet::neu("alt", benutzer).await;
    let neu = Geraet::neu("neu", benutzer).await;
    let server = server(benutzer);
    alt.an(&[]).unwrap();
    let _alter_dienst = alt.dienst();
    for nummer in 1..=VORHER {
        mail(&server, nummer).await;
    }
    bis("das alte Gerät", 60, || {
        alt.nanohive.betreffe().len() >= nach
    })
    .await;
    // Jetzt braucht sein nanohive bei jeder zweiten Mail eine Sekunde länger.
    for _ in 0..3 {
        alt.nanohive.stoeren(Stoerung::Status(503, Some(1)));
    }
    let (_, meldung) = tokio::join!(
        async {
            for nummer in VORHER + 1..=ALLE - 4 {
                mail(&server, nummer).await;
            }
        },
        async {
            tokio::time::sleep(Duration::from_millis(37 * nach as u64)).await;
            assert!(neu.an(&[]).unwrap_err().contains("„alt“"));
            tokio::task::block_in_place(|| neu.an(&["--uebernehmen"])).unwrap()
        }
    );
    println!("{meldung}");
    let uebernommen = Instant::now();
    if let Some(auf) = kuerzen {
        neu.wartezeit_kuerzen(auf);
    }
    let _neuer_dienst = neu.dienst();
    for nummer in ALLE - 3..=ALLE {
        mail(&server, nummer).await;
    }
    let da = || zaehlen([&alt, &neu]).len();
    let ende = uebernommen + kuerzen.unwrap_or(Duration::from_secs(200)) + Duration::from_secs(20);
    let mut erste_beim_neuen = None;
    while da() < ALLE && Instant::now() < ende {
        if erste_beim_neuen.is_none() && !neu.nanohive.betreffe().is_empty() {
            erste_beim_neuen = Some(uebernommen.elapsed());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Noch ein paar Runden, falls etwas doppelt käme.
    tokio::time::sleep(Duration::from_secs(3)).await;
    println!("{benutzer}: die erste beim neuen Gerät nach {erste_beim_neuen:?}");
    if kuerzen.is_none() {
        let erste = erste_beim_neuen.expect("das neue Gerät gab etwas weiter");
        assert!(erste > Duration::from_secs(175), "zu früh: {erste:?}");
    }
    let status = alt.befehl(&["status"]).unwrap();
    assert!(status.contains(": aus seit"), "{status}");
    (alt, neu)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "braucht Dovecot: scripts/gegen-dovecot.sh"]
async fn uebernehmen_mitten_in_der_runde_verdoppelt_und_verliert_nichts() {
    let mut laeufe = tokio::task::JoinSet::new();
    for nach in [0, 1, 3, 5, 8, 12] {
        laeufe.spawn(async move {
            let kurz = Some(Duration::from_secs(3));
            let (alt, neu) = wechsel(&format!("mitten-{nach}"), nach, kurz).await;
            genau_einmal(&alt, &neu, ALLE);
            assert!(neu.befehl(&["status"]).unwrap().contains("weil unklar: 0"));
        });
    }
    while let Some(lauf) = laeufe.join_next().await {
        lauf.unwrap();
    }
}

/// Dasselbe mit der echten Wartezeit.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "braucht Dovecot und über drei Minuten: scripts/gegen-dovecot.sh"]
async fn das_neue_geraet_wartet_drei_minuten() {
    let (alt, neu) = wechsel("drei-minuten", 3, None).await;
    genau_einmal(&alt, &neu, ALLE);
}

/// Das alte Gerät schläft beim Weitergeben ein und wacht auf, wenn das neue
/// schon fertig ist.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "braucht Dovecot: scripts/gegen-dovecot.sh"]
async fn ein_aufwachendes_geraet_gibt_nichts_mehr_weiter() {
    let alt = Geraet::neu("alt", "schlaf").await;
    let neu = Geraet::neu("neu", "schlaf").await;
    let server = server("schlaf");
    alt.an(&[]).unwrap();
    let alter_dienst = alt.dienst();
    bis("bereit", 30, || !alt.nanohive.zustand().konten.is_empty()).await;
    // Mitten in der Runde, zwischen zwei Versuchen für dieselbe Mail.
    alt.nanohive.stoeren(Stoerung::Status(503, Some(2)));
    for nummer in 1..=5 {
        mail(&server, nummer).await;
    }
    bis("der Versuch", 30, || !alt.nanohive.uebergaben().is_empty()).await;
    alter_dienst.signal("STOP");

    neu.an(&["--uebernehmen"]).unwrap();
    neu.wartezeit_kuerzen(Duration::from_secs(1));
    let _neuer_dienst = neu.dienst();
    // Die erste war unterwegs, als das Gerät einschlief: Sie wird angezeigt.
    bis("der Rest", 30, || neu.nanohive.betreffe().len() == 4).await;
    let status = neu.befehl(&["status"]).unwrap();
    assert!(
        status.contains("„001“ „alt“ war beim Übernehmen"),
        "{status}"
    );

    alter_dienst.signal("CONT");
    bis("aus", 30, || {
        alt.befehl(&["status"]).unwrap().contains(": aus seit")
    })
    .await;
    assert!(alt.nanohive.betreffe().is_empty(), "DOPPELT");
    assert_eq!(neu.nanohive.betreffe(), ["002", "003", "004", "005"]);
}
