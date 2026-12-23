use super::*;
// `gpui_kit::*` bringt ein eigenes `test`-Makro mit; hier gilt das
// gewöhnliche (siehe die Tests in `main.rs`).
use core::prelude::v1::test;
use mail_core::Run;

fn state(text: &str, byte: usize) -> State {
    State {
        document: ComposeDocument {
            blocks: vec![ComposeBlock::paragraph(vec![Run::text(text)])],
        },
        anchor: Position::new(0, byte),
        header: Position::new(0, byte),
    }
}

#[test]
fn typing_in_one_go_is_one_step() {
    let mut history = History::default();
    history.save(&state("", 0), Group::Typing);
    history.after(Position::new(0, 1));
    history.save(&state("a", 1), Group::Typing);
    history.after(Position::new(0, 2));
    assert_eq!(history.back.len(), 1);
    // Woanders weitergetippt: ein neuer Schritt.
    history.save(&state("ab", 0), Group::Typing);
    assert_eq!(history.back.len(), 2);
    // Löschen nach Tippen: ein neuer Schritt.
    history.save(&state("xab", 1), Group::Delete);
    assert_eq!(history.back.len(), 3);
    // Formatieren ist immer ein eigener Schritt.
    history.save(&state("ab", 0), Group::Other);
    history.save(&state("ab", 0), Group::Other);
    assert_eq!(history.back.len(), 5);
    assert!(history.forward.is_empty());
}

#[test]
fn the_history_is_limited() {
    let mut history = History::default();
    for _ in 0..HISTORY_MAX + 20 {
        history.save(&state("x", 0), Group::Other);
    }
    assert_eq!(history.back.len(), HISTORY_MAX);
}

#[test]
fn plain_text_keeps_quote_marks() {
    let mut quote = ComposeBlock::paragraph(vec![Run {
        bold: true,
        ..Run::text("alt")
    }]);
    quote.quote = 1;
    let document = ComposeDocument {
        blocks: vec![ComposeBlock::paragraph(vec![Run::text("neu")]), quote],
    };
    let clear = to_plain_text(&document);
    assert_eq!(clear.blocks.len(), 2);
    assert_eq!(clear.blocks[1].text(), "> alt");
    assert!(clear.blocks.iter().all(|b| b.quote == 0));
    assert!(clear.blocks.iter().flat_map(|b| &b.runs).all(|l| !l.bold));
}

#[test]
fn colors_and_formats() {
    let block = ComposeBlock::paragraph(vec![
        Run::text("ab"),
        Run {
            color: Some("#c0392b".into()),
            ..Run::text("rot")
        },
    ]);
    let pane_widths = color_ranges(&block);
    assert_eq!(pane_widths.len(), 1);
    assert_eq!(pane_widths[0].0, 2..5);
    assert!(read_color("#zzzzzz").is_none());
    assert!(matches!(image_format("IMAGE/PNG"), Some(ImageFormat::Png)));
    assert!(image_format("application/pdf").is_none());
}

#[test]
fn word_chars() {
    assert!(is_word_char('ä'));
    assert!(is_word_char('ß'));
    assert!(is_word_char('7'));
    assert!(!is_word_char(' '));
    assert!(!is_word_char(','));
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
