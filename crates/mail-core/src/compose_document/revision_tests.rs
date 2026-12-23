use super::revision::*;
use super::*;

fn bold(text: &str) -> Run {
    Run {
        bold: true,
        ..Run::text(text)
    }
}

fn link(text: &str) -> Run {
    Run {
        link: Some("https://beispiel.example/".into()),
        ..Run::text(text)
    }
}

fn picture() -> Run {
    Run::image(InlineImage {
        content_id: "bild.1".into(),
        old: String::new(),
        width: 10,
        height: 10,
    })
}

fn document(blocks: Vec<ComposeBlock>) -> ComposeDocument {
    ComposeDocument { blocks }
}

fn all(document: &ComposeDocument) -> Vec<RevisionLine> {
    revision_lines(document, Position::default(), end(document))
}

/// Revises everything and returns the document and the count of losses.
fn revise(mut document: ComposeDocument, new: &[&str]) -> (ComposeDocument, usize) {
    let lines = all(&document);
    let new: Vec<String> = new.iter().map(|line| line.to_string()).collect();
    let plan = plan_revision(&document, &lines, &new).expect("fits");
    let lost = plan.lost;
    apply_revision(&mut document, &plan);
    let text: Vec<String> = all(&document).into_iter().map(|line| line.text).collect();
    assert_eq!(text, new, "the document holds exactly the new text");
    (document, lost)
}

#[test]
fn a_correction_keeps_bold_lists_and_links() {
    let mut item = ComposeBlock::paragraph(vec![
        Run::text("bitte "),
        bold("wircklich"),
        Run::text(" "),
        link("hir"),
        Run::text(" lesen"),
    ]);
    item.kind = BlockKind::Bullet { depth: 1 };
    let (after, lost) = revise(document(vec![item]), &["Bitte wirklich hier lesen"]);
    assert_eq!(lost, 0);
    let block = &after.blocks[0];
    assert_eq!(block.kind, BlockKind::Bullet { depth: 1 });
    assert_eq!(
        block.runs,
        vec![
            Run::text("Bitte "),
            bold("wirklich"),
            Run::text(" "),
            link("hier"),
            Run::text(" lesen"),
        ]
    );
}

#[test]
fn a_replaced_bold_passage_stays_bold() {
    let before = document(vec![ComposeBlock::paragraph(vec![
        Run::text("Das ist "),
        bold("sehr wichtig"),
        Run::text(" für uns."),
    ])]);
    let (after, lost) = revise(before, &["Das ist absolut entscheidend für uns."]);
    assert_eq!(lost, 0);
    assert_eq!(after.blocks[0].runs[1], bold("absolut entscheidend"));
}

/// The one case in which formatting cannot be carried over is counted, so
/// that the preview can say it.
#[test]
fn losing_formatting_is_counted() {
    let before = document(vec![ComposeBlock::paragraph(vec![
        Run::text("Ich will "),
        bold("sofort"),
        Run::text(" Geld zurück"),
    ])]);
    let (after, lost) = revise(before, &["Bitte erstatten Sie mir den Betrag"]);
    assert_eq!(lost, 1);
    assert!(after.blocks[0].runs.iter().all(|run| !run.bold));

    let before = document(vec![ComposeBlock::paragraph(vec![
        Run::text("Siehe "),
        link("Angebot"),
        Run::text(" bitte."),
    ])]);
    assert_eq!(revise(before, &["Siehe bitte."]).1, 1);
}

#[test]
fn inserting_next_to_bold_is_not_bold() {
    let before = document(vec![ComposeBlock::paragraph(vec![
        bold("Achtung"),
        Run::text(" bitte lesen"),
    ])]);
    let (after, lost) = revise(before, &["Achtung, bitte lesen"]);
    assert_eq!(lost, 0);
    assert_eq!(
        after.blocks[0].runs,
        vec![bold("Achtung"), Run::text(", bitte lesen")]
    );
}

#[test]
fn images_and_preserved_blocks_never_go_out_and_never_go_away() {
    let preserved = ComposeBlock {
        kind: BlockKind::Preserved {
            html: "<table></table>".into(),
        },
        ..ComposeBlock::empty()
    };
    let before = document(vec![
        ComposeBlock::paragraph(vec![Run::text("anbei "), picture(), Run::text(" das bild")]),
        preserved.clone(),
        ComposeBlock::paragraph(vec![picture()]),
        ComposeBlock::paragraph(vec![Run::text("gruß")]),
    ]);
    let sent: Vec<String> = all(&before).into_iter().map(|line| line.text).collect();
    assert_eq!(sent, ["anbei [[1]] das bild", "gruß"]);
    let (after, _) = revise(before, &["Anbei [[1]] das Bild", "Gruß"]);
    assert_eq!(after.images().len(), 2);
    assert_eq!(after.blocks[1], preserved);
    assert_eq!(after.blocks[0].text(), "Anbei \u{FFFC} das Bild");
}

#[test]
fn a_typed_marker_is_not_taken_for_an_image() {
    let before = document(vec![ComposeBlock::paragraph(vec![
        Run::text("Quelle [[1]] und "),
        picture(),
    ])]);
    let sent = all(&before)[0].text.clone();
    assert_eq!(sent, "Quelle [[1]] und [[2]]");
    let (after, _) = revise(before, &["Quelle [[1]] sowie [[2]]"]);
    assert_eq!(after.blocks[0].text(), "Quelle [[1]] sowie \u{FFFC}");
}

#[test]
fn quote_and_signature_are_not_own_text() {
    let original = ComposeDocument::from_plain_text("Geheime Zeile");
    let mut reply = quote_document(
        true,
        Some("-- \nFirma GmbH".into()),
        "Am 23.12.2026 schrieb Eva:".into(),
        original,
    );
    reply.blocks[0] = ComposeBlock::paragraph(vec![Run::text("hallo Eva")]);
    let sent = |document: &ComposeDocument| -> Vec<String> {
        all(document).into_iter().map(|line| line.text).collect()
    };
    assert_eq!(sent(&reply), ["hallo Eva"]);
    // The same mail in "Nur Text": the quote is only lines with ">".
    let plain = ComposeDocument::from_plain_text(&reply.as_text());
    assert_eq!(sent(&plain), ["hallo Eva"]);
    // A selection that lies only in the quote has nothing to revise.
    let last = reply.blocks.len() - 1;
    assert!(revision_lines(&reply, Position::new(last, 0), end(&reply)).is_empty());
}

#[test]
fn only_the_selected_part_changes() {
    let mut before = document(vec![
        ComposeBlock::paragraph(vec![Run::text("eins zwei\ndrei vier")]),
        ComposeBlock::paragraph(vec![Run::text("fünf")]),
    ]);
    let lines = revision_lines(&before, Position::new(0, 5), Position::new(0, 14));
    let sent: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(sent, ["zwei", "drei"]);
    let plan = plan_revision(&before, &lines, &["ZWEI".into(), "DREI".into()]).expect("fits");
    let caret = apply_revision(&mut before, &plan);
    assert_eq!(before.blocks[0].text(), "eins ZWEI\nDREI vier");
    assert_eq!(caret, Some(Position::new(0, 14)));
    assert_eq!(before.blocks[1].text(), "fünf");
}

#[test]
fn an_answer_that_does_not_fit_changes_nothing() {
    let before = document(vec![ComposeBlock::paragraph(vec![
        Run::text("Bild "),
        picture(),
    ])]);
    let lines = all(&before);
    assert_eq!(plan_revision(&before, &lines, &[]), None);
    assert_eq!(plan_revision(&before, &lines, &["Bild".into()]), None);
    let same = [lines[0].text.clone()];
    assert!(
        plan_revision(&before, &lines, &same)
            .expect("fits")
            .is_empty()
    );
}

#[test]
fn the_comparison_reads_as_old_and_new() {
    use DiffKind::{Added, Removed, Same};
    let pieces = |old: &str, new: &str| -> Vec<(DiffKind, String)> {
        text_diff(old.into(), new.into())
            .into_iter()
            .map(|piece| (piece.kind, piece.text))
            .collect()
    };
    assert_eq!(
        pieces("vielen dank,\nbis bald", "Vielen Dank,\nbis bald"),
        vec![
            (Removed, "vielen".into()),
            (Added, "Vielen".into()),
            (Same, " ".into()),
            (Removed, "dank".into()),
            (Added, "Dank".into()),
            (Same, ",\nbis bald".into()),
        ]
    );
    assert_eq!(pieces("gleich", "gleich"), vec![(Same, "gleich".into())]);
    // Whatever the change: the pieces give back both texts.
    for (old, new) in [
        ("Ich will Rabatt, sonst gehe ich.", "Ein Rabatt wäre schön."),
        ("a\nb", "a b c"),
        ("", "neu"),
        ("weg 🙂", ""),
    ] {
        let all = pieces(old, new);
        let side = |without: DiffKind| -> String {
            all.iter()
                .filter(|(kind, _)| *kind != without)
                .map(|(_, text)| text.as_str())
                .collect()
        };
        assert_eq!(side(Added), old);
        assert_eq!(side(Removed), new);
    }
}

#[test]
fn gaps_are_brackets_with_words() {
    let text = "Am [Datum] um [Uhrzeit, Ort], siehe [1] und [[2]] [offen";
    let found: Vec<&str> = gaps(text).into_iter().map(|range| &text[range]).collect();
    assert_eq!(found, ["[Datum]", "[Uhrzeit, Ort]"]);
    assert!(gaps(&format!("[{}]", "x".repeat(60))).is_empty());
}
