use super::*;

fn run(text: &str) -> Run {
    Run::text(text)
}

fn bold(text: &str) -> Run {
    Run {
        bold: true,
        ..Run::text(text)
    }
}

fn block(kind: BlockKind, runs: Vec<Run>) -> ComposeBlock {
    ComposeBlock {
        kind,
        quote: 0,
        size: FontSize::Normal,
        align: TextAlign::Left,
        runs,
    }
}

/// A document with everything the editor can do.
fn everything() -> ComposeDocument {
    let mut quoted = ComposeBlock::paragraph(vec![run("Ursprünglicher Text")]);
    quoted.quote = 1;
    let mut deeper = block(BlockKind::Bullet { depth: 0 }, vec![run("Punkt im Zitat")]);
    deeper.quote = 2;
    let mut lower = ComposeBlock::paragraph(vec![run("Kleingedrucktes")]);
    lower.size = FontSize::Small;
    let mut large = block(BlockKind::Heading { level: 2 }, vec![run("Große Ansage")]);
    large.size = FontSize::Large;
    large.align = TextAlign::Center;
    ComposeDocument {
        blocks: vec![
            block(
                BlockKind::Heading { level: 1 },
                vec![run("Titel & <Sonderzeichen>")],
            ),
            ComposeBlock::paragraph(vec![
                run("Hallo "),
                bold("fett"),
                run(", "),
                Run {
                    italic: true,
                    underline: true,
                    ..run("kursiv unterstrichen")
                },
                run(" und "),
                Run {
                    strikethrough: true,
                    color: Some("#c0392b".into()),
                    ..run("rot durch")
                },
                run("."),
            ]),
            ComposeBlock::empty(),
            ComposeBlock::paragraph(vec![run(
                "  zwei Leerzeichen  vorn, Umbruch\nzweite Zeile ",
            )]),
            block(BlockKind::Bullet { depth: 0 }, vec![run("eins")]),
            block(BlockKind::Bullet { depth: 1 }, vec![run("eins.a")]),
            block(BlockKind::Bullet { depth: 0 }, vec![run("zwei")]),
            block(BlockKind::Numbered { depth: 0 }, vec![run("erstens")]),
            block(BlockKind::Numbered { depth: 0 }, vec![run("zweitens")]),
            ComposeBlock::paragraph(vec![
                run("Siehe "),
                Run {
                    link: Some("https://peppermint.example/a?b=1&c=2".into()),
                    ..run("die Seite")
                },
                run(" und "),
                Run::image(InlineImage {
                    content_id: "bild.1@rustymail".into(),
                    width: 120,
                    height: 40,
                    old: "Logo".into(),
                }),
            ]),
            quoted,
            deeper,
            lower,
            large,
            block(
                BlockKind::Preserved {
                    html: "<table><tbody><tr><td>Zelle</td></tr></tbody></table>".into(),
                },
                vec![],
            ),
            ComposeBlock::paragraph(vec![run("Ende")]),
        ],
    }
}

#[test]
fn round_trip_document_html_document() {
    let document = everything();
    let html = as_html(&document);
    let back = from_html(&html);
    assert_eq!(back, document, "\nHTML was:\n{html}");
    // And a second time: stable.
    assert_eq!(as_html(&back), html);
}

#[test]
fn html_is_fit_for_mail() {
    let html = as_html(&everything());
    for expected in [
        "<b>fett</b>",
        "<i><u>kursiv unterstrichen</u></i>",
        "<span style=\"color:#c0392b\"><s>rot durch</s></span>",
        "<a href=\"https://peppermint.example/a?b=1&amp;c=2\">die Seite</a>",
        "<img src=\"cid:bild.1@rustymail\" alt=\"Logo\" width=\"120\" height=\"40\"",
        "<blockquote type=\"cite\"",
        "<ul style=",
        "<ol style=",
        "Titel &amp; &lt;Sonderzeichen&gt;",
        "<div><br></div>",
        "style=\"font-size:12px\"",
        "<table>",
    ] {
        assert!(html.contains(expected), "missing {expected}:\n{html}");
    }
    // No classes and no style block: Gmail throws both away.
    assert!(!html.contains("class="));
    assert!(!html.contains("<style"));
}

#[test]
fn nested_list_stays_in_the_item() {
    let html = as_html_body(&everything());
    let one = html.find("eins<").unwrap();
    let inner = html[one..].find("<ul").unwrap() + one;
    let closing = html[one..].find("</li>").unwrap() + one;
    assert!(
        inner < closing,
        "the inner list belongs in the item \"eins\":\n{html}"
    );
}

#[test]
fn text_version() {
    let text = everything().as_text();
    let expected = [
        "Titel & <Sonderzeichen>",
        "Hallo fett, kursiv unterstrichen und rot durch.",
        "",
        "  zwei Leerzeichen  vorn, Umbruch",
        "zweite Zeile",
        "- eins",
        "  - eins.a",
        "- zwei",
        "1. erstens",
        "2. zweitens",
        "Siehe die Seite <https://peppermint.example/a?b=1&c=2> und [Logo]",
        "> Ursprünglicher Text",
        ">> - Punkt im Zitat",
        "Kleingedrucktes",
        "Große Ansage",
        "Zelle",
        "Ende",
    ]
    .join("\n");
    assert_eq!(text, expected);
}

#[test]
fn link_with_itself_as_text_appears_once() {
    let document = ComposeDocument {
        blocks: vec![ComposeBlock::paragraph(vec![Run {
            link: Some("https://a.example".into()),
            ..run("https://a.example")
        }])],
    };
    assert_eq!(document.as_text(), "https://a.example");
}

#[test]
fn insert_sanitizes() {
    let inserted = insert_from_html(
        r#"<p onclick="x()">Hallo <b>Welt</b></p><script>alert(1)</script>
           <img src="cid:x" onerror="stehlen()"><a href="javascript:boese()">Klick</a>
           <a href="data:text/html,boese">Daten</a><iframe src="https://fremd.example"></iframe>
           <img src="https://tracker.example/p.gif"><style>body{}</style>"#,
    );
    let html = as_html(&inserted.document).to_lowercase();
    for gone in [
        "script",
        "alert",
        "onerror",
        "stehlen",
        "onclick",
        "javascript",
        "data:",
        "iframe",
        "tracker",
    ] {
        assert!(!html.contains(gone), "{gone} is still there:\n{html}");
    }
    let text = inserted.document.as_text();
    assert!(text.contains("Hallo Welt"), "{text}");
    assert!(
        text.contains("Klick"),
        "the text of a removed link stays: {text}"
    );
    // Counter-check: an allowed link stays.
    let good = insert_from_html(r#"<a href="https://peppermint.example">gut</a>"#);
    assert!(as_html(&good.document).contains("href=\"https://peppermint.example\""));
    assert!(inserted.hints.iter().any(|h| h.contains("fremden Servern")));
}

#[test]
fn insert_embeds_data_images() {
    let png = crate::signature::tests_png(4, 3);
    let b64 = base64(&png);
    let inserted = insert_from_html(&format!(
        "<div>Vor <img src=\"data:image/png;base64,{b64}\" alt=\"Punkt\"> nach</div>"
    ));
    assert_eq!(inserted.images.len(), 1);
    let image = &inserted.images[0];
    assert!(
        image.content_id.starts_with(CID_IMAGE),
        "{}",
        image.content_id
    );
    assert_eq!(image.content, png);
    let in_text = inserted.document.images();
    assert_eq!(in_text.len(), 1);
    assert_eq!(in_text[0].content_id, image.content_id);
}

#[test]
fn foreign_html_becomes_readable() {
    // This is how it comes out of Outlook, Gmail and the browser.
    let document = from_html(
        r##"<html><body><p class="MsoNormal">Erster Absatz</p><p class="MsoNormal">Zweiter</p>
        <div dir="ltr"><span style="font-weight:bold">fett per Stil</span> und
        <font color="#00f">blau</font></div>
        <ul><li><p>in p</p></li><li>zwei<ol><li>innen</li></ol></li></ul>
        <h4>tiefe Überschrift</h4><div><br></div><div>nach Leerzeile</div></body></html>"##,
    );
    let text = document.as_text();
    assert_eq!(
        text,
        "Erster Absatz\n\nZweiter\n\nfett per Stil und blau\n- in p\n- zwei\n  1. innen\ntiefe Überschrift\n\nnach Leerzeile"
    );
    let bold: Vec<_> = document.blocks[4].runs.iter().filter(|l| l.bold).collect();
    assert_eq!(bold[0].text, "fett per Stil");
    assert!(
        document.blocks[4]
            .runs
            .iter()
            .any(|l| l.color.as_deref() == Some("#0000ff"))
    );
    assert_eq!(document.blocks[8].kind, BlockKind::Heading { level: 3 });
}

#[test]
fn table_is_kept() {
    let signature = r#"<table cellpadding="0" style="border:0"><tr><td><img src="cid:signatur.1@rustymail" width="80"></td><td style="color:#333"><b>Bastian</b><br>Peppermint</td></tr></table><div>Darunter</div>"#;
    let document = from_html(signature);
    assert_eq!(document.blocks.len(), 2);
    let BlockKind::Preserved { html } = &document.blocks[0].kind else {
        panic!("the table must stay preserved: {:?}", document.blocks[0]);
    };
    for part in [
        "cellpadding=\"0\"",
        "cid:signatur.1@rustymail",
        "<b>Bastian</b>",
        "color:#333",
    ] {
        assert!(html.contains(part), "{part} missing in {html}");
    }
    // And this is how it goes out again.
    assert!(as_html(&document).contains("cellpadding=\"0\""));
}

#[test]
fn own_signature_is_dropped_on_read() {
    let document = from_html(&format!(
        "<div>Text</div><div class=\"rustymail-signatur\" {}=\"1\"><b>Signatur</b></div>",
        crate::signature::MARKER
    ));
    assert_eq!(document.as_text(), "Text");
}

#[test]
fn quote_start_in_the_document() {
    let document = quote_document(
        true,
        None,
        "Am 1.1.2026 um 10:00 schrieb A:".into(),
        ComposeDocument::from_text("Hallo\n> älter"),
    );
    assert_eq!(document.quote_start(), 2, "{:#?}", document.blocks);
    assert_eq!(document.blocks[3].quote, 1);
    assert_eq!(document.blocks[4].quote, 2);
    let forward = mail_texts::forward_header_in(mail_texts::Language::German);
    let next = quote_document(
        false,
        Some("-- \nBastian".into()),
        format!("{forward}\nVon: A"),
        ComposeDocument::from_text("Original"),
    );
    let start = next.quote_start();
    assert_eq!(next.blocks[start].text(), forward);
    assert_eq!(next.blocks[2].text(), "-- ");
    assert_eq!(new_document(None).quote_start(), 1);
}

/// The English header is a forward header too: the signature goes above it
/// whatever language the app had when the draft was started.
#[test]
fn quote_start_finds_the_english_forward_header() {
    let forward = mail_texts::forward_header_in(mail_texts::Language::English);
    assert_eq!(forward, "---------- Forwarded message ----------");
    let next = quote_document(
        false,
        Some("-- \nBastian".into()),
        format!("{forward}\nFrom: A"),
        ComposeDocument::from_text("Original"),
    );
    let start = next.quote_start();
    assert_eq!(next.blocks[start].text(), forward);
    assert!(is_forward_header(&format!("  {forward} ")));
    assert!(!is_forward_header("---------- Forwarded ----------"));
}

// ─── Editing ───────────────────────────────────────────────────────────────

fn s(block: usize, byte: usize) -> Position {
    Position::new(block, byte)
}

fn texts(document: &ComposeDocument) -> Vec<String> {
    document.blocks.iter().map(ComposeBlock::text).collect()
}

#[test]
fn type_delete_split_join() {
    let mut d = ComposeDocument::default();
    let mut marker = replace(&mut d, s(0, 0), s(0, 0), "Grüße", &TextStyle::default());
    assert_eq!(marker, s(0, "Grüße".len()));
    marker = split(&mut d, marker);
    replace(&mut d, marker, marker, "Welt", &TextStyle::default());
    assert_eq!(texts(&d), ["Grüße", "Welt"]);
    // Split in the middle of a word.
    let marker2 = split(&mut d, s(0, 3));
    assert_eq!(texts(&d), ["Gr", "üße", "Welt"]);
    assert_eq!(marker2, s(1, 0));
    // Backspace at the start joins again.
    assert_eq!(backspace_at_start(&mut d, 1), s(0, 2));
    assert_eq!(texts(&d), ["Grüße", "Welt"]);
    // Delete across block boundaries.
    let marker = delete(&mut d, s(0, 2), s(1, 2));
    assert_eq!(marker, s(0, 2));
    assert_eq!(texts(&d), ["Grlt"]);
    assert_eq!(remove_at_end(&mut d, 0), s(0, 4));
    let _ = marker;
}

#[test]
fn toggle_bold_and_keep_typing() {
    let mut d = ComposeDocument::from_plain_text("Hallo Welt");
    assert!(toggle_style_flag(
        &mut d,
        s(0, 6),
        s(0, 10),
        StyleFlag::Bold
    ));
    assert_eq!(d.blocks[0].runs, vec![run("Hallo "), bold("Welt")]);
    // Inside the bold word, typing continues in bold.
    let style = typing_style(&d, s(0, 10));
    assert!(style.bold);
    replace(&mut d, s(0, 10), s(0, 10), "!", &style);
    assert_eq!(d.blocks[0].runs, vec![run("Hallo "), bold("Welt!")]);
    // All bold → toggling removes it.
    assert!(!toggle_style_flag(
        &mut d,
        s(0, 6),
        s(0, 11),
        StyleFlag::Bold
    ));
    assert_eq!(d.blocks[0].runs, vec![run("Hallo Welt!")]);
    // Partly bold → toggling makes everything bold.
    toggle_style_flag(&mut d, s(0, 0), s(0, 5), StyleFlag::Bold);
    assert!(toggle_style_flag(
        &mut d,
        s(0, 0),
        s(0, 11),
        StyleFlag::Bold
    ));
    assert_eq!(d.blocks[0].runs, vec![bold("Hallo Welt!")]);
}

#[test]
fn set_edit_remove_link() {
    let mut d = ComposeDocument::from_plain_text("Zur Seite gehen");
    assert!(set_link(
        &mut d,
        s(0, 4),
        s(0, 9),
        Some("peppermint.example".into())
    ));
    assert_eq!(
        d.blocks[0].runs[1].link.as_deref(),
        Some("https://peppermint.example")
    );
    let (from, until, target) = link_range(&d, s(0, 6)).unwrap();
    assert_eq!(
        (from, until, target.as_str()),
        (s(0, 4), s(0, 9), "https://peppermint.example")
    );
    // After the link, typing continues without the link.
    assert_eq!(typing_style(&d, s(0, 9)).link, None);
    assert!(typing_style(&d, s(0, 6)).link.is_some());
    // Dangerous targets are not set.
    assert!(!set_link(
        &mut d,
        from,
        until,
        Some("javascript:alert(1)".into())
    ));
    assert!(!set_link(
        &mut d,
        from,
        until,
        Some("data:text/html,x".into())
    ));
    assert_eq!(
        complete_link("a@b.example").as_deref(),
        Some("mailto:a@b.example")
    );
    set_link(&mut d, from, until, None);
    assert_eq!(d.blocks[0].runs, vec![run("Zur Seite gehen")]);
}

/// What someone types into the link dialog (on Android and iOS too, #11455).
#[test]
fn link_from_the_dialog() {
    let target = |input: &str| complete_link(input);
    assert_eq!(
        target("example.org").as_deref(),
        Some("https://example.org")
    );
    assert_eq!(
        target(" https://example.org/a?b=1 ").as_deref(),
        Some("https://example.org/a?b=1")
    );
    assert_eq!(
        target("lena@localhost").as_deref(),
        Some("mailto:lena@localhost")
    );
    assert_eq!(
        target("mailto:a@b.example").as_deref(),
        Some("mailto:a@b.example")
    );
    // Counter-check: what must not be a target.
    assert_eq!(target("javascript:alert(1)"), None);
    assert_eq!(target("javascript:alert(document.cookie)"), None);
    assert_eq!(target("data:text/html,x"), None);
    assert_eq!(target("file:///etc/passwd"), None);
    assert_eq!(target("zwei woerter.example"), None);
    assert_eq!(target(""), None);
    assert_eq!(target("hallo"), None);
}

#[test]
fn lists_indent_and_exit() {
    let mut d = ComposeDocument::from_plain_text("a\nb\nc");
    set_paragraph_format(&mut d, s(0, 0), s(2, 1), ParagraphFormat::Bullet);
    assert!(
        d.blocks
            .iter()
            .all(|b| b.kind == BlockKind::Bullet { depth: 0 })
    );
    assert!(indent(&mut d, s(1, 0), s(1, 0), 1));
    assert_eq!(d.blocks[1].kind, BlockKind::Bullet { depth: 1 });
    // Enter at the end of an item: a new item on the same level.
    let marker = split(&mut d, s(1, 1));
    assert_eq!(d.blocks[2].kind, BlockKind::Bullet { depth: 1 });
    // Enter in an empty item outdents, then it leaves the list.
    split(&mut d, marker);
    assert_eq!(d.blocks[2].kind, BlockKind::Bullet { depth: 0 });
    split(&mut d, marker);
    assert_eq!(d.blocks[2].kind, BlockKind::Paragraph);
    // The same button switches the list off again.
    set_paragraph_format(&mut d, s(0, 0), s(0, 0), ParagraphFormat::Bullet);
    assert_eq!(d.blocks[0].kind, BlockKind::Paragraph);
    // Numbered counts per level.
    let mut n = ComposeDocument::from_plain_text("x\ny\nz");
    set_paragraph_format(&mut n, s(0, 0), s(2, 0), ParagraphFormat::Numbered);
    indent(&mut n, s(1, 0), s(1, 0), 1);
    assert_eq!(n.numbers(), vec![Some(1), Some(1), Some(2)]);
}

#[test]
fn backspace_removes_the_shape_first() {
    let mut d = ComposeDocument::from_plain_text("a\nb");
    set_paragraph_format(&mut d, s(1, 0), s(1, 0), ParagraphFormat::Bullet);
    assert_eq!(backspace_at_start(&mut d, 1), s(1, 0));
    assert_eq!(d.blocks[1].kind, BlockKind::Paragraph);
    toggle_quote(&mut d, s(1, 0), s(1, 0));
    assert_eq!(d.blocks[1].quote, 1);
    assert_eq!(backspace_at_start(&mut d, 1), s(1, 0));
    assert_eq!(d.blocks[1].quote, 0);
    assert_eq!(backspace_at_start(&mut d, 1), s(0, 1));
    assert_eq!(texts(&d), ["ab"]);
}

#[test]
fn preserved_block_is_a_whole() {
    let mut d = from_html("<div>vor</div><table><tr><td>T</td></tr></table><div>nach</div>");
    assert!(d.blocks[1].is_preserved());
    // Typing at the preserved block writes into a new paragraph after it.
    let marker = replace(&mut d, s(1, 1), s(1, 1), "x", &TextStyle::default());
    assert_eq!(texts(&d), ["vor", "", "x", "nach"]);
    assert!(d.blocks[1].is_preserved());
    assert_eq!(marker, s(2, 1));
    // A selection that covers all of it deletes it.
    delete(&mut d, s(0, 3), s(2, 0));
    assert_eq!(texts(&d), ["vorx", "nach"]);
    // A selection that merely ends at it leaves it in place.
    let mut d = from_html("<div>vor</div><table><tr><td>T</td></tr></table>");
    delete(&mut d, s(0, 1), s(1, 0));
    assert_eq!(d.blocks.len(), 2);
    assert!(d.blocks[1].is_preserved());
    // Backspace after it removes it.
    let mut d = from_html("<table><tr><td>T</td></tr></table><div>nach</div>");
    backspace_at_start(&mut d, 1);
    assert_eq!(texts(&d), ["nach"]);
}

#[test]
fn cut_and_paste() {
    let mut d = everything();
    let part = snippet(&d, s(1, 6), s(4, 2));
    assert_eq!(
        texts(&part),
        [
            "fett, kursiv unterstrichen und rot durch.",
            "",
            "  zwei Leerzeichen  vorn, Umbruch\nzweite Zeile ",
            "ei"
        ]
    );
    assert!(part.blocks[0].runs[0].bold);
    let mut target = ComposeDocument::from_plain_text("AB");
    let marker = insert_document(&mut target, s(0, 1), s(0, 1), part.clone());
    assert_eq!(target.blocks.len(), 4);
    assert_eq!(
        target.blocks[0].text(),
        "Afett, kursiv unterstrichen und rot durch."
    );
    assert_eq!(target.blocks[3].text(), "eiB");
    assert_eq!(marker, s(3, 2));
    // A single line fits into the paragraph without changing its format.
    let single_line = snippet(&d, s(0, 0), s(0, 5));
    let marker = insert_document(&mut d, s(5, 0), s(5, 0), single_line);
    assert_eq!(d.blocks[5].text(), "Titeleins.a");
    assert_eq!(d.blocks[5].kind, BlockKind::Bullet { depth: 1 });
    assert_eq!(marker, s(5, 5));
}

#[test]
fn clear_formatting_keeps_link_and_list() {
    let mut d = everything();
    clear_formatting(&mut d, s(0, 0), s(9, 20));
    assert_eq!(d.blocks[0].kind, BlockKind::Paragraph);
    assert!(
        d.blocks[1]
            .runs
            .iter()
            .all(|l| !l.bold && !l.italic && l.color.is_none())
    );
    assert_eq!(d.blocks[4].kind, BlockKind::Bullet { depth: 0 });
    assert!(d.blocks[9].runs.iter().any(|l| l.link.is_some()));
}

#[test]
fn color_is_normalized() {
    let mut d = ComposeDocument::from_plain_text("rot");
    set_color(&mut d, s(0, 0), s(0, 3), Some("#F00".into()));
    assert_eq!(d.blocks[0].runs[0].color.as_deref(), Some("#ff0000"));
    set_color(&mut d, s(0, 0), s(0, 3), Some("url(javascript:x)".into()));
    assert_eq!(d.blocks[0].runs[0].color, None);
}

#[test]
fn prepare_image_validates() {
    let png = crate::signature::tests_png(1200, 300);
    let embedded = prepare_image(crate::DraftFile {
        file_name: "Bildschirm.png".into(),
        media_type: None,
        content: png,
    })
    .unwrap();
    assert_eq!((embedded.inline.width, embedded.inline.height), (600, 150));
    assert_eq!(embedded.image.media_type, "image/png");
    assert_eq!(embedded.inline.old, "Bildschirm");
    assert!(
        prepare_image(crate::DraftFile {
            file_name: "x.pdf".into(),
            media_type: None,
            content: b"%PDF-1.4".to_vec(),
        })
        .is_err()
    );
}

#[test]
fn align_round_trip() {
    let mut d = ComposeDocument {
        blocks: vec![
            ComposeBlock::paragraph(vec![run("Logo")]),
            ComposeBlock::paragraph(vec![run("Gruß")]),
        ],
    };
    set_align(&mut d, s(0, 0), s(1, 1), TextAlign::Center);
    d.blocks[1].align = TextAlign::Right;
    let html = as_html_body(&d);
    assert!(
        html.contains("<div style=\"text-align:center\">Logo</div>"),
        "{html}"
    );
    assert!(html.contains("text-align:right"), "{html}");
    assert_eq!(from_html(&html), d);
    // Foreign spellings: `align`, `<center>`, style on the `<p>`.
    let foreign = from_html(
        "<div align=\"center\">A</div><center>B</center>\
         <p style=\"margin:0;text-align: right\">C</p><div>D</div>",
    );
    let directions: Vec<_> = foreign.blocks.iter().map(|b| b.align).collect();
    assert_eq!(
        directions,
        [
            TextAlign::Center,
            TextAlign::Center,
            TextAlign::Right,
            TextAlign::Left
        ]
    );
    // Enter keeps the alignment, "Formatierung entfernen" removes it.
    let end = split(&mut d, s(0, 4));
    assert_eq!(d.blocks[end.block].align, TextAlign::Center);
    clear_formatting(&mut d, s(0, 0), s(2, 0));
    assert!(d.blocks.iter().all(|b| b.align == TextAlign::Left));
}

fn base64(data: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for piece in data.chunks(3) {
        let b = [
            piece[0],
            *piece.get(1).unwrap_or(&0),
            *piece.get(2).unwrap_or(&0),
        ];
        let number = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= piece.len() {
                out.push(CHARS[((number >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Executable content in a preserved block (#11537). What counts is what the
/// core's sanitizer removes.
const EVIL_TABLE: &str = r#"<table><tbody><tr><td><a href="javascript:boese()" onclick="boese()">k</a><img src="x.png" onerror="boese()"><script>boese()</script></td></tr></tbody></table>"#;

fn executable(html: &str) -> Vec<&'static str> {
    let lower = html.to_ascii_lowercase();
    ["javascript:", "onclick", "onerror", "<script"]
        .into_iter()
        .filter(|word| lower.contains(word))
        .collect()
}

/// A preserved block may come from a draft saved with an older sanitizer,
/// or across the FFI boundary. It still goes out only sanitized.
#[test]
fn preserved_goes_out_only_sanitized() {
    let document = ComposeDocument {
        blocks: vec![block(
            BlockKind::Preserved {
                html: EVIL_TABLE.into(),
            },
            vec![],
        )],
    };
    let html = as_html(&document);
    assert_eq!(executable(&html), Vec::<&str>::new(), "{html}");
    assert!(
        html.contains("<table>") && html.contains(">k</a>"),
        "{html}"
    );
}

/// Ordinary tables with links go out byte for byte as they are in the
/// block.
#[test]
fn harmless_preserved_stays_byte_identical() {
    let table = r#"<table cellpadding="0" style="border:0"><tbody><tr><td style="color:#333"><a href="https://beispiel.example/a?b=1&amp;c=2">Web</a> <a href="mailto:k@beispiel.example">Mail</a><br><img src="cid:logo.1@rustymail" width="80" alt="Logo"></td></tr></tbody></table>"#;
    let document = ComposeDocument {
        blocks: vec![block(BlockKind::Preserved { html: table.into() }, vec![])],
    };
    assert_eq!(as_html_body(&document), format!("{table}\n"));
    // Coming in likewise: what html5ever writes, the sanitizer leaves alone.
    assert_eq!(from_html(&as_html(&document)), document);
}

/// Coming in: even if a caller passes unsanitized HTML, nothing executable
/// ends up in the preserved block.
#[test]
fn preserved_comes_in_only_sanitized() {
    let document = from_html(EVIL_TABLE);
    let BlockKind::Preserved { html } = &document.blocks[0].kind else {
        panic!("table not preserved: {:?}", document.blocks);
    };
    assert_eq!(executable(html), Vec::<&str>::new(), "{html}");
}
