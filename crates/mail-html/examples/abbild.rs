//! Zeichnet eine HTML-Datei wie die Originalansicht und schreibt ein PNG —
//! zum Vergleich mit einem Browser bei gleicher Breite.
//!
//! `cargo run -p mail-html --example abbild -- <datei.html> <breite> <ziel.png> [skala] [rand]`
//!
//! `BILD=<datei>` setzt dieses Bild für jede Bildadresse der Mail ein — wie
//! „Bilder laden“, nur ohne Netz.
//!
//! Ohne `rand` ohne Abstand (wie ein Browserfenster); `16` wie die Leseansicht.

use std::collections::HashMap;
use std::sync::Arc;

fn main() {
    let argumente: Vec<String> = std::env::args().collect();
    let [_, datei, breite, ziel, rest @ ..] = argumente.as_slice() else {
        eprintln!("Aufruf: abbild <datei.html> <breite> <ziel.png> [skala] [rand]");
        std::process::exit(2);
    };
    let html = std::fs::read_to_string(datei).expect("HTML lesen");
    let breite: f32 = breite.parse().expect("Breite");
    let skala: f32 = rest.first().map_or(1.0, |s| s.parse().expect("Skala"));
    let rand: f32 = rest.get(1).map_or(0.0, |s| s.parse().expect("Rand"));
    let zeichner = mail_html::Zeichner::starten();
    let bilder: HashMap<String, Arc<Vec<u8>>> = std::env::var("BILD")
        .map(|bild| {
            let bild = Arc::new(std::fs::read(bild).expect("BILD lesen"));
            html.split("src=\"")
                .skip(1)
                .filter_map(|rest| rest.split('"').next())
                .map(|adresse| (adresse.to_owned(), bild.clone()))
                .collect()
        })
        .unwrap_or_default();
    let darstellung = futures_executor::block_on(zeichner.zeichnen(
        "abbild".to_owned(),
        mail_html::Auftrag {
            html: Arc::from(html),
            breite,
            skala,
            bilder,
            dunkel: false,
            rand,
            // `MAILSCHRIFT=serif` zeichnet wie mit „Mit Serifen“ eingestellt.
            vorgabeschrift: mail_html::Vorgabeschrift {
                gattung: if std::env::var("MAILSCHRIFT").as_deref() == Ok("serif") {
                    mail_html::Gattung::MitSerifen
                } else {
                    mail_html::Gattung::Serifenlos
                },
                schrift: None,
            },
        },
    ))
    .expect("Darstellung");
    let breite_px = darstellung.kacheln[0].breite;
    let hoehe_px: u32 = darstellung.kacheln.iter().map(|k| k.hoehe).sum();
    let mut rgba = Vec::with_capacity((breite_px * hoehe_px * 4) as usize);
    for kachel in &darstellung.kacheln {
        rgba.extend_from_slice(&kachel.rgba);
    }
    let datei = std::fs::File::create(ziel).expect("Ziel anlegen");
    let mut kodierer = png::Encoder::new(std::io::BufWriter::new(datei), breite_px, hoehe_px);
    kodierer.set_color(png::ColorType::Rgba);
    kodierer.set_depth(png::BitDepth::Eight);
    kodierer
        .write_header()
        .and_then(|mut schreiber| schreiber.write_image_data(&rgba))
        .expect("PNG schreiben");
    println!(
        "{} × {} logisch, {} Kacheln, {:?}, fehlend: {}",
        darstellung.breite,
        darstellung.hoehe,
        darstellung.kacheln.len(),
        darstellung.dauer,
        darstellung.fehlende.len()
    );
}
