//! Made-up threads. Every rule that hides something has a
//! counter-check showing that it does NOT apply to something that occurs only once.

use super::*;
use crate::info::{Address, Body, MessageInfo};

const JANA: &str = "j.albrecht@hafenkontor.example";
const TOBIAS: &str = "t.wendt@hafenkontor.example";
const ME: &str = "ich@beispiel.example";

const SIG_JANA: &str = "<p class=MsoNormal><b>Jana Albrecht</b><br>Projektleitung Digitales</p>\
<p class=MsoNormal>Hafenkontor Logistik GmbH<br>Am Speicher 4 · 28217 Bremen<br>Tel. 0421 555 0192</p>\
<p class=MsoNormal><img src=\"cid:logo001@hafenkontor\" alt=\"\"></p>\
<p class=MsoNormal style=\"font-size:8pt\">Geschäftsführung: Henrik Lassen · Amtsgericht Bremen HRB 99999</p>";

fn html(id: &str, from: &str, subject: &str, html: &str) -> MessageInfo {
    MessageInfo {
        id: id.into(),
        thread_id: "t".into(),
        subject: subject.into(),
        from: Address {
            name: None,
            address: from.into(),
        },
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        sent_at: 0,
        unread: false,
        body: Body::Html {
            document: crate::document::from_html(html),
            text_fallback: crate::body::text_from_html(html),
            html: html.into(),
        },
        attachments: Vec::new(),
        from_me: false,
        reply_to_id: None,
        quote_fold: None,
    }
}

fn text(id: &str, from: &str, subject: &str, content: &str) -> MessageInfo {
    MessageInfo {
        body: Body::Text {
            content: content.into(),
        },
        ..html(id, from, subject, "")
    }
}

fn outlook(own: &str, signature: &str, quote: &str) -> String {
    format!(
        "<html><body><div class=WordSection1>{own}{signature}<p class=MsoNormal>&nbsp;</p>{quote}</div></body></html>"
    )
}

fn outlook_header(from: &str, subject: &str) -> String {
    format!(
        "<div style=\"border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0cm 0cm 0cm\">\
<p class=MsoNormal><b>Von:</b> {from}<br><b>Gesendet:</b> Montag, 14. Dezember 2026 09:12<br>\
<b>An:</b> Benutzer, Ich<br><b>Betreff:</b> {subject}</p></div>"
    )
}

/// The inner part of a `<body>` — that is how a quoted mail appears in the quote.
fn inner(whole: &str) -> &str {
    let start = whole
        .find("<body>")
        .map(|position| position + 6)
        .unwrap_or(0);
    let end = whole.rfind("</body>").unwrap_or(whole.len());
    &whole[start..end]
}

const FIRST: &str = "<p class=MsoNormal>Guten Morgen, wir müssen festlegen, unter welchen Domains \
Test- und Live-System des Kundenportals laufen sollen. Haben Sie einen Vorschlag?</p>\
<p class=MsoNormal>Viele Grüße<br>Jana Albrecht</p>";
const REPLY_ME: &str = "<p>Mein Vorschlag: test.hafenkontor.example für das Testsystem und \
portal.hafenkontor.example für das Live-System. Beide bekommen ein eigenes Zertifikat.</p><p>Viele Grüße</p>";
const THIRD: &str = "<p class=MsoNormal>Danke für den Vorschlag. Wir nehmen portal.hafenkontor.example, \
das Testsystem bitte ohne öffentlichen Eintrag in Suchmaschinen.</p>\
<p class=MsoNormal>Viele Grüße<br>Jana Albrecht</p>";

/// Three messages: Jana asks, I reply (Thunderbird quote), Jana
/// replies with an Outlook quote of my reply together with her question.
fn thread() -> Vec<MessageInfo> {
    let one = outlook(FIRST, SIG_JANA, "");
    let two = format!(
        "<html><body>{REPLY_ME}<div class=\"moz-cite-prefix\">Am 14.12.2026 um 09:12 schrieb Jana Albrecht:<br></div>\
<blockquote type=\"cite\">{}</blockquote></body></html>",
        inner(&one)
    );
    let three = outlook(
        THIRD,
        SIG_JANA,
        &format!("{}{}", outlook_header("Ich", "Re: Domains"), inner(&two)),
    );
    vec![
        html("1", JANA, "Domains", &one),
        html("2", ME, "Re: Domains", &two),
        html("3", JANA, "AW: Re: Domains", &three),
    ]
}

fn revision(quote_fold: &QuoteFold) -> String {
    let html = quote_fold.without_quote.as_deref().expect("folded");
    crate::body::text_from_html(html)
}

#[test]
fn the_confirmed_outlook_history_is_folded() {
    let folds = fold(&thread());
    let three = &folds[2];
    let rest = revision(three);
    assert!(
        rest.contains("ohne öffentlichen Eintrag"),
        "own text stays: {rest}"
    );
    assert!(
        rest.contains("Hafenkontor Logistik GmbH"),
        "the signature stays in without_quote"
    );
    assert!(
        !rest.contains("Mein Vorschlag"),
        "my quoted reply is gone: {rest}"
    );
    assert!(!rest.contains("Von:"), "the Outlook header is gone: {rest}");
    assert_eq!(
        three.quoted_count, 2,
        "quoted are my reply and Jana's question"
    );
}

#[test]
fn the_thunderbird_history_goes_with_its_attribution() {
    let folds = fold(&thread());
    let rest = revision(&folds[1]);
    assert!(rest.contains("Mein Vorschlag"));
    assert!(
        !rest.contains("schrieb"),
        "the attribution belongs to the quoted history: {rest}"
    );
    assert!(!rest.contains("Guten Morgen"));
    assert_eq!(folds[1].quoted_count, 1);
}

#[test]
fn the_first_message_has_nothing_to_fold() {
    assert_eq!(fold(&thread())[0], QuoteFold::default());
}

/// Counter-check: the quoted history contains a paragraph that does not
/// exist elsewhere in the thread — then everything stays.
#[test]
fn an_unconfirmed_paragraph_in_the_history_prevents_folding() {
    let mut messages = thread();
    let one = outlook(FIRST, SIG_JANA, "");
    let with_foreign = outlook(
        THIRD,
        SIG_JANA,
        &format!(
            "{}<p>Nur hier steht, dass der Vertrag am 31. Januar ausläuft und niemand verlängert hat.</p>{}",
            outlook_header("Ich", "Re: Domains"),
            inner(&one)
        ),
    );
    messages[2] = html("3", JANA, "AW: Re: Domains", &with_foreign);
    assert_eq!(fold(&messages)[2].without_quote, None);
}

/// Counter-check: if the quoted message is missing from the thread (it is in
/// another folder, or it was never here), the quoted history stays.
#[test]
fn without_the_original_in_the_thread_the_gmail_quote_stays() {
    let response = "<html><body><div dir=\"ltr\">Passt für mich, bitte so freigeben.<br>Clara</div>\
<div class=\"gmail_quote\"><div class=\"gmail_attr\">Am Mo., 14. Dez. 2026 um 18:06 Uhr schrieb Ines Vogt:</div>\
<blockquote class=\"gmail_quote\">Hallo Clara, anbei der zweite Entwurf mit den geänderten Farben. \
Die Schrift ist jetzt eine Stufe größer.</blockquote></div></body></html>";
    let folds = fold(&[html("1", "clara@mail.example", "Re: Entwurf", response)]);
    assert_eq!(folds[0].without_quote, None);
}

#[test]
fn the_gmail_history_goes_when_the_original_is_shown() {
    let original = "<html><body><div>Hallo Clara, anbei der zweite Entwurf mit den geänderten Farben. \
Die Schrift ist jetzt eine Stufe größer.</div></body></html>";
    let response = "<html><body><div dir=\"ltr\">Passt für mich, bitte so freigeben.<br>Clara</div>\
<div class=\"gmail_quote\"><div class=\"gmail_attr\">Am Mo., 14. Dez. 2026 um 18:06 Uhr schrieb Ines Vogt:</div>\
<blockquote class=\"gmail_quote\">Hallo Clara, anbei der zweite Entwurf mit den geänderten Farben. \
Die Schrift ist jetzt eine Stufe größer.</blockquote></div></body></html>";
    let folds = fold(&[
        html("1", "ines@beispiel.example", "Entwurf", original),
        html("2", "clara@mail.example", "Re: Entwurf", response),
    ]);
    let rest = revision(&folds[1]);
    assert!(rest.contains("Passt für mich"));
    assert!(!rest.contains("zweite Entwurf"), "{rest}");
}

/// Whoever replies between the lines still has own text after the first
/// quote: cut nothing off.
#[test]
fn inline_replies_stay_whole() {
    let question = text(
        "1",
        "m.lehmann@druckerei.example",
        "Druckdaten",
        "Zwei Fragen:\n1) Beschnitt 3 mm?\n2) Papier 170 g matt?\n",
    );
    let response = text(
        "2",
        ME,
        "Re: Druckdaten",
        "Hallo Frau Lehmann,\n\n> 1) Beschnitt 3 mm?\nJa, 3 mm rundum.\n\n> 2) Papier 170 g matt?\nLieber 200 g.\n",
    );
    assert_eq!(fold(&[question, response])[1].without_quote, None);
}

#[test]
fn a_text_quote_at_the_end_goes_with_its_attribution() {
    let question = text(
        "1",
        JANA,
        "Frage",
        "Brauchen Sie für das Zertifikat etwas von uns?\n",
    );
    let response = text(
        "2",
        ME,
        "Re: Frage",
        "Nein, das stellen wir selbst aus.\n\nAm 17.12.2026 um 13:15 schrieb Jana Albrecht:\n> Brauchen Sie für das Zertifikat etwas von uns?\n",
    );
    let quote_fold = &fold(&[question, response])[1];
    assert_eq!(
        quote_fold.without_quote.as_deref(),
        Some("Nein, das stellen wir selbst aus.")
    );
}

/// In a forward the quote is the content.
#[test]
fn a_forward_stays_whole() {
    let mut messages = thread();
    let three = messages.pop().expect("three");
    let html_three = match &three.body {
        Body::Html { html, .. } => html.clone(),
        Body::Text { .. } => unreachable!(),
    };
    messages.push(html("3", JANA, "WG: Domains", &html_three));
    assert_eq!(fold(&messages)[2].without_quote, None);
}

/// If there is nothing but emptiness above the quoted history, everything stays — an
/// empty message would be worse than a long one.
#[test]
fn without_own_text_the_quote_stays() {
    let mut messages = thread();
    let one = outlook(FIRST, SIG_JANA, "");
    let empty = format!(
        "<html><body><p>&nbsp;</p>{}{}</body></html>",
        outlook_header("Jana Albrecht", "Domains"),
        inner(&one)
    );
    messages.push(html("4", TOBIAS, "AW: Domains", &empty));
    assert_eq!(fold(&messages)[3].without_quote, None);
}

#[test]
fn the_repeated_signature_becomes_one_line() {
    let folds = fold(&thread());
    let three = &folds[2];
    assert_eq!(
        three.signature_line.as_deref(),
        Some("Jana Albrecht · Projektleitung Digitales · Hafenkontor Logistik GmbH")
    );
    let short = crate::body::text_from_html(three.without_signature.as_deref().expect("short"));
    assert!(short.contains("ohne öffentlichen Eintrag"), "{short}");
    assert!(short.contains("Viele Grüße"), "the closing stays: {short}");
    assert!(
        short.contains("Jana Albrecht"),
        "the name under the closing stays: {short}"
    );
    assert!(
        !short.contains("Am Speicher"),
        "the signature is gone: {short}"
    );
    assert!(
        !short.contains("Mein Vorschlag"),
        "and so is the quoted history: {short}"
    );
}

/// A sender's first signature in the thread stays whole.
#[test]
fn the_first_signature_stays() {
    assert_eq!(fold(&thread())[0].without_signature, None);
}

/// Counter-check: the same signature from someone else (a colleague with the
/// company template) is no repetition by THIS sender.
#[test]
fn an_identical_signature_of_another_sender_stays() {
    let mut messages = thread();
    let one = outlook(FIRST, SIG_JANA, "");
    messages[0] = html("1", "kollegin@hafenkontor.example", "Domains", &one);
    // The quoted history of 3 still quotes message 1 — it is still there, after all.
    assert_eq!(fold(&messages)[2].without_signature, None);
}

/// The signature of a Thunderbird user with "-- " goes together with the delimiter; the
/// closing above it stays.
#[test]
fn the_signature_with_delimiter_goes_with_its_delimiter() {
    let mail = |own: &str| {
        format!(
            "<html><body>{own}<p>Viele Grüße</p><div class=\"moz-signature\">-- <br>Test Benutzer · Beispiel-Agentur<br>Tel. 0511 555 0100</div></body></html>"
        )
    };
    let folds = fold(&[
        html(
            "1",
            ME,
            "A",
            &mail("<p>Hier die Adressen für das Testsystem.</p>"),
        ),
        html(
            "2",
            ME,
            "Re: A",
            &mail("<p>Die Umstellung wäre am Freitag ab 18 Uhr möglich.</p>"),
        ),
    ]);
    let two = &folds[1];
    assert_eq!(
        two.signature_line.as_deref(),
        Some("Test Benutzer · Beispiel-Agentur · Tel. 0511 555 0100")
    );
    let short = crate::body::text_from_html(two.without_signature.as_deref().expect("short"));
    assert!(
        short.contains("Viele Grüße") && short.contains("Freitag"),
        "{short}"
    );
    assert!(!short.contains("0511") && !short.contains("--"), "{short}");
}

/// Counter-check: if the quoted history stays (not confirmed), the signature is
/// not the end of the message — then it is not shortened either, otherwise
/// the quoted history would go with it.
#[test]
fn without_a_folded_quote_the_signature_before_it_is_not_trimmed() {
    let mut messages = thread();
    messages.remove(1); // my reply is missing — Jana's quoted history is not confirmed
    let folds = fold(&messages);
    assert_eq!(folds[1].without_quote, None);
    assert_eq!(folds[1].without_signature, None);
}

#[test]
fn a_text_signature_is_shortened_too() {
    let mail = |sentence: &str| {
        format!(
            "{sentence}\n\nGruß\nTobias Wendt\nIT-Betrieb · Hafenkontor Logistik GmbH\nTel. 0421 555 0177\n"
        )
    };
    let folds = fold(&[
        text("1", TOBIAS, "DNS", &mail("Die Zone liegt bei uns.")),
        text("2", TOBIAS, "Re: DNS", &mail("Der Eintrag ist gesetzt.")),
    ]);
    assert_eq!(
        folds[1].without_signature.as_deref(),
        Some("Der Eintrag ist gesetzt.\n\nGruß\nTobias Wendt")
    );
}

/// The signature is in a table with a separator line. With its text the
/// frame goes too — otherwise a coloured line stays under the name.
#[test]
fn the_shortened_signature_leaves_no_empty_frame() {
    let mail = |sentence: &str| {
        format!(
            "<html><body><style>p {{ margin: 0 }}</style><p>{sentence}</p><p>Viele Grüße<br>Jana</p>\
<div><table style=\"border-top:2px solid #2a7a6a\"><tr><td>&nbsp;</td><td><b>Jana Albrecht</b><br>\
Projektleitung · Hafenkontor Logistik GmbH<br>Tel. 0421 555 0192</td></tr></table></div></body></html>"
        )
    };
    let folds = fold(&[
        html("1", JANA, "A", &mail("Die Druckdaten liegen bereit.")),
        html("2", JANA, "Re: A", &mail("Seite 14 ist neu.")),
    ]);
    let short = folds[1].without_signature.as_deref().expect("short");
    assert!(
        !short.contains("<table") && !short.contains("border-top") && !short.contains("<div"),
        "{short}"
    );
    assert!(
        short.contains("Seite 14") && short.contains("<br>Jana</p>") && short.contains("margin: 0"),
        "{short}"
    );
}

/// Counter-check: if the frame still holds something that does not belong to the
/// confirmed text (here an image), the frame stays with it.
#[test]
fn a_frame_with_an_image_stays() {
    let mail = |sentence: &str, image: &str| {
        format!(
            "<html><body><p>{sentence}</p><p>Viele Grüße<br>Jana</p>\
<table style=\"border-top:2px solid #2a7a6a\"><tr><td><img src=\"cid:{image}\"></td><td>Jana Albrecht<br>\
Projektleitung · Hafenkontor Logistik GmbH<br>Tel. 0421 555 0192</td></tr></table></body></html>"
        )
    };
    let folds = fold(&[
        html(
            "1",
            JANA,
            "A",
            &mail("Die Druckdaten liegen bereit.", "logo"),
        ),
        html("2", JANA, "Re: A", &mail("Seite 14 ist neu.", "lageplan")),
    ]);
    let short = folds[1].without_signature.as_deref().expect("short");
    assert!(
        short.contains("cid:lageplan") && short.contains("border-top"),
        "{short}"
    );
    assert!(!short.contains("0421"), "{short}");
}

fn text_mail(sentence: &str, name: &str, quote: &str) -> String {
    format!(
        "{sentence}\n\nViele Grüße\n-- \n{name}\nHafenkontor Logistik GmbH\nTel. 0421 555 0192\n{quote}"
    )
}

/// Below the signature there is a blank line and the quote, which the earlier
/// mail does not have: blank lines must not end the comparison.
#[test]
fn the_text_signature_before_the_quote_goes_with_its_delimiter() {
    let first = text_mail(
        "Die Werkbank ist fertig geölt und kann abgeholt werden.",
        "Jana Albrecht",
        "",
    );
    let quoted: String = first.lines().map(|row| format!("> {row}\n")).collect();
    let folds = fold(&[
        text("1", JANA, "Werkbank", &first),
        text(
            "2",
            JANA,
            "Re: Werkbank",
            &text_mail(
                "Samstag um zehn passt.",
                "Jana Albrecht",
                &format!("\nAm 18.12.2026 um 09:12 schrieb Jana Albrecht:\n{quoted}"),
            ),
        ),
    ]);
    assert_eq!(
        folds[0].without_signature, None,
        "the first one stays whole"
    );
    let two = &folds[1];
    assert_eq!(two.quoted_count, 1);
    assert!(
        two.without_quote
            .as_deref()
            .is_some_and(|text| text.ends_with("Tel. 0421 555 0192")),
        "{two:?}"
    );
    assert_eq!(
        two.without_signature.as_deref(),
        Some("Samstag um zehn passt.\n\nViele Grüße")
    );
    assert_eq!(
        two.signature_line.as_deref(),
        Some("Jana Albrecht · Hafenkontor Logistik GmbH · Tel. 0421 555 0192")
    );
}

/// Counter-check: what is below "-- " is no free pass. A signature that
/// the sender has not shown before stays.
#[test]
fn a_new_text_signature_stays_even_with_delimiter() {
    let folds = fold(&[
        text(
            "1",
            JANA,
            "Werkbank",
            "Die Werkbank ist fertig.\n\nViele Grüße\nJana\n",
        ),
        text(
            "2",
            JANA,
            "Re: Werkbank",
            &text_mail("Samstag um zehn passt.", "Jana Albrecht", ""),
        ),
    ]);
    assert_eq!(folds[1].without_signature, None);
}

// --- Own words and quoted ones, for the assistant ---------------------------

#[test]
fn split_takes_forwards_and_plain_quotes_apart() {
    let gmail = html(
        "1",
        JANA,
        "Fwd: Rechnung",
        "<div>Bitte bezahlen.</div><div>---------- Forwarded message ---------<br>Von: Shop</div><div>Rechnung 7</div>",
    );
    let (own, quoted) = split_quoted(&gmail).expect("a forward with a note");
    assert_eq!(own, "Bitte bezahlen.");
    assert!(quoted.starts_with("---------- Forwarded message"));
    assert!(quoted.ends_with("Rechnung 7"));

    let plain = text(
        "2",
        JANA,
        "Re: Termin",
        "Passt mir.\n\nAm 14.12.2026 schrieb Tobias:\n> Geht Dienstag?\n",
    );
    assert_eq!(
        split_quoted(&plain),
        Some((
            "Passt mir.".into(),
            "Am 14.12.2026 schrieb Tobias:\n> Geht Dienstag?".into()
        ))
    );
}

/// Where it is not certain who wrote what, everything stays one text.
#[test]
fn split_leaves_alone_what_is_not_clear() {
    let between = text(
        "1",
        JANA,
        "Re: Termin",
        "Hallo,\n> Geht Dienstag?\nJa.\n> Und wo?\nBei uns.",
    );
    assert_eq!(split_quoted(&between), None);
    let without_note = text(
        "2",
        JANA,
        "Fwd: Rechnung",
        "---------- Forwarded message ---------\nVon: Shop\nRechnung 7",
    );
    assert_eq!(split_quoted(&without_note), None);
    assert_eq!(split_quoted(&text("3", JANA, "Termin", "Nur Text.")), None);
}
