use super::*;
// `gpui_kit::*` bringt ein eigenes `test`-Makro mit; hier gilt das
// gewöhnliche (siehe die Tests in `main.rs`).
use core::prelude::v1::test;
use mail_core::Run;

fn stand(text: &str, byte: usize) -> Stand {
    Stand {
        dokument: ComposeDocument {
            blocks: vec![ComposeBlock::paragraph(vec![Run::text(text)])],
        },
        anker: Position::new(0, byte),
        kopf: Position::new(0, byte),
    }
}

#[test]
fn tippen_an_einem_stueck_ist_ein_schritt() {
    let mut verlauf = Verlauf::default();
    verlauf.merken(&stand("", 0), Gruppe::Tippen);
    verlauf.nachher(Position::new(0, 1));
    verlauf.merken(&stand("a", 1), Gruppe::Tippen);
    verlauf.nachher(Position::new(0, 2));
    assert_eq!(verlauf.zurueck.len(), 1);
    // Woanders weitergetippt: ein neuer Schritt.
    verlauf.merken(&stand("ab", 0), Gruppe::Tippen);
    assert_eq!(verlauf.zurueck.len(), 2);
    // Löschen nach Tippen: ein neuer Schritt.
    verlauf.merken(&stand("xab", 1), Gruppe::Loeschen);
    assert_eq!(verlauf.zurueck.len(), 3);
    // Formatieren ist immer ein eigener Schritt.
    verlauf.merken(&stand("ab", 0), Gruppe::Sonst);
    verlauf.merken(&stand("ab", 0), Gruppe::Sonst);
    assert_eq!(verlauf.zurueck.len(), 5);
    assert!(verlauf.vor.is_empty());
}

#[test]
fn der_verlauf_ist_begrenzt() {
    let mut verlauf = Verlauf::default();
    for _ in 0..VERLAUF_HOECHSTENS + 20 {
        verlauf.merken(&stand("x", 0), Gruppe::Sonst);
    }
    assert_eq!(verlauf.zurueck.len(), VERLAUF_HOECHSTENS);
}

#[test]
fn nur_text_laesst_zitatzeichen_stehen() {
    let mut zitat = ComposeBlock::paragraph(vec![Run {
        bold: true,
        ..Run::text("alt")
    }]);
    zitat.quote = 1;
    let dokument = ComposeDocument {
        blocks: vec![ComposeBlock::paragraph(vec![Run::text("neu")]), zitat],
    };
    let klar = klartext(&dokument);
    assert_eq!(klar.blocks.len(), 2);
    assert_eq!(klar.blocks[1].text(), "> alt");
    assert!(klar.blocks.iter().all(|b| b.quote == 0));
    assert!(klar.blocks.iter().flat_map(|b| &b.runs).all(|l| !l.bold));
}

#[test]
fn farben_und_formate() {
    let block = ComposeBlock::paragraph(vec![
        Run::text("ab"),
        Run {
            color: Some("#c0392b".into()),
            ..Run::text("rot")
        },
    ]);
    let bereiche = farbbereiche(&block);
    assert_eq!(bereiche.len(), 1);
    assert_eq!(bereiche[0].0, 2..5);
    assert!(farbe_lesen("#zzzzzz").is_none());
    assert!(matches!(bildformat("IMAGE/PNG"), Some(ImageFormat::Png)));
    assert!(bildformat("application/pdf").is_none());
}

#[test]
fn wortzeichen() {
    assert!(ist_wortzeichen('ä'));
    assert!(ist_wortzeichen('ß'));
    assert!(ist_wortzeichen('7'));
    assert!(!ist_wortzeichen(' '));
    assert!(!ist_wortzeichen(','));
}

/// #1978: Over a signature or a mail longer than its box, the wheel and the
/// touchpad scroll the text and not the page around it.
#[test]
fn overflowing_text_keeps_the_scroll() {
    let room = point(px(0.0), px(240.0));
    let fits = point(px(0.0), px(0.0));
    let wheel_down = point(px(0.0), px(-60.0));
    let wheel_up = point(px(0.0), px(60.0));
    let swipe = point(px(3.0), px(-14.5));
    let gesture_end = point(px(0.0), px(0.0));
    for delta in [wheel_down, wheel_up, swipe, gesture_end] {
        assert!(keeps_scroll(delta, room), "{delta:?}");
    }
    // Text that fits leaves the scroll to the page.
    assert!(!keeps_scroll(wheel_down, fits));
    // A mostly sideways swipe is not the editor's: it does not scroll sideways.
    assert!(!keeps_scroll(point(px(-30.0), px(4.0)), room));
}
