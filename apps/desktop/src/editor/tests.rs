use super::*;
// `gpui_kit::*` brings its own `test` macro; the ordinary one applies here
// (see the tests in `main.rs`).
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
    // Typing on somewhere else: a new step.
    history.save(&state("ab", 0), Group::Typing);
    assert_eq!(history.back.len(), 2);
    // Deleting after typing: a new step.
    history.save(&state("xab", 1), Group::Delete);
    assert_eq!(history.back.len(), 3);
    // Formatting is always a step of its own.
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
    let ranges = color_ranges(&block);
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].0, 2..5);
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

/// #11905: outside the field the text scrolls along, faster further out;
/// inside it stands still — also in the last visible line.
#[test]
fn the_edge_scrolls_the_text() {
    use pointer::edge_scroll;
    let view = Bounds::new(point(px(0.0), px(100.0)), size(px(300.0), px(165.0)));
    assert_eq!(edge_scroll(px(180.0), view), None);
    assert_eq!(edge_scroll(px(255.0), view), None);
    let near = edge_scroll(px(270.0), view).unwrap();
    let far = edge_scroll(px(340.0), view).unwrap();
    assert!(near > px(0.0) && far > near);
    // Upwards the same with the opposite sign.
    assert_eq!(edge_scroll(px(95.0), view), Some(-near));
    // Limited, however far away the pointer is.
    assert_eq!(edge_scroll(px(2000.0), view), edge_scroll(px(9000.0), view));
}

#[test]
fn missed_beats_are_made_up_for() {
    use pointer::steps_since;
    assert_eq!(steps_since(None), 1.0);
    assert_eq!(steps_since(Some(Duration::from_millis(48))), 3.0);
    assert_eq!(steps_since(Some(Duration::from_secs(5))), 6.0);
}

/// What the press selected stays selected, whichever way the drag goes.
#[test]
fn a_drag_keeps_the_word_it_began_with() {
    use pointer::stretch;
    let at = Position::new;
    let word = (at(2, 4), at(2, 9));
    // Forward and backward: the header is on the side of the pointer.
    assert_eq!(stretch(word, (at(5, 0), at(5, 3))), (at(2, 4), at(5, 3)));
    assert_eq!(stretch(word, (at(1, 6), at(1, 8))), (at(2, 9), at(1, 6)));
    // Within the word nothing shrinks.
    assert_eq!(stretch(word, word), word);
    // An ordinary press: from there to the pointer.
    let press = (at(2, 4), at(2, 4));
    assert_eq!(stretch(press, (at(2, 7), at(2, 7))), (at(2, 4), at(2, 7)));
    assert_eq!(stretch(press, (at(0, 1), at(0, 1))), (at(2, 4), at(0, 1)));
}

#[test]
fn an_image_is_found_from_both_sides() {
    use pointer::images_at;
    let image = Run::image(mail_core::InlineImage {
        content_id: "bild".into(),
        width: 60,
        height: 40,
        old: String::new(),
    });
    let wide = image.text.len();
    let block = ComposeBlock::paragraph(vec![Run::text("ab"), image, Run::text("cd")]);
    assert_eq!(images_at(&block, 2), vec![(2, 2 + wide)]);
    assert_eq!(images_at(&block, 2 + wide), vec![(2, 2 + wide)]);
    assert!(images_at(&block, 1).is_empty());
    assert!(images_at(&block, 3 + wide).is_empty());
}
