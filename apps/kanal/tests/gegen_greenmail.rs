//! Das gebaute Programm zwischen einem echten Mailserver und dem gespielten
//! nanohive. Braucht GREENMAIL_SMTP und GREENMAIL_IMAPS und läuft deshalb nur
//! über `scripts/gegen-greenmail.sh`.

#[allow(dead_code)]
mod hilfe;

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use hilfe::attrappe::Attrappe;

const ADRESSE: &str = "nacheinander@localhost";

struct Beendet(Child);

impl Drop for Beendet {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn kanal(daten: &Path, socket: &Path) -> Command {
    let mut befehl = Command::new(env!("CARGO_BIN_EXE_rustymail-kanal"));
    befehl.arg("--daten").arg(daten).arg("--socket").arg(socket);
    befehl
}

fn schicken(betreff: &str) {
    let port: u16 = std::env::var("GREENMAIL_SMTP").unwrap().parse().unwrap();
    let mut leitung = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut antworten = BufReader::new(leitung.try_clone().unwrap());
    let mut hoeren = |erwartet: &str| {
        let mut zeile = String::new();
        // `250-…` heißt: Es folgt noch eine.
        while zeile.is_empty() || zeile.as_bytes().get(3) == Some(&b'-') {
            zeile.clear();
            assert_ne!(antworten.read_line(&mut zeile).unwrap(), 0, "aufgelegt");
        }
        assert!(zeile.starts_with(erwartet), "{zeile}");
    };
    hoeren("220");
    let mail = format!(
        "From: Erika Muster <erika@example.org>\r\nTo: {ADRESSE}\r\nSubject: {betreff}\r\n\
         Message-ID: <{betreff}@example.org>\r\n\r\nHallo\r\n."
    );
    for (befehl, erwartet) in [
        ("HELO localhost", "250"),
        ("MAIL FROM:<erika@example.org>", "250"),
        (&format!("RCPT TO:<{ADRESSE}>"), "250"),
        ("DATA", "354"),
        (&mail, "250"),
        ("QUIT", "221"),
    ] {
        write!(leitung, "{befehl}\r\n").unwrap();
        hoeren(erwartet);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "braucht GreenMail: scripts/gegen-greenmail.sh"]
async fn drei_mails_nacheinander_kommen_alle_an() {
    let ort = tempfile::tempdir().unwrap();
    let (daten, socket) = (ort.path().join("daten"), ort.path().join("nanohive.sock"));
    let nanohive = Attrappe::neu(&socket).await;

    let kontodatei = ort.path().join("konto");
    let mut datei = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&kontodatei)
        .unwrap();
    let port = std::env::var("GREENMAIL_IMAPS").unwrap();
    write!(
        datei,
        "adresse={ADRESSE}\nprotokoll=imap\nhost=localhost\nport={port}\npasswort=egal\n"
    )
    .unwrap();
    let einrichten = kanal(&daten, &socket)
        .args(["konto", "einrichten"])
        .arg(&kontodatei)
        .status();
    assert!(einrichten.unwrap().success());
    // GreenMail kann kein METADATA, also gibt es keine Marke.
    let ohne = kanal(&daten, &socket)
        .args(["konto", "an", ADRESSE])
        .output()
        .unwrap();
    assert!(!ohne.status.success());
    let grund = String::from_utf8(ohne.stderr).unwrap();
    assert!(grund.contains("--ohne-marke"), "{grund}");
    let status = kanal(&daten, &socket).arg("status").output().unwrap();
    let status = String::from_utf8(status.stdout).unwrap();
    assert!(status.contains(&format!("{ADRESSE}: aus")), "{status}");
    let an = kanal(&daten, &socket)
        .args(["konto", "an", ADRESSE, "--ohne-marke"])
        .status();
    assert!(an.unwrap().success());

    let protokoll = ort.path().join("protokoll");
    let _dienst = Beendet(
        kanal(&daten, &socket)
            .args(["--takt", "1", "dienst"])
            .stderr(File::create(&protokoll).unwrap())
            .spawn()
            .unwrap(),
    );
    let lesen = || std::fs::read_to_string(&protokoll).unwrap();
    let mut erwartet = Vec::new();
    for betreff in ["Eins", "Zwei", "Drei"] {
        // Mehrere Runden ohne Post dazwischen.
        tokio::time::sleep(Duration::from_secs(4)).await;
        schicken(betreff);
        erwartet.push(betreff);
        let ende = Instant::now() + Duration::from_secs(30);
        while nanohive.betreffe() != erwartet {
            assert!(Instant::now() < ende, "{betreff} kam nicht\n{}", lesen());
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    tokio::time::sleep(Duration::from_secs(2)).await;

    let protokoll = lesen();
    println!("{protokoll}");
    let zeilen = protokoll.matches("eine Mail ist an nanohive übergeben");
    assert_eq!(zeilen.count(), 3);
    assert_eq!(nanohive.uebergaben().len(), 3, "keine ging zweimal hin");
}
