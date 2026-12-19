//! Erfundene Gespräche. Jede Regel, die etwas ausblendet, hat eine
//! Gegenprobe, die zeigt, dass sie bei Einmaligem NICHT greift.

use super::*;
use crate::ansicht::{Adresse, Koerper, NachrichtAnsicht};

const JANA: &str = "j.albrecht@hafenkontor.example";
const TOBIAS: &str = "t.wendt@hafenkontor.example";
const ICH: &str = "ich@beispiel.example";

const SIG_JANA: &str = "<p class=MsoNormal><b>Jana Albrecht</b><br>Projektleitung Digitales</p>\
<p class=MsoNormal>Hafenkontor Logistik GmbH<br>Am Speicher 4 · 28217 Bremen<br>Tel. 0421 555 0192</p>\
<p class=MsoNormal><img src=\"cid:logo001@hafenkontor\" alt=\"\"></p>\
<p class=MsoNormal style=\"font-size:8pt\">Geschäftsführung: Henrik Lassen · Amtsgericht Bremen HRB 99999</p>";

fn html(id: &str, von: &str, betreff: &str, html: &str) -> NachrichtAnsicht {
    NachrichtAnsicht {
        id: id.into(),
        thread_id: "t".into(),
        betreff: betreff.into(),
        von: Adresse {
            name: None,
            adresse: von.into(),
        },
        an: Vec::new(),
        kopie: Vec::new(),
        blindkopie: Vec::new(),
        gesendet_am: 0,
        ungelesen: false,
        koerper: Koerper::Html {
            dokument: crate::dokument::aus_html(html),
            text_ersatz: crate::koerper::text_aus_html(html),
            html: html.into(),
        },
        anhaenge: Vec::new(),
        von_mir: false,
        antwort_auf: None,
        faltung: None,
    }
}

fn text(id: &str, von: &str, betreff: &str, inhalt: &str) -> NachrichtAnsicht {
    NachrichtAnsicht {
        koerper: Koerper::Text {
            inhalt: inhalt.into(),
        },
        ..html(id, von, betreff, "")
    }
}

fn outlook(eigenes: &str, signatur: &str, zitat: &str) -> String {
    format!(
        "<html><body><div class=WordSection1>{eigenes}{signatur}<p class=MsoNormal>&nbsp;</p>{zitat}</div></body></html>"
    )
}

fn outlook_kopf(von: &str, betreff: &str) -> String {
    format!(
        "<div style=\"border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0cm 0cm 0cm\">\
<p class=MsoNormal><b>Von:</b> {von}<br><b>Gesendet:</b> Montag, 14. Dezember 2026 09:12<br>\
<b>An:</b> Benutzer, Ich<br><b>Betreff:</b> {betreff}</p></div>"
    )
}

/// Der innere Teil eines `<body>` — so steht eine zitierte Mail im Zitat.
fn innen(ganz: &str) -> &str {
    let anfang = ganz.find("<body>").map(|stelle| stelle + 6).unwrap_or(0);
    let ende = ganz.rfind("</body>").unwrap_or(ganz.len());
    &ganz[anfang..ende]
}

const ERSTE: &str = "<p class=MsoNormal>Guten Morgen, wir müssen festlegen, unter welchen Domains \
Test- und Live-System des Kundenportals laufen sollen. Haben Sie einen Vorschlag?</p>\
<p class=MsoNormal>Viele Grüße<br>Jana Albrecht</p>";
const ANTWORT_ICH: &str = "<p>Mein Vorschlag: test.hafenkontor.de für das Testsystem und \
portal.hafenkontor.de für das Live-System. Beide bekommen ein eigenes Zertifikat.</p><p>Viele Grüße</p>";
const DRITTE: &str = "<p class=MsoNormal>Danke für den Vorschlag. Wir nehmen portal.hafenkontor.de, \
das Testsystem bitte ohne öffentlichen Eintrag in Suchmaschinen.</p>\
<p class=MsoNormal>Viele Grüße<br>Jana Albrecht</p>";

/// Drei Nachrichten: Jana fragt, ich antworte (Thunderbird-Zitat), Jana
/// antwortet mit Outlook-Zitat meiner Antwort samt ihrer Frage.
fn gespraech() -> Vec<NachrichtAnsicht> {
    let eins = outlook(ERSTE, SIG_JANA, "");
    let zwei = format!(
        "<html><body>{ANTWORT_ICH}<div class=\"moz-cite-prefix\">Am 14.12.2026 um 09:12 schrieb Jana Albrecht:<br></div>\
<blockquote type=\"cite\">{}</blockquote></body></html>",
        innen(&eins)
    );
    let drei = outlook(
        DRITTE,
        SIG_JANA,
        &format!("{}{}", outlook_kopf("Ich", "Re: Domains"), innen(&zwei)),
    );
    vec![
        html("1", JANA, "Domains", &eins),
        html("2", ICH, "Re: Domains", &zwei),
        html("3", JANA, "AW: Re: Domains", &drei),
    ]
}

fn fassung(faltung: &Faltung) -> String {
    let html = faltung.ohne_verlauf.as_deref().expect("eingeklappt");
    crate::koerper::text_aus_html(html)
}

#[test]
fn der_belegte_outlook_verlauf_wird_eingeklappt() {
    let faltungen = falten(&gespraech());
    let drei = &faltungen[2];
    let rest = fassung(drei);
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
        drei.zitierte, 2,
        "zitiert sind meine Antwort und Janas Frage"
    );
}

#[test]
fn der_thunderbird_verlauf_faellt_samt_einleitung() {
    let faltungen = falten(&gespraech());
    let rest = fassung(&faltungen[1]);
    assert!(rest.contains("Mein Vorschlag"));
    assert!(
        !rest.contains("schrieb"),
        "die Einleitung gehört zum Verlauf: {rest}"
    );
    assert!(!rest.contains("Guten Morgen"));
    assert_eq!(faltungen[1].zitierte, 1);
}

#[test]
fn die_erste_nachricht_hat_nichts_zu_falten() {
    assert_eq!(falten(&gespraech())[0], Faltung::default());
}

/// Gegenprobe: Der zitierte Verlauf enthält einen Absatz, den es im
/// Gespräch sonst nicht gibt — dann bleibt alles stehen.
#[test]
fn ein_unbelegter_absatz_im_verlauf_verhindert_das_einklappen() {
    let mut nachrichten = gespraech();
    let eins = outlook(ERSTE, SIG_JANA, "");
    let mit_fremdem = outlook(
        DRITTE,
        SIG_JANA,
        &format!(
            "{}<p>Nur hier steht, dass der Vertrag am 31. Januar ausläuft und niemand verlängert hat.</p>{}",
            outlook_kopf("Ich", "Re: Domains"),
            innen(&eins)
        ),
    );
    nachrichten[2] = html("3", JANA, "AW: Re: Domains", &mit_fremdem);
    assert_eq!(falten(&nachrichten)[2].ohne_verlauf, None);
}

/// Gegenprobe: Fehlt die zitierte Nachricht im Gespräch (sie liegt in
/// einem anderen Ordner, oder es gab sie nie hier), bleibt der Verlauf.
#[test]
fn ohne_das_original_im_gespraech_bleibt_der_gmail_verlauf() {
    let antwort = "<html><body><div dir=\"ltr\">Passt für mich, bitte so freigeben.<br>Clara</div>\
<div class=\"gmail_quote\"><div class=\"gmail_attr\">Am Mo., 14. Dez. 2026 um 18:06 Uhr schrieb Ines Vogt:</div>\
<blockquote class=\"gmail_quote\">Hallo Clara, anbei der zweite Entwurf mit den geänderten Farben. \
Die Schrift ist jetzt eine Stufe größer.</blockquote></div></body></html>";
    let faltungen = falten(&[html("1", "clara@mail.example", "Re: Entwurf", antwort)]);
    assert_eq!(faltungen[0].ohne_verlauf, None);
}

#[test]
fn der_gmail_verlauf_faellt_wenn_das_original_dasteht() {
    let original = "<html><body><div>Hallo Clara, anbei der zweite Entwurf mit den geänderten Farben. \
Die Schrift ist jetzt eine Stufe größer.</div></body></html>";
    let antwort = "<html><body><div dir=\"ltr\">Passt für mich, bitte so freigeben.<br>Clara</div>\
<div class=\"gmail_quote\"><div class=\"gmail_attr\">Am Mo., 14. Dez. 2026 um 18:06 Uhr schrieb Ines Vogt:</div>\
<blockquote class=\"gmail_quote\">Hallo Clara, anbei der zweite Entwurf mit den geänderten Farben. \
Die Schrift ist jetzt eine Stufe größer.</blockquote></div></body></html>";
    let faltungen = falten(&[
        html("1", "ines@beispiel.example", "Entwurf", original),
        html("2", "clara@mail.example", "Re: Entwurf", antwort),
    ]);
    let rest = fassung(&faltungen[1]);
    assert!(rest.contains("Passt für mich"));
    assert!(!rest.contains("zweite Entwurf"), "{rest}");
}

/// Wer zwischen den Zeilen antwortet, hat nach dem ersten Zitat noch
/// eigenen Text: nichts abschneiden.
#[test]
fn antworten_zwischen_den_zeilen_bleiben_ganz() {
    let frage = text(
        "1",
        "m.lehmann@druckerei.example",
        "Druckdaten",
        "Zwei Fragen:\n1) Beschnitt 3 mm?\n2) Papier 170 g matt?\n",
    );
    let antwort = text(
        "2",
        ICH,
        "Re: Druckdaten",
        "Hallo Frau Lehmann,\n\n> 1) Beschnitt 3 mm?\nJa, 3 mm rundum.\n\n> 2) Papier 170 g matt?\nLieber 200 g.\n",
    );
    assert_eq!(falten(&[frage, antwort])[1].ohne_verlauf, None);
}

#[test]
fn ein_text_zitat_am_ende_faellt_mit_seiner_einleitung() {
    let frage = text(
        "1",
        JANA,
        "Frage",
        "Brauchen Sie für das Zertifikat etwas von uns?\n",
    );
    let antwort = text(
        "2",
        ICH,
        "Re: Frage",
        "Nein, das stellen wir selbst aus.\n\nAm 17.12.2026 um 13:15 schrieb Jana Albrecht:\n> Brauchen Sie für das Zertifikat etwas von uns?\n",
    );
    let faltung = &falten(&[frage, antwort])[1];
    assert_eq!(
        faltung.ohne_verlauf.as_deref(),
        Some("Nein, das stellen wir selbst aus.")
    );
}

/// Bei einer Weiterleitung ist das Zitat der Inhalt.
#[test]
fn eine_weiterleitung_bleibt_ganz() {
    let mut nachrichten = gespraech();
    let drei = nachrichten.pop().expect("drei");
    let html_drei = match &drei.koerper {
        Koerper::Html { html, .. } => html.clone(),
        Koerper::Text { .. } => unreachable!(),
    };
    nachrichten.push(html("3", JANA, "WG: Domains", &html_drei));
    assert_eq!(falten(&nachrichten)[2].ohne_verlauf, None);
}

/// Steht über dem Verlauf nichts als Leere, bleibt alles stehen — eine
/// leere Nachricht wäre schlimmer als eine lange.
#[test]
fn ohne_eigenen_text_bleibt_der_verlauf() {
    let mut nachrichten = gespraech();
    let eins = outlook(ERSTE, SIG_JANA, "");
    let leer = format!(
        "<html><body><p>&nbsp;</p>{}{}</body></html>",
        outlook_kopf("Jana Albrecht", "Domains"),
        innen(&eins)
    );
    nachrichten.push(html("4", TOBIAS, "AW: Domains", &leer));
    assert_eq!(falten(&nachrichten)[3].ohne_verlauf, None);
}

#[test]
fn die_wiederholte_signatur_wird_eine_zeile() {
    let faltungen = falten(&gespraech());
    let drei = &faltungen[2];
    assert_eq!(
        drei.signatur_zeile.as_deref(),
        Some("Jana Albrecht · Projektleitung Digitales · Hafenkontor Logistik GmbH")
    );
    let kurz = crate::koerper::text_aus_html(drei.ohne_signatur.as_deref().expect("kurz"));
    assert!(kurz.contains("ohne öffentlichen Eintrag"), "{kurz}");
    assert!(kurz.contains("Viele Grüße"), "der Gruss bleibt: {kurz}");
    assert!(
        kurz.contains("Jana Albrecht"),
        "der Name unter dem Gruss bleibt: {kurz}"
    );
    assert!(
        !kurz.contains("Am Speicher"),
        "die Signatur ist weg: {kurz}"
    );
    assert!(
        !kurz.contains("Mein Vorschlag"),
        "und der Verlauf auch: {kurz}"
    );
}

/// Die erste Signatur eines Absenders im Gespräch bleibt ganz.
#[test]
fn die_erste_signatur_bleibt() {
    assert_eq!(falten(&gespraech())[0].ohne_signatur, None);
}

/// Gegenprobe: Dieselbe Signatur von jemand anderem (eine Kollegin mit
/// Firmenvorlage) ist keine Wiederholung DIESES Absenders.
#[test]
fn eine_gleiche_signatur_eines_anderen_absenders_bleibt() {
    let mut nachrichten = gespraech();
    let eins = outlook(ERSTE, SIG_JANA, "");
    nachrichten[0] = html("1", "kollegin@hafenkontor.example", "Domains", &eins);
    // Der Verlauf von 3 zitiert weiter Nachricht 1 — die steht ja noch da.
    assert_eq!(falten(&nachrichten)[2].ohne_signatur, None);
}

/// Die Signatur eines Thunderbird-Nutzers mit „-- “ fällt samt Trenner; der
/// Gruss darüber bleibt.
#[test]
fn die_signatur_mit_trenner_faellt_samt_trenner() {
    let mail = |eigenes: &str| {
        format!(
            "<html><body>{eigenes}<p>Viele Grüße</p><div class=\"moz-signature\">-- <br>Test Benutzer · Beispiel-Agentur<br>Tel. 0511 555 0100</div></body></html>"
        )
    };
    let faltungen = falten(&[
        html(
            "1",
            ICH,
            "A",
            &mail("<p>Hier die Adressen für das Testsystem.</p>"),
        ),
        html(
            "2",
            ICH,
            "Re: A",
            &mail("<p>Die Umstellung wäre am Freitag ab 18 Uhr möglich.</p>"),
        ),
    ]);
    let zwei = &faltungen[1];
    assert_eq!(
        zwei.signatur_zeile.as_deref(),
        Some("Test Benutzer · Beispiel-Agentur · Tel. 0511 555 0100")
    );
    let kurz = crate::koerper::text_aus_html(zwei.ohne_signatur.as_deref().expect("kurz"));
    assert!(
        kurz.contains("Viele Grüße") && kurz.contains("Freitag"),
        "{kurz}"
    );
    assert!(!kurz.contains("0511") && !kurz.contains("--"), "{kurz}");
}

/// Gegenprobe: Bleibt der Verlauf stehen (nicht belegt), ist die Signatur
/// nicht das Ende der Nachricht — dann wird auch sie nicht gekürzt, sonst
/// fiele der Verlauf mit.
#[test]
fn ohne_eingeklappten_verlauf_wird_die_signatur_davor_nicht_gekuerzt() {
    let mut nachrichten = gespraech();
    nachrichten.remove(1); // meine Antwort fehlt — Janas Verlauf ist nicht belegt
    let faltungen = falten(&nachrichten);
    assert_eq!(faltungen[1].ohne_verlauf, None);
    assert_eq!(faltungen[1].ohne_signatur, None);
}

#[test]
fn eine_textsignatur_wird_ebenso_gekuerzt() {
    let mail = |satz: &str| {
        format!(
            "{satz}\n\nGruß\nTobias Wendt\nIT-Betrieb · Hafenkontor Logistik GmbH\nTel. 0421 555 0177\n"
        )
    };
    let faltungen = falten(&[
        text("1", TOBIAS, "DNS", &mail("Die Zone liegt bei uns.")),
        text("2", TOBIAS, "Re: DNS", &mail("Der Eintrag ist gesetzt.")),
    ]);
    assert_eq!(
        faltungen[1].ohne_signatur.as_deref(),
        Some("Der Eintrag ist gesetzt.\n\nGruß\nTobias Wendt")
    );
}

/// Die Signatur steht in einer Tabelle mit Trennlinie. Mit ihrem Text geht
/// auch der Rahmen — sonst bleibt ein farbiger Strich unter dem Namen.
#[test]
fn die_gekuerzte_signatur_hinterlaesst_keinen_leeren_rahmen() {
    let mail = |satz: &str| {
        format!(
            "<html><body><style>p {{ margin: 0 }}</style><p>{satz}</p><p>Viele Grüße<br>Jana</p>\
<div><table style=\"border-top:2px solid #2a7a6a\"><tr><td>&nbsp;</td><td><b>Jana Albrecht</b><br>\
Projektleitung · Hafenkontor Logistik GmbH<br>Tel. 0421 555 0192</td></tr></table></div></body></html>"
        )
    };
    let faltungen = falten(&[
        html("1", JANA, "A", &mail("Die Druckdaten liegen bereit.")),
        html("2", JANA, "Re: A", &mail("Seite 14 ist neu.")),
    ]);
    let kurz = faltungen[1].ohne_signatur.as_deref().expect("kurz");
    assert!(
        !kurz.contains("<table") && !kurz.contains("border-top") && !kurz.contains("<div"),
        "{kurz}"
    );
    assert!(
        kurz.contains("Seite 14") && kurz.contains("<br>Jana</p>") && kurz.contains("margin: 0"),
        "{kurz}"
    );
}

/// Gegenprobe: Steht im Rahmen noch etwas, das nicht zum belegten Text
/// gehört (hier ein Bild), bleibt er mit ihm stehen.
#[test]
fn ein_rahmen_mit_bild_bleibt_stehen() {
    let mail = |satz: &str, bild: &str| {
        format!(
            "<html><body><p>{satz}</p><p>Viele Grüße<br>Jana</p>\
<table style=\"border-top:2px solid #2a7a6a\"><tr><td><img src=\"cid:{bild}\"></td><td>Jana Albrecht<br>\
Projektleitung · Hafenkontor Logistik GmbH<br>Tel. 0421 555 0192</td></tr></table></body></html>"
        )
    };
    let faltungen = falten(&[
        html(
            "1",
            JANA,
            "A",
            &mail("Die Druckdaten liegen bereit.", "logo"),
        ),
        html("2", JANA, "Re: A", &mail("Seite 14 ist neu.", "lageplan")),
    ]);
    let kurz = faltungen[1].ohne_signatur.as_deref().expect("kurz");
    assert!(
        kurz.contains("cid:lageplan") && kurz.contains("border-top"),
        "{kurz}"
    );
    assert!(!kurz.contains("0421"), "{kurz}");
}

fn textmail(satz: &str, name: &str, zitat: &str) -> String {
    format!(
        "{satz}\n\nViele Grüße\n-- \n{name}\nHafenkontor Logistik GmbH\nTel. 0421 555 0192\n{zitat}"
    )
}

/// Unter der Signatur steht eine Leerzeile und das Zitat, in der früheren
/// Mail nicht: Leerzeilen dürfen den Vergleich nicht beenden.
#[test]
fn die_textsignatur_vor_dem_zitat_faellt_samt_trenner() {
    let erste = textmail(
        "Die Werkbank ist fertig geölt und kann abgeholt werden.",
        "Jana Albrecht",
        "",
    );
    let zitiert: String = erste.lines().map(|zeile| format!("> {zeile}\n")).collect();
    let faltungen = falten(&[
        text("1", JANA, "Werkbank", &erste),
        text(
            "2",
            JANA,
            "Re: Werkbank",
            &textmail(
                "Samstag um zehn passt.",
                "Jana Albrecht",
                &format!("\nAm 18.12.2026 um 09:12 schrieb Jana Albrecht:\n{zitiert}"),
            ),
        ),
    ]);
    assert_eq!(faltungen[0].ohne_signatur, None, "die erste bleibt ganz");
    let zwei = &faltungen[1];
    assert_eq!(zwei.zitierte, 1);
    assert!(
        zwei.ohne_verlauf
            .as_deref()
            .is_some_and(|text| text.ends_with("Tel. 0421 555 0192")),
        "{zwei:?}"
    );
    assert_eq!(
        zwei.ohne_signatur.as_deref(),
        Some("Samstag um zehn passt.\n\nViele Grüße")
    );
    assert_eq!(
        zwei.signatur_zeile.as_deref(),
        Some("Jana Albrecht · Hafenkontor Logistik GmbH · Tel. 0421 555 0192")
    );
}

/// Gegenprobe: Was unter „-- “ steht, ist kein Freibrief. Eine Signatur, die
/// der Absender noch nicht gezeigt hat, bleibt.
#[test]
fn eine_neue_textsignatur_bleibt_auch_mit_trenner() {
    let faltungen = falten(&[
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
            &textmail("Samstag um zehn passt.", "Jana Albrecht", ""),
        ),
    ]);
    assert_eq!(faltungen[1].ohne_signatur, None);
}
