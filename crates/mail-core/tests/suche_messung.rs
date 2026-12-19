//! Messung: Wie lange dauert eine Suche je Tastendruck bei 5000 Mails?
//!
//! Gesucht wird bei jedem Tastendruck. Was hier über ~16 ms liegt, merkt
//! man beim Tippen. Die Messung läuft gegen eine Datei (wie auf dem Gerät,
//! mit WAL), nicht gegen eine Datenbank im Speicher, und rechnet Ausschnitt
//! und Hervorhebung mit — das, was die Oberfläche wirklich abwartet.
//!
//! ```sh
//! cargo test --release -p mail-core --test suche_messung -- --ignored --nocapture
//! ```

use std::time::Instant;

use mail_core::suche;
use mail_store::{KontoZeile, Nachrichtenzeile, Speicher};

const MAILS: usize = 5000;

const WOERTER: &[&str] = &[
    "Angebot",
    "Rechnung",
    "Termin",
    "Montag",
    "Dienstag",
    "Lieferung",
    "Ziegel",
    "Dach",
    "Baustelle",
    "Projekt",
    "Besprechung",
    "Unterlagen",
    "Vertrag",
    "Kündigung",
    "Grüße",
    "Freundliche",
    "Rückfrage",
    "Änderung",
    "Bestätigung",
    "Zahlung",
    "Mahnung",
    "Frist",
    "Übergabe",
    "Abnahme",
    "Gutachten",
    "Fenster",
    "Heizung",
    "Elektrik",
    "Statik",
    "Plan",
    "und",
    "der",
    "die",
    "das",
    "mit",
    "für",
    "bitte",
    "wir",
    "Sie",
    "Ihnen",
    "noch",
    "schon",
    "morgen",
    "heute",
    "Woche",
    "Kosten",
    "Preis",
    "Euro",
    "Anlage",
    "Datei",
    "Foto",
    "Müller",
    "Schmidt",
    "Weiß",
    "Köln",
    "München",
    "Göttingen",
    "Straße",
    "Haus",
    "Wohnung",
    "Mieter",
];

/// Ein kleiner Zufall ohne eigene Kiste: lineare Kongruenz, fester Keim —
/// jede Messung sieht denselben Bestand.
struct Zufall(u64);
impl Zufall {
    fn naechste(&mut self) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize
    }
    fn wort(&mut self) -> &'static str {
        WOERTER[self.naechste() % WOERTER.len()]
    }
    fn satz(&mut self, woerter: usize) -> String {
        (0..woerter)
            .map(|_| self.wort())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn median(mut werte: Vec<f64>) -> f64 {
    werte.sort_by(|a, b| a.partial_cmp(b).expect("Zahl"));
    werte[werte.len() / 2]
}

#[test]
#[ignore = "Messung, kein Test: mit --release und --nocapture laufen lassen"]
fn suche_je_tastendruck_bei_5000_mails() {
    let ordner = tempfile::tempdir().expect("Verzeichnis");
    let mut speicher = Speicher::oeffnen(&ordner.path().join("messung.db")).expect("Datenbank");
    speicher
        .konto_schreiben(&KontoZeile {
            id: "k1".into(),
            beschriftung: "Messung".into(),
            adresse: "messung@beispiel.de".into(),
            protokoll: "imap".into(),
            zugang_json: None,
            tresor_kennung: None,
            zuletzt_geprueft_am: None,
            gesundheit: None,
            absendername: None,
        })
        .expect("Konto");
    for pfad in ["INBOX", "Sent", "Archiv"] {
        speicher
            .ordner_sichern(&format!("k1/{pfad}"), "k1", pfad, '/')
            .expect("Ordner");
    }

    let mut zufall = Zufall(11395);
    let aufbau = Instant::now();
    let mut zeilen = Vec::with_capacity(MAILS);
    let mut texte = Vec::with_capacity(MAILS);
    for stelle in 0..MAILS {
        let ordner = ["INBOX", "Sent", "Archiv"][stelle % 3];
        let betreff = zufall.satz(4);
        zeilen.push(Nachrichtenzeile {
            id: format!("k1/{ordner}/{stelle}"),
            konto_id: "k1".into(),
            ordner_id: format!("k1/{ordner}"),
            server_kennung: stelle.to_string(),
            message_id: None,
            thread_schluessel: format!("t{}", stelle / 3),
            betreff_normalisiert: betreff.to_lowercase(),
            betreff,
            von_name: Some(format!("{} {}", zufall.wort(), zufall.wort())),
            von_adresse: format!("person{}@beispiel.de", stelle % 200),
            gesendet_am: stelle as i64 * 60_000,
            groesse: 2000,
            flaggen: String::new(),
            gelesen: true,
            markiert: false,
            hat_anhang: false,
            empfaenger: None,
        });
        // Etwa 250 Wörter, ~1,8 KB — eine gewöhnliche Geschäftsmail.
        texte.push((format!("k1/{ordner}/{stelle}"), zufall.satz(250)));
    }
    speicher.nachrichten_schreiben(&zeilen).expect("schreiben");
    for (id, text) in &texte {
        speicher
            .koerper_schreiben(id, Some(text), None, b"")
            .expect("Körper");
        speicher
            .suchtext_koerper(id, "Bauleitung bau@firma.de", text)
            .expect("Index");
    }
    println!(
        "Aufbau: {MAILS} Mails mit Körper in {:.0} ms",
        aufbau.elapsed().as_secs_f64() * 1000.0
    );
    // Ein seltenes Wort, damit auch ein enger Treffer gemessen wird.
    speicher
        .nachrichten_schreiben(&[Nachrichtenzeile {
            id: "k1/INBOX/selten".into(),
            server_kennung: "selten".into(),
            betreff: "Dachsanierung Göttingen".into(),
            ..zeilen[0].clone()
        }])
        .expect("schreiben");

    // Tippen, Buchstabe für Buchstabe — wie im Suchfeld.
    for eingabe in [
        "Dachsanierung",
        "Grüße",
        "Kündigung Frist",
        "Bauleitung",
        "xyzquatsch",
    ] {
        let mut zeiten = Vec::new();
        let mut letzte_treffer = 0;
        for ende in 1..=eingabe.chars().count() {
            let teil: String = eingabe.chars().take(ende).collect();
            let woerter = suche::woerter(&teil);
            let start = Instant::now();
            let treffer = speicher.suchen("k1", &teil, 50).expect("suchen");
            for zeile in &treffer {
                let _ = suche::stuecke(&zeile.betreff, &woerter);
                if let Some(text) = &zeile.text {
                    let _ = suche::ausschnitt(text, &woerter);
                }
            }
            zeiten.push(start.elapsed().as_secs_f64() * 1000.0);
            letzte_treffer = treffer.len();
        }
        let hoechst = zeiten.iter().cloned().fold(0.0, f64::max);
        println!(
            "„{eingabe}“: {} Tastendrücke, Median {:.2} ms, höchstens {:.2} ms (erster: {:.2} ms), {letzte_treffer} Treffer am Ende",
            zeiten.len(),
            median(zeiten.clone()),
            hoechst,
            zeiten[0],
        );
    }

    for eingabe in ["Grüße", "Bauleitung"] {
        let nur_speicher: Vec<f64> = (0..20)
            .map(|_| {
                let start = Instant::now();
                speicher.suchen("k1", eingabe, 50).expect("suchen");
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        let nur_match: Vec<f64> = (0..20)
            .map(|_| {
                let start = Instant::now();
                let _: i64 = speicher
                    .verbindung()
                    .query_row(
                        "SELECT count(*) FROM suche WHERE suche MATCH ?1",
                        [mail_store::ausdruck(eingabe).expect("Ausdruck")],
                        |z| z.get(0),
                    )
                    .expect("zählen");
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        println!(
            "„{eingabe}“ aufgeteilt: nur Speicher {:.2} ms, nur MATCH {:.2} ms",
            median(nur_speicher),
            median(nur_match)
        );
    }
    let alle: Vec<f64> = (0..20)
        .map(|_| {
            let start = Instant::now();
            speicher.suchen("k1", "a", 50).expect("suchen");
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    println!(
        "Ein einzelner Buchstabe („a“, trifft fast alles): Median {:.2} ms",
        median(alle)
    );
}
