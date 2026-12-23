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
    let arguments: Vec<String> = std::env::args().collect();
    let [_, file, width, target, rest @ ..] = arguments.as_slice() else {
        eprintln!("Aufruf: abbild <datei.html> <breite> <ziel.png> [skala] [rand]");
        std::process::exit(2);
    };
    let html = std::fs::read_to_string(file).expect("HTML lesen");
    let width: f32 = width.parse().expect("Breite");
    let scale: f32 = rest.first().map_or(1.0, |s| s.parse().expect("Skala"));
    let margin: f32 = rest.get(1).map_or(0.0, |s| s.parse().expect("Rand"));
    let renderer = mail_html::Renderer::spawn();
    let images: HashMap<String, Arc<Vec<u8>>> = std::env::var("BILD")
        .map(|image| {
            let image = Arc::new(std::fs::read(image).expect("BILD lesen"));
            html.split("src=\"")
                .skip(1)
                .filter_map(|rest| rest.split('"').next())
                .map(|address| (address.to_owned(), image.clone()))
                .collect()
        })
        .unwrap_or_default();
    let rendering = futures_executor::block_on(renderer.paint(
        "abbild".to_owned(),
        mail_html::RenderRequest {
            html: Arc::from(html),
            width,
            scale,
            images,
            dark: false,
            margin,
            // `MAILSCHRIFT=serif` zeichnet wie mit „Mit Serifen“ eingestellt.
            default_font: mail_html::DefaultFont {
                generic_family: if std::env::var("MAILSCHRIFT").as_deref() == Ok("serif") {
                    mail_html::GenericFamily::Serif
                } else {
                    mail_html::GenericFamily::SansSerif
                },
                font: None,
            },
        },
    ))
    .expect("Darstellung");
    let width_px = rendering.tiles[0].width;
    let height_px: u32 = rendering.tiles.iter().map(|k| k.height).sum();
    let mut rgba = Vec::with_capacity((width_px * height_px * 4) as usize);
    for tile in &rendering.tiles {
        rgba.extend_from_slice(&tile.rgba);
    }
    let file = std::fs::File::create(target).expect("Ziel anlegen");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width_px, height_px);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&rgba))
        .expect("PNG schreiben");
    println!(
        "{} × {} logisch, {} Kacheln, {:?}, fehlend: {}",
        rendering.width,
        rendering.height,
        rendering.tiles.len(),
        rendering.duration,
        rendering.missing.len()
    );
}
