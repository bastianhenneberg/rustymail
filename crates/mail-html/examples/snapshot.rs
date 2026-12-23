//! Paints an HTML file like the original view and writes a PNG —
//! for comparison with a browser at the same width.
//!
//! `cargo run -p mail-html --example snapshot -- <file.html> <width> <target.png> [scale] [margin]`
//!
//! `BILD=<file>` uses this image for every image address in the mail — like
//! "Load images", only without network.
//!
//! Without `margin` no margin (like a browser window); `16` like the reading view.

use std::collections::HashMap;
use std::sync::Arc;

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let [_, file, width, target, rest @ ..] = arguments.as_slice() else {
        eprintln!("Usage: snapshot <file.html> <width> <target.png> [scale] [margin]");
        std::process::exit(2);
    };
    let html = std::fs::read_to_string(file).expect("read HTML");
    let width: f32 = width.parse().expect("width");
    let scale: f32 = rest.first().map_or(1.0, |s| s.parse().expect("scale"));
    let margin: f32 = rest.get(1).map_or(0.0, |s| s.parse().expect("margin"));
    let renderer = mail_html::Renderer::spawn();
    let images: HashMap<String, Arc<Vec<u8>>> = std::env::var("BILD")
        .map(|image| {
            let image = Arc::new(std::fs::read(image).expect("read BILD"));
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
            // `MAILSCHRIFT=serif` paints as if "With serifs" were selected.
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
    .expect("rendering");
    let width_px = rendering.tiles[0].width;
    let height_px: u32 = rendering.tiles.iter().map(|k| k.height).sum();
    let mut rgba = Vec::with_capacity((width_px * height_px * 4) as usize);
    for tile in &rendering.tiles {
        rgba.extend_from_slice(&tile.rgba);
    }
    let file = std::fs::File::create(target).expect("create target");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width_px, height_px);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&rgba))
        .expect("write PNG");
    println!(
        "{} × {} logical, {} tiles, {:?}, missing: {}",
        rendering.width,
        rendering.height,
        rendering.tiles.len(),
        rendering.duration,
        rendering.missing.len()
    );
}
