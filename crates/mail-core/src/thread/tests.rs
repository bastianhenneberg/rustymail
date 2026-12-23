//! Erfundene Gespräche. Jede Regel, die etwas ausblendet, hat eine
//! Gegenprobe, die zeigt, dass sie bei Einmaligem NICHT greift.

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

/// Der innere Teil eines `<body>` — so steht eine zitierte Mail im Zitat.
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
const REPLY_ME: &str = "<p>Mein Vorschlag: test.hafenkontor.de für das Testsystem und \
portal.hafenkontor.de für das Live-System. Beide bekommen ein eigenes Zertifikat.</p><p>Viele Grüße</p>";
const THIRD: &str = "<p class=MsoNormal>Danke für den Vorschlag. Wir nehmen portal.hafenkontor.de, \
das Testsystem bitte ohne öffentlichen Eintrag in Suchmaschinen.</p>\
<p class=MsoNormal>Viele Grüße<br>Jana Albrecht</p>";

/// Drei Nachrichten: Jana fragt, ich antworte (Thunderbird-Zitat), Jana
/// antwortet mit Outlook-Zitat meiner Antwort samt ihrer Frage.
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
    let html = quote_fold.without_quote.as_deref().expect("eingeklappt");
    crate::body::text_from_html(html)
}

#[test]
fn the_confirmed_outlook_history_is_folded() {
    let folds = fold(&thread());
    let three = &folds[2];
    let rest = revision(three);
    assert!(
        rest.contains("ohne öffentlichen Eintrag"),
        "eigener Text bleibt: {rest}"
    );
    assert!(
        rest.contains("Hafenkontor Logistik GmbH"),
        "die Signatur bleibt in ohne_verlauf"
    );
    assert!(
        !rest.contains("Mein Vorschlag"),
        "meine zitierte Antwort ist weg: {rest}"
    );
    assert!(!rest.contains("Von:"), "der Outlook-Kopf ist weg: {rest}");
    assert_eq!(
        three.quoted_count, 2,
        "zitiert sind meine Antwort und Janas Frage"
    );
}

#[test]
fn the_thunderbird_history_goes_with_its_attribution() {
    let folds = fold(&thread());
    let rest = revision(&folds[1]);
    assert!(rest.contains("Mein Vorschlag"));
    assert!(
        !rest.contains("schrieb"),
        "die Einleitung gehört zum Verlauf: {rest}"
    );
    assert!(!rest.contains("Guten Morgen"));
    assert_eq!(folds[1].quoted_count, 1);
}

#[test]
fn the_first_message_has_nothing_to_fold() {
    assert_eq!(fold(&thread())[0], QuoteFold::default());
}

/// Gegenprobe: Der zitierte Verlauf enthält einen Absatz, den es im
/// Gespräch sonst nicht gibt — dann bleibt alles stehen.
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

/// Gegenprobe: Fehlt die zitierte Nachricht im Gespräch (sie liegt in
/// einem anderen Ordner, oder es gab sie nie hier), bleibt der Verlauf.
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

/// Wer zwischen den Zeilen antwortet, hat nach dem ersten Zitat noch
/// eigenen Text: nichts abschneiden.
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

/// Bei einer Weiterleitung ist das Zitat der Inhalt.
#[test]
fn a_forward_stays_whole() {
    let mut messages = thread();
    let three = messages.pop().expect("drei");
    let html_three = match &three.body {
        Body::Html { html, .. } => html.clone(),
        Body::Text { .. } => unreachable!(),
    };
    messages.push(html("3", JANA, "WG: Domains", &html_three));
    assert_eq!(fold(&messages)[2].without_quote, None);
}

/// Steht über dem Verlauf nichts als Leere, bleibt alles stehen — eine
/// leere Nachricht wäre schlimmer als eine lange.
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
    let short = crate::body::text_from_html(three.without_signature.as_deref().expect("kurz"));
    assert!(short.contains("ohne öffentlichen Eintrag"), "{short}");
    assert!(short.contains("Viele Grüße"), "der Gruss bleibt: {short}");
    assert!(
        short.contains("Jana Albrecht"),
        "der Name unter dem Gruss bleibt: {short}"
    );
    assert!(
        !short.contains("Am Speicher"),
        "die Signatur ist weg: {short}"
    );
    assert!(
        !short.contains("Mein Vorschlag"),
        "und der Verlauf auch: {short}"
    );
}

/// Die erste Signatur eines Absenders im Gespräch bleibt ganz.
#[test]
fn the_first_signature_stays() {
    assert_eq!(fold(&thread())[0].without_signature, None);
}

/// Gegenprobe: Dieselbe Signatur von jemand anderem (eine Kollegin mit
/// Firmenvorlage) ist keine Wiederholung DIESES Absenders.
#[test]
fn an_identical_signature_of_another_sender_stays() {
    let mut messages = thread();
    let one = outlook(FIRST, SIG_JANA, "");
    messages[0] = html("1", "kollegin@hafenkontor.example", "Domains", &one);
    // Der Verlauf von 3 zitiert weiter Nachricht 1 — die steht ja noch da.
    assert_eq!(fold(&messages)[2].without_signature, None);
}

/// Die Signatur eines Thunderbird-Nutzers mit „-- “ fällt samt Trenner; der
/// Gruss darüber bleibt.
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
    let short = crate::body::text_from_html(two.without_signature.as_deref().expect("kurz"));
    assert!(
        short.contains("Viele Grüße") && short.contains("Freitag"),
        "{short}"
    );
    assert!(!short.contains("0511") && !short.contains("--"), "{short}");
}

/// Gegenprobe: Bleibt der Verlauf stehen (nicht belegt), ist die Signatur
/// nicht das Ende der Nachricht — dann wird auch sie nicht gekürzt, sonst
/// fiele der Verlauf mit.
#[test]
fn without_a_folded_quote_the_signature_before_it_is_not_trimmed() {
    let mut messages = thread();
    messages.remove(1); // meine Antwort fehlt — Janas Verlauf ist nicht belegt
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

/// Die Signatur steht in einer Tabelle mit Trennlinie. Mit ihrem Text geht
/// auch der Rahmen — sonst bleibt ein farbiger Strich unter dem Namen.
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
    let short = folds[1].without_signature.as_deref().expect("kurz");
    assert!(
        !short.contains("<table") && !short.contains("border-top") && !short.contains("<div"),
        "{short}"
    );
    assert!(
        short.contains("Seite 14") && short.contains("<br>Jana</p>") && short.contains("margin: 0"),
        "{short}"
    );
}

/// Gegenprobe: Steht im Rahmen noch etwas, das nicht zum belegten Text
/// gehört (hier ein Bild), bleibt er mit ihm stehen.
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
    let short = folds[1].without_signature.as_deref().expect("kurz");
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

/// Unter der Signatur steht eine Leerzeile und das Zitat, in der früheren
/// Mail nicht: Leerzeilen dürfen den Vergleich nicht beenden.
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
    assert_eq!(folds[0].without_signature, None, "die erste bleibt ganz");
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

/// Gegenprobe: Was unter „-- “ steht, ist kein Freibrief. Eine Signatur, die
/// der Absender noch nicht gezeigt hat, bleibt.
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
