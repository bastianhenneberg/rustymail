use super::*;

fn lauf(text: &str) -> Lauf {
    Lauf::text(text)
}

fn fett(text: &str) -> Lauf {
    Lauf {
        fett: true,
        ..Lauf::text(text)
    }
}

fn block(art: Blockart, laeufe: Vec<Lauf>) -> Schreibblock {
    Schreibblock {
        art,
        zitat: 0,
        groesse: Schriftgroesse::Normal,
        ausrichtung: Ausrichtung::Links,
        laeufe,
    }
}

/// Ein Dokument mit allem, was der Editor kann.
fn alles() -> Schreibdokument {
    let mut zitiert = Schreibblock::absatz(vec![lauf("Ursprünglicher Text")]);
    zitiert.zitat = 1;
    let mut tiefer = block(
        Blockart::Aufzaehlung { ebene: 0 },
        vec![lauf("Punkt im Zitat")],
    );
    tiefer.zitat = 2;
    let mut klein = Schreibblock::absatz(vec![lauf("Kleingedrucktes")]);
    klein.groesse = Schriftgroesse::Klein;
    let mut gross = block(
        Blockart::Ueberschrift { stufe: 2 },
        vec![lauf("Große Ansage")],
    );
    gross.groesse = Schriftgroesse::Gross;
    gross.ausrichtung = Ausrichtung::Mitte;
    Schreibdokument {
        bloecke: vec![
            block(
                Blockart::Ueberschrift { stufe: 1 },
                vec![lauf("Titel & <Sonderzeichen>")],
            ),
            Schreibblock::absatz(vec![
                lauf("Hallo "),
                fett("fett"),
                lauf(", "),
                Lauf {
                    kursiv: true,
                    unterstrichen: true,
                    ..lauf("kursiv unterstrichen")
                },
                lauf(" und "),
                Lauf {
                    durchgestrichen: true,
                    farbe: Some("#c0392b".into()),
                    ..lauf("rot durch")
                },
                lauf("."),
            ]),
            Schreibblock::leer(),
            Schreibblock::absatz(vec![lauf(
                "  zwei Leerzeichen  vorn, Umbruch\nzweite Zeile ",
            )]),
            block(Blockart::Aufzaehlung { ebene: 0 }, vec![lauf("eins")]),
            block(Blockart::Aufzaehlung { ebene: 1 }, vec![lauf("eins.a")]),
            block(Blockart::Aufzaehlung { ebene: 0 }, vec![lauf("zwei")]),
            block(Blockart::Nummeriert { ebene: 0 }, vec![lauf("erstens")]),
            block(Blockart::Nummeriert { ebene: 0 }, vec![lauf("zweitens")]),
            Schreibblock::absatz(vec![
                lauf("Siehe "),
                Lauf {
                    verweis: Some("https://peppermint.de/a?b=1&c=2".into()),
                    ..lauf("die Seite")
                },
                lauf(" und "),
                Lauf::bild(Inlinebild {
                    content_id: "bild.1@rustymail".into(),
                    breite: 120,
                    hoehe: 40,
                    alt: "Logo".into(),
                }),
            ]),
            zitiert,
            tiefer,
            klein,
            gross,
            block(
                Blockart::Bewahrt {
                    html: "<table><tbody><tr><td>Zelle</td></tr></tbody></table>".into(),
                },
                vec![],
            ),
            Schreibblock::absatz(vec![lauf("Ende")]),
        ],
    }
}

#[test]
fn rundlauf_dokument_html_dokument() {
    let dokument = alles();
    let html = als_html(&dokument);
    let zurueck = aus_html(&html);
    assert_eq!(zurueck, dokument, "\nHTML war:\n{html}");
    // Und ein zweites Mal: stabil.
    assert_eq!(als_html(&zurueck), html);
}

#[test]
fn html_ist_mailtauglich() {
    let html = als_html(&alles());
    for erwartet in [
        "<b>fett</b>",
        "<i><u>kursiv unterstrichen</u></i>",
        "<span style=\"color:#c0392b\"><s>rot durch</s></span>",
        "<a href=\"https://peppermint.de/a?b=1&amp;c=2\">die Seite</a>",
        "<img src=\"cid:bild.1@rustymail\" alt=\"Logo\" width=\"120\" height=\"40\"",
        "<blockquote type=\"cite\"",
        "<ul style=",
        "<ol style=",
        "Titel &amp; &lt;Sonderzeichen&gt;",
        "<div><br></div>",
        "style=\"font-size:12px\"",
        "<table>",
    ] {
        assert!(html.contains(erwartet), "fehlt {erwartet}:\n{html}");
    }
    // Keine Klassen und kein Stilblock: Gmail wirft beides weg.
    assert!(!html.contains("class="));
    assert!(!html.contains("<style"));
}

#[test]
fn verschachtelte_liste_steht_im_punkt() {
    let html = als_html_koerper(&alles());
    let eins = html.find("eins<").unwrap();
    let innen = html[eins..].find("<ul").unwrap() + eins;
    let schluss = html[eins..].find("</li>").unwrap() + eins;
    assert!(
        innen < schluss,
        "Die innere Liste gehört in den Punkt „eins“:\n{html}"
    );
}

#[test]
fn textfassung() {
    let text = alles().als_text();
    let erwartet = [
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
        "Siehe die Seite <https://peppermint.de/a?b=1&c=2> und [Logo]",
        "> Ursprünglicher Text",
        ">> - Punkt im Zitat",
        "Kleingedrucktes",
        "Große Ansage",
        "Zelle",
        "Ende",
    ]
    .join("\n");
    assert_eq!(text, erwartet);
}

#[test]
fn verweis_mit_sich_selbst_als_text_steht_einmal() {
    let dokument = Schreibdokument {
        bloecke: vec![Schreibblock::absatz(vec![Lauf {
            verweis: Some("https://a.de".into()),
            ..lauf("https://a.de")
        }])],
    };
    assert_eq!(dokument.als_text(), "https://a.de");
}

#[test]
fn einfuegen_bereinigt() {
    let eingefuegt = aus_html_einfuegen(
        r#"<p onclick="x()">Hallo <b>Welt</b></p><script>alert(1)</script>
           <img src="cid:x" onerror="stehlen()"><a href="javascript:boese()">Klick</a>
           <a href="data:text/html,boese">Daten</a><iframe src="https://fremd.de"></iframe>
           <img src="https://tracker.example/p.gif"><style>body{}</style>"#,
    );
    let html = als_html(&eingefuegt.dokument).to_lowercase();
    for weg in [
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
        assert!(!html.contains(weg), "{weg} ist noch da:\n{html}");
    }
    let text = eingefuegt.dokument.als_text();
    assert!(text.contains("Hallo Welt"), "{text}");
    assert!(
        text.contains("Klick"),
        "Der Text eines entfernten Verweises bleibt: {text}"
    );
    // Gegenprobe: Ein erlaubter Verweis bleibt.
    let gut = aus_html_einfuegen(r#"<a href="https://peppermint.de">gut</a>"#);
    assert!(als_html(&gut.dokument).contains("href=\"https://peppermint.de\""));
    assert!(
        eingefuegt
            .hinweise
            .iter()
            .any(|h| h.contains("fremden Servern"))
    );
}

#[test]
fn einfuegen_bettet_data_bilder_ein() {
    let png = crate::signatur::tests_png(4, 3);
    let b64 = base64(&png);
    let eingefuegt = aus_html_einfuegen(&format!(
        "<div>Vor <img src=\"data:image/png;base64,{b64}\" alt=\"Punkt\"> nach</div>"
    ));
    assert_eq!(eingefuegt.bilder.len(), 1);
    let bild = &eingefuegt.bilder[0];
    assert!(bild.content_id.starts_with(CID_BILD), "{}", bild.content_id);
    assert_eq!(bild.inhalt, png);
    let im_text = eingefuegt.dokument.bilder();
    assert_eq!(im_text.len(), 1);
    assert_eq!(im_text[0].content_id, bild.content_id);
}

#[test]
fn fremdes_html_wird_lesbar() {
    // So kommt es aus Outlook, Gmail und dem Browser.
    let dokument = aus_html(
        r##"<html><body><p class="MsoNormal">Erster Absatz</p><p class="MsoNormal">Zweiter</p>
        <div dir="ltr"><span style="font-weight:bold">fett per Stil</span> und
        <font color="#00f">blau</font></div>
        <ul><li><p>in p</p></li><li>zwei<ol><li>innen</li></ol></li></ul>
        <h4>tiefe Überschrift</h4><div><br></div><div>nach Leerzeile</div></body></html>"##,
    );
    let text = dokument.als_text();
    assert_eq!(
        text,
        "Erster Absatz\n\nZweiter\n\nfett per Stil und blau\n- in p\n- zwei\n  1. innen\ntiefe Überschrift\n\nnach Leerzeile"
    );
    let fett: Vec<_> = dokument.bloecke[4]
        .laeufe
        .iter()
        .filter(|l| l.fett)
        .collect();
    assert_eq!(fett[0].text, "fett per Stil");
    assert!(
        dokument.bloecke[4]
            .laeufe
            .iter()
            .any(|l| l.farbe.as_deref() == Some("#0000ff"))
    );
    assert_eq!(dokument.bloecke[8].art, Blockart::Ueberschrift { stufe: 3 });
}

#[test]
fn tabelle_bleibt_erhalten() {
    let signatur = r#"<table cellpadding="0" style="border:0"><tr><td><img src="cid:signatur.1@rustymail" width="80"></td><td style="color:#333"><b>Bastian</b><br>Peppermint</td></tr></table><div>Darunter</div>"#;
    let dokument = aus_html(signatur);
    assert_eq!(dokument.bloecke.len(), 2);
    let Blockart::Bewahrt { html } = &dokument.bloecke[0].art else {
        panic!(
            "Die Tabelle muss bewahrt bleiben: {:?}",
            dokument.bloecke[0]
        );
    };
    for teil in [
        "cellpadding=\"0\"",
        "cid:signatur.1@rustymail",
        "<b>Bastian</b>",
        "color:#333",
    ] {
        assert!(html.contains(teil), "{teil} fehlt in {html}");
    }
    // Und so geht es wieder hinaus.
    assert!(als_html(&dokument).contains("cellpadding=\"0\""));
}

#[test]
fn eigene_signatur_faellt_beim_lesen_weg() {
    let dokument = aus_html(&format!(
        "<div>Text</div><div class=\"rustymail-signatur\" {}=\"1\"><b>Signatur</b></div>",
        crate::signatur::MARKE
    ));
    assert_eq!(dokument.als_text(), "Text");
}

#[test]
fn zitat_beginn_am_dokument() {
    let dokument = zitat_dokument(
        true,
        None,
        "Am 1.1.2026 um 10:00 schrieb A:".into(),
        Schreibdokument::aus_text("Hallo\n> älter"),
    );
    assert_eq!(dokument.zitat_beginn(), 2, "{:#?}", dokument.bloecke);
    assert_eq!(dokument.bloecke[3].zitat, 1);
    assert_eq!(dokument.bloecke[4].zitat, 2);
    let weiter = zitat_dokument(
        false,
        Some("-- \nBastian".into()),
        format!("{WEITERLEITUNG}\nVon: A"),
        Schreibdokument::aus_text("Original"),
    );
    let beginn = weiter.zitat_beginn();
    assert_eq!(weiter.bloecke[beginn].text(), WEITERLEITUNG);
    assert_eq!(weiter.bloecke[2].text(), "-- ");
    assert_eq!(neues_dokument(None).zitat_beginn(), 1);
}

// ─── Bearbeiten ────────────────────────────────────────────────────────────

fn s(block: usize, byte: usize) -> Stelle {
    Stelle::new(block, byte)
}

fn texte(dokument: &Schreibdokument) -> Vec<String> {
    dokument.bloecke.iter().map(Schreibblock::text).collect()
}

#[test]
fn tippen_loeschen_teilen_verbinden() {
    let mut d = Schreibdokument::default();
    let mut marke = ersetzen(&mut d, s(0, 0), s(0, 0), "Grüße", &Auszeichnung::default());
    assert_eq!(marke, s(0, "Grüße".len()));
    marke = teilen(&mut d, marke);
    ersetzen(&mut d, marke, marke, "Welt", &Auszeichnung::default());
    assert_eq!(texte(&d), ["Grüße", "Welt"]);
    // Mitten im Wort teilen.
    let marke2 = teilen(&mut d, s(0, 3));
    assert_eq!(texte(&d), ["Gr", "üße", "Welt"]);
    assert_eq!(marke2, s(1, 0));
    // Rückschritt am Anfang verbindet wieder.
    assert_eq!(rueckschritt_am_anfang(&mut d, 1), s(0, 2));
    assert_eq!(texte(&d), ["Grüße", "Welt"]);
    // Über Blockgrenzen löschen.
    let marke = loeschen(&mut d, s(0, 2), s(1, 2));
    assert_eq!(marke, s(0, 2));
    assert_eq!(texte(&d), ["Grlt"]);
    assert_eq!(entfernen_am_ende(&mut d, 0), s(0, 4));
    let _ = marke;
}

#[test]
fn fett_umschalten_und_weitertippen() {
    let mut d = Schreibdokument::aus_klartext("Hallo Welt");
    assert!(merkmal_umschalten(&mut d, s(0, 6), s(0, 10), Merkmal::Fett));
    assert_eq!(d.bloecke[0].laeufe, vec![lauf("Hallo "), fett("Welt")]);
    // Im fetten Wort wird fett weitergetippt.
    let ausz = tippauszeichnung(&d, s(0, 10));
    assert!(ausz.fett);
    ersetzen(&mut d, s(0, 10), s(0, 10), "!", &ausz);
    assert_eq!(d.bloecke[0].laeufe, vec![lauf("Hallo "), fett("Welt!")]);
    // Ganz fett → Umschalten nimmt es weg.
    assert!(!merkmal_umschalten(
        &mut d,
        s(0, 6),
        s(0, 11),
        Merkmal::Fett
    ));
    assert_eq!(d.bloecke[0].laeufe, vec![lauf("Hallo Welt!")]);
    // Teilweise fett → Umschalten macht alles fett.
    merkmal_umschalten(&mut d, s(0, 0), s(0, 5), Merkmal::Fett);
    assert!(merkmal_umschalten(&mut d, s(0, 0), s(0, 11), Merkmal::Fett));
    assert_eq!(d.bloecke[0].laeufe, vec![fett("Hallo Welt!")]);
}

#[test]
fn verweis_setzen_bearbeiten_entfernen() {
    let mut d = Schreibdokument::aus_klartext("Zur Seite gehen");
    assert!(verweis_setzen(
        &mut d,
        s(0, 4),
        s(0, 9),
        Some("peppermint.de".into())
    ));
    assert_eq!(
        d.bloecke[0].laeufe[1].verweis.as_deref(),
        Some("https://peppermint.de")
    );
    let (von, bis, ziel) = verweis_bereich(&d, s(0, 6)).unwrap();
    assert_eq!(
        (von, bis, ziel.as_str()),
        (s(0, 4), s(0, 9), "https://peppermint.de")
    );
    // Hinter dem Link tippt man ohne Link weiter.
    assert_eq!(tippauszeichnung(&d, s(0, 9)).verweis, None);
    assert!(tippauszeichnung(&d, s(0, 6)).verweis.is_some());
    // Gefährliche Ziele werden nicht gesetzt.
    assert!(!verweis_setzen(
        &mut d,
        von,
        bis,
        Some("javascript:alert(1)".into())
    ));
    assert!(!verweis_setzen(
        &mut d,
        von,
        bis,
        Some("data:text/html,x".into())
    ));
    assert_eq!(
        verweis_vervollstaendigen("a@b.de").as_deref(),
        Some("mailto:a@b.de")
    );
    verweis_setzen(&mut d, von, bis, None);
    assert_eq!(d.bloecke[0].laeufe, vec![lauf("Zur Seite gehen")]);
}

/// Was jemand in den Verweis-Dialog tippt (auch auf Android und iOS, #11455).
#[test]
fn verweis_aus_dem_dialog() {
    let ziel = |eingabe: &str| verweis_vervollstaendigen(eingabe);
    assert_eq!(ziel("example.org").as_deref(), Some("https://example.org"));
    assert_eq!(
        ziel(" https://example.org/a?b=1 ").as_deref(),
        Some("https://example.org/a?b=1")
    );
    assert_eq!(
        ziel("lena@localhost").as_deref(),
        Some("mailto:lena@localhost")
    );
    assert_eq!(ziel("mailto:a@b.de").as_deref(), Some("mailto:a@b.de"));
    // Gegenprobe: was kein Ziel sein darf.
    assert_eq!(ziel("javascript:alert(1)"), None);
    assert_eq!(ziel("javascript:alert(document.cookie)"), None);
    assert_eq!(ziel("data:text/html,x"), None);
    assert_eq!(ziel("file:///etc/passwd"), None);
    assert_eq!(ziel("zwei woerter.de"), None);
    assert_eq!(ziel(""), None);
    assert_eq!(ziel("hallo"), None);
}

#[test]
fn listen_einruecken_und_verlassen() {
    let mut d = Schreibdokument::aus_klartext("a\nb\nc");
    absatzform_setzen(&mut d, s(0, 0), s(2, 1), Absatzform::Aufzaehlung);
    assert!(
        d.bloecke
            .iter()
            .all(|b| b.art == Blockart::Aufzaehlung { ebene: 0 })
    );
    assert!(einruecken(&mut d, s(1, 0), s(1, 0), 1));
    assert_eq!(d.bloecke[1].art, Blockart::Aufzaehlung { ebene: 1 });
    // Eingabe am Ende eines Punkts: neuer Punkt gleicher Ebene.
    let marke = teilen(&mut d, s(1, 1));
    assert_eq!(d.bloecke[2].art, Blockart::Aufzaehlung { ebene: 1 });
    // Eingabe im leeren Punkt rückt aus, dann verlässt sie die Liste.
    teilen(&mut d, marke);
    assert_eq!(d.bloecke[2].art, Blockart::Aufzaehlung { ebene: 0 });
    teilen(&mut d, marke);
    assert_eq!(d.bloecke[2].art, Blockart::Absatz);
    // Derselbe Knopf schaltet die Liste wieder ab.
    absatzform_setzen(&mut d, s(0, 0), s(0, 0), Absatzform::Aufzaehlung);
    assert_eq!(d.bloecke[0].art, Blockart::Absatz);
    // Nummeriert zählt je Ebene.
    let mut n = Schreibdokument::aus_klartext("x\ny\nz");
    absatzform_setzen(&mut n, s(0, 0), s(2, 0), Absatzform::Nummeriert);
    einruecken(&mut n, s(1, 0), s(1, 0), 1);
    assert_eq!(n.nummern(), vec![Some(1), Some(1), Some(2)]);
}

#[test]
fn rueckschritt_nimmt_erst_die_form() {
    let mut d = Schreibdokument::aus_klartext("a\nb");
    absatzform_setzen(&mut d, s(1, 0), s(1, 0), Absatzform::Aufzaehlung);
    assert_eq!(rueckschritt_am_anfang(&mut d, 1), s(1, 0));
    assert_eq!(d.bloecke[1].art, Blockart::Absatz);
    zitat_umschalten(&mut d, s(1, 0), s(1, 0));
    assert_eq!(d.bloecke[1].zitat, 1);
    assert_eq!(rueckschritt_am_anfang(&mut d, 1), s(1, 0));
    assert_eq!(d.bloecke[1].zitat, 0);
    assert_eq!(rueckschritt_am_anfang(&mut d, 1), s(0, 1));
    assert_eq!(texte(&d), ["ab"]);
}

#[test]
fn bewahrter_block_ist_ein_ganzes() {
    let mut d = aus_html("<div>vor</div><table><tr><td>T</td></tr></table><div>nach</div>");
    assert!(d.bloecke[1].ist_bewahrt());
    // Tippen am bewahrten Block schreibt in einen neuen Absatz dahinter.
    let marke = ersetzen(&mut d, s(1, 1), s(1, 1), "x", &Auszeichnung::default());
    assert_eq!(texte(&d), ["vor", "", "x", "nach"]);
    assert!(d.bloecke[1].ist_bewahrt());
    assert_eq!(marke, s(2, 1));
    // Eine Auswahl, die ihn ganz umfasst, löscht ihn.
    loeschen(&mut d, s(0, 3), s(2, 0));
    assert_eq!(texte(&d), ["vorx", "nach"]);
    // Eine Auswahl, die an ihm nur endet, lässt ihn stehen.
    let mut d = aus_html("<div>vor</div><table><tr><td>T</td></tr></table>");
    loeschen(&mut d, s(0, 1), s(1, 0));
    assert_eq!(d.bloecke.len(), 2);
    assert!(d.bloecke[1].ist_bewahrt());
    // Rückschritt dahinter nimmt ihn weg.
    let mut d = aus_html("<table><tr><td>T</td></tr></table><div>nach</div>");
    rueckschritt_am_anfang(&mut d, 1);
    assert_eq!(texte(&d), ["nach"]);
}

#[test]
fn ausschnitt_und_einfuegen() {
    let mut d = alles();
    let teil = ausschnitt(&d, s(1, 6), s(4, 2));
    assert_eq!(
        texte(&teil),
        [
            "fett, kursiv unterstrichen und rot durch.",
            "",
            "  zwei Leerzeichen  vorn, Umbruch\nzweite Zeile ",
            "ei"
        ]
    );
    assert!(teil.bloecke[0].laeufe[0].fett);
    let mut ziel = Schreibdokument::aus_klartext("AB");
    let marke = dokument_einfuegen(&mut ziel, s(0, 1), s(0, 1), teil.clone());
    assert_eq!(ziel.bloecke.len(), 4);
    assert_eq!(
        ziel.bloecke[0].text(),
        "Afett, kursiv unterstrichen und rot durch."
    );
    assert_eq!(ziel.bloecke[3].text(), "eiB");
    assert_eq!(marke, s(3, 2));
    // Einzeiliges fügt sich in den Absatz, ohne seine Form zu ändern.
    let einzeilig = ausschnitt(&d, s(0, 0), s(0, 5));
    let marke = dokument_einfuegen(&mut d, s(5, 0), s(5, 0), einzeilig);
    assert_eq!(d.bloecke[5].text(), "Titeleins.a");
    assert_eq!(d.bloecke[5].art, Blockart::Aufzaehlung { ebene: 1 });
    assert_eq!(marke, s(5, 5));
}

#[test]
fn formatierung_entfernen_laesst_verweis_und_liste() {
    let mut d = alles();
    formatierung_entfernen(&mut d, s(0, 0), s(9, 20));
    assert_eq!(d.bloecke[0].art, Blockart::Absatz);
    assert!(
        d.bloecke[1]
            .laeufe
            .iter()
            .all(|l| !l.fett && !l.kursiv && l.farbe.is_none())
    );
    assert_eq!(d.bloecke[4].art, Blockart::Aufzaehlung { ebene: 0 });
    assert!(d.bloecke[9].laeufe.iter().any(|l| l.verweis.is_some()));
}

#[test]
fn farbe_wird_normalisiert() {
    let mut d = Schreibdokument::aus_klartext("rot");
    farbe_setzen(&mut d, s(0, 0), s(0, 3), Some("#F00".into()));
    assert_eq!(d.bloecke[0].laeufe[0].farbe.as_deref(), Some("#ff0000"));
    farbe_setzen(&mut d, s(0, 0), s(0, 3), Some("url(javascript:x)".into()));
    assert_eq!(d.bloecke[0].laeufe[0].farbe, None);
}

#[test]
fn bild_vorbereiten_prueft() {
    let png = crate::signatur::tests_png(1200, 300);
    let eingebettet = bild_vorbereiten(crate::Datei {
        dateiname: "Bildschirm.png".into(),
        medientyp: None,
        inhalt: png,
    })
    .unwrap();
    assert_eq!(
        (eingebettet.inline.breite, eingebettet.inline.hoehe),
        (600, 150)
    );
    assert_eq!(eingebettet.bild.medientyp, "image/png");
    assert_eq!(eingebettet.inline.alt, "Bildschirm");
    assert!(
        bild_vorbereiten(crate::Datei {
            dateiname: "x.pdf".into(),
            medientyp: None,
            inhalt: b"%PDF-1.4".to_vec(),
        })
        .is_err()
    );
}

#[test]
fn ausrichtung_hin_und_zurueck() {
    let mut d = Schreibdokument {
        bloecke: vec![
            Schreibblock::absatz(vec![lauf("Logo")]),
            Schreibblock::absatz(vec![lauf("Gruß")]),
        ],
    };
    ausrichtung_setzen(&mut d, s(0, 0), s(1, 1), Ausrichtung::Mitte);
    d.bloecke[1].ausrichtung = Ausrichtung::Rechts;
    let html = als_html_koerper(&d);
    assert!(
        html.contains("<div style=\"text-align:center\">Logo</div>"),
        "{html}"
    );
    assert!(html.contains("text-align:right"), "{html}");
    assert_eq!(aus_html(&html), d);
    // Fremde Schreibweisen: `align`, `<center>`, Stil am `<p>`.
    let fremd = aus_html(
        "<div align=\"center\">A</div><center>B</center>\
         <p style=\"margin:0;text-align: right\">C</p><div>D</div>",
    );
    let richtungen: Vec<_> = fremd.bloecke.iter().map(|b| b.ausrichtung).collect();
    assert_eq!(
        richtungen,
        [
            Ausrichtung::Mitte,
            Ausrichtung::Mitte,
            Ausrichtung::Rechts,
            Ausrichtung::Links
        ]
    );
    // Eingabe übernimmt die Ausrichtung, „Formatierung entfernen" nimmt sie.
    let ende = teilen(&mut d, s(0, 4));
    assert_eq!(d.bloecke[ende.block].ausrichtung, Ausrichtung::Mitte);
    formatierung_entfernen(&mut d, s(0, 0), s(2, 0));
    assert!(
        d.bloecke
            .iter()
            .all(|b| b.ausrichtung == Ausrichtung::Links)
    );
}

fn base64(daten: &[u8]) -> String {
    const ZEICHEN: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut aus = String::new();
    for stueck in daten.chunks(3) {
        let b = [
            stueck[0],
            *stueck.get(1).unwrap_or(&0),
            *stueck.get(2).unwrap_or(&0),
        ];
        let zahl = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= stueck.len() {
                aus.push(ZEICHEN[((zahl >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                aus.push('=');
            }
        }
    }
    aus
}

/// Ausführbares in einem bewahrten Block (#11537). Gezählt wird, was der
/// Bereiniger des Kerns entfernt.
const BOESE_TABELLE: &str = r#"<table><tbody><tr><td><a href="javascript:boese()" onclick="boese()">k</a><img src="x.png" onerror="boese()"><script>boese()</script></td></tr></tbody></table>"#;

fn ausfuehrbar(html: &str) -> Vec<&'static str> {
    let klein = html.to_ascii_lowercase();
    ["javascript:", "onclick", "onerror", "<script"]
        .into_iter()
        .filter(|wort| klein.contains(wort))
        .collect()
}

/// Ein bewahrter Block kann aus einem Entwurf stammen, der mit einem
/// älteren Bereiniger gespeichert wurde, oder über die FFI-Grenze kommen.
/// Hinaus geht er trotzdem nur bereinigt.
#[test]
fn bewahrtes_geht_nur_bereinigt_hinaus() {
    let dokument = Schreibdokument {
        bloecke: vec![block(
            Blockart::Bewahrt {
                html: BOESE_TABELLE.into(),
            },
            vec![],
        )],
    };
    let html = als_html(&dokument);
    assert_eq!(ausfuehrbar(&html), Vec::<&str>::new(), "{html}");
    assert!(
        html.contains("<table>") && html.contains(">k</a>"),
        "{html}"
    );
}

/// Gewöhnliche Tabellen mit Verweisen gehen Byte für Byte so hinaus, wie
/// sie im Block stehen.
#[test]
fn harmloses_bewahrtes_bleibt_bytegleich() {
    let tabelle = r#"<table cellpadding="0" style="border:0"><tbody><tr><td style="color:#333"><a href="https://beispiel.de/a?b=1&amp;c=2">Web</a> <a href="mailto:k@beispiel.de">Mail</a><br><img src="cid:logo.1@rustymail" width="80" alt="Logo"></td></tr></tbody></table>"#;
    let dokument = Schreibdokument {
        bloecke: vec![block(
            Blockart::Bewahrt {
                html: tabelle.into(),
            },
            vec![],
        )],
    };
    assert_eq!(als_html_koerper(&dokument), format!("{tabelle}\n"));
    // Herein ebenso: Was html5ever schreibt, lässt der Bereiniger stehen.
    assert_eq!(aus_html(&als_html(&dokument)), dokument);
}

/// Herein: Auch wenn ein Aufrufer unbereinigtes HTML gibt, steht im
/// bewahrten Block nichts Ausführbares.
#[test]
fn bewahrtes_kommt_nur_bereinigt_herein() {
    let dokument = aus_html(BOESE_TABELLE);
    let Blockart::Bewahrt { html } = &dokument.bloecke[0].art else {
        panic!("Tabelle nicht bewahrt: {:?}", dokument.bloecke);
    };
    assert_eq!(ausfuehrbar(html), Vec::<&str>::new(), "{html}");
}
