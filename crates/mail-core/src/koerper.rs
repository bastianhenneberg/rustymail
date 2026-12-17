//! MIME zerlegen: aus einer Rohfassung werden Text, HTML und Anhänge.
//!
//! Die Regel, die hier alles bestimmt: **Was nach aussen zeigt, zeigt nicht
//! nach aussen.** Eine Mail darf nichts nachladen, nichts ausführen und
//! nichts verraten. Ein Bild von einem fremden Server ist kein Bild, sondern
//! eine Rückmeldung an den Absender, dass gelesen wurde — mit Zeitpunkt und
//! Adresse. Deshalb wird HTML hier bereinigt, bevor es überhaupt in die
//! Datenbank geht.

use mail_parser::MessageParser;

use crate::ansicht::{Adresse, AnhangAnsicht, Koerper};

pub struct Zerlegung {
    pub text: Option<String>,
    pub html: Option<String>,
    pub anhaenge: Vec<AnhangAnsicht>,
    pub an: Vec<Adresse>,
    pub kopie: Vec<Adresse>,
}

pub fn zerlegen(rohdaten: &[u8], nachricht_id: &str) -> Option<Zerlegung> {
    let nachricht = MessageParser::default().parse(rohdaten)?;

    // NICHT `text_bodies()`/`html_bodies()` nehmen: Die rechnen ineinander um
    // — „text parts converted" steht so im Quelltext von mail-parser. Eine
    // reine Textmail liefert dort ein ERZEUGTES HTML, und wer das für echtes
    // HTML hält, zeigt am Ende den Text ohne seine Absätze. Genau das war am
    // 12.11.2026 im Fenster zu sehen.
    //
    // Hier wird deshalb der Teil selbst angesehen: Nur ein wirkliches
    // `text/html` gilt als HTML, nur ein wirkliches `text/plain` als Text.
    let html = nachricht
        .html_body()
        .next()
        .filter(|teil| ist_untertyp(teil, "html"))
        .and_then(|teil| teil.text())
        .map(|inhalt| bereinigen(&inhalt));

    let text = nachricht
        .text_body()
        .next()
        .filter(|teil| ist_untertyp(teil, "plain"))
        .and_then(|teil| teil.text())
        .map(|inhalt| inhalt.to_string());

    // Weder Text noch HTML gefunden: Vielleicht hat mail-parser den Text als
    // Anhang einsortiert, weil sein Typ ungültig ist (#1850).
    let ungueltig_als_text = if text.is_none() && html.is_none() {
        nachricht
            .attachments()
            .position(|teil| ist_ungueltig_getippter_text(&teil))
    } else {
        None
    };
    let text = text.or_else(|| {
        let teil = nachricht.attachments().nth(ungueltig_als_text?)?;
        Some(als_text(&teil))
    });

    let mut anhaenge = Vec::new();
    for (stelle, teil) in nachricht.attachments().enumerate() {
        // Seine Nummer behält jeder Anhang trotzdem: Unter ihr wird er
        // später wieder geholt.
        if Some(stelle) == ungueltig_als_text {
            continue;
        }
        let dateiname = teil
            .attachment_name()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Anhang-{}", stelle + 1));

        let medientyp = teil
            .content_type()
            .map(|typ| match typ.subtype() {
                Some(untertyp) => format!("{}/{}", typ.ctype(), untertyp),
                None => typ.ctype().to_owned(),
            })
            .unwrap_or_else(|| "application/octet-stream".to_owned());

        // Ein Teil mit Content-Id gehört in den Text, nicht in die Liste
        // darunter — sonst steht unter jeder Signatur mit Logo ein
        // „1 Anhang", den niemand geschickt hat.
        let content_id = teil.content_id().map(|kennung| {
            kennung
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_owned()
        });

        anhaenge.push(AnhangAnsicht {
            id: format!("{nachricht_id}/anhang/{stelle}"),
            dateiname,
            medientyp,
            groesse: teil.decoded_len() as u64,
            inline: teil.is_inline() || content_id.is_some(),
            content_id,
        });
    }

    Some(Zerlegung {
        text,
        html,
        anhaenge,
        an: adressen(nachricht.to()),
        kopie: adressen(nachricht.cc()),
    })
}

/// Ein Teil, dessen `Content-Type` keinen Untertyp hat (`text` statt
/// `text/plain`, oder gleich Unsinn), ohne Dateinamen und nicht ausdrücklich
/// als Anhang gekennzeichnet. RFC 2045, 5.2: Ein ungültiger Typ gilt als
/// `text/plain; charset=us-ascii`. Ein Teil mit Dateinamen bleibt ein Anhang
/// — da hat jemand eine Datei gemeint, auch wenn der Typ kaputt ist.
fn ist_ungueltig_getippter_text(teil: &mail_parser::MessagePart<'_>) -> bool {
    let Some(typ) = teil.content_type() else {
        return false;
    };
    typ.subtype().is_none()
        && !typ.ctype().eq_ignore_ascii_case("multipart")
        && !typ.ctype().eq_ignore_ascii_case("message")
        && teil.attachment_name().is_none()
        && !teil
            .content_disposition()
            .is_some_and(|art| art.is_attachment())
}

/// Der Inhalt eines solchen Teils als Text: im angegebenen Zeichensatz,
/// sonst UTF-8 (das schliesst US-ASCII ein); was nicht passt, wird ersetzt.
fn als_text(teil: &mail_parser::MessagePart<'_>) -> String {
    if let Some(text) = teil.text() {
        return text.into_owned();
    }
    let inhalt = teil.decoded();
    teil.content_type()
        .and_then(|typ| typ.attribute("charset"))
        .and_then(|zeichensatz| {
            mail_parser::decoders::charsets::Charset::from_label(zeichensatz.as_bytes())
        })
        .map(|zeichensatz| zeichensatz.decode(&inhalt).into_owned())
        .unwrap_or_else(|| String::from_utf8_lossy(&inhalt).into_owned())
}

/// Ohne `Content-Type` gilt `text/plain` (RFC 2045, 5.2). Sonst bliebe die
/// Mail eines Skripts leer, in der Anzeige und in der Suche.
fn ist_untertyp(teil: &mail_parser::MessagePart<'_>, untertyp: &str) -> bool {
    let Some(typ) = teil.content_type() else {
        return untertyp == "plain";
    };
    typ.subtype()
        .is_some_and(|wert| wert.eq_ignore_ascii_case(untertyp))
}

pub(crate) fn adressen(liste: Option<mail_parser::AddressList<'_>>) -> Vec<Adresse> {
    let Some(liste) = liste else {
        return Vec::new();
    };

    // `mailboxes()` statt `iter()`: Eine Adressliste darf Gruppen enthalten
    // („Vertrieb: a@x, b@x;"), und `iter()` liefert die Gruppe als EINEN
    // Eintrag ohne Adresse. Die Empfänger darin fielen damit still weg.
    liste
        .mailboxes()
        .filter_map(|eintrag| {
            eintrag.address().map(|adresse| Adresse {
                name: eintrag.name().map(str::to_owned),
                adresse: adresse.to_owned(),
            })
        })
        .collect()
}

/// Was aus dem HTML entfernt wird, bevor es irgendwo landet.
///
/// Dies ist **kein** vollständiger Bereiniger — ein solcher gehört mit dem
/// Zeichner zusammen (#9869) und braucht einen HTML-Parser statt
/// Zeichenkettensuche. Was hier passiert, ist der Riegel davor: Die
/// gefährlichsten Elemente verschwinden schon beim Zerlegen, damit sie gar
/// nicht erst in die Datenbank kommen. Was in der Datenbank liegt, taucht
/// sonst in einem Jahr in einer Suche, einem Export oder einem Vorschautext
/// wieder auf — an einer Stelle, an die bei der Anzeige niemand gedacht hat.
pub(crate) fn bereinigen(html: &str) -> String {
    let mut sauber = String::with_capacity(html.len());
    let mut rest = html;
    // Zwischen `<style>` und `</style>`: Dort ist `<!--` kein Kommentar,
    // sondern CSS-Text. Word und Outlook wickeln ihr ganzes Stylesheet darin
    // ein; fiele es als Kommentar weg, verlöre die Mail jede Formatierung.
    let mut im_stil = false;

    while let Some(start) = finde_ohne_gross(rest, '<') {
        sauber.push_str(&rest[..start]);
        rest = &rest[start..];

        // Kommentare fallen ganz weg: Ein Browser zeigt sie nicht, und
        // `<!--[if mso]>` gilt nur für Outlook unter Windows. Früher liefen
        // sie durch `ereignisse_entfernen` wie eine Marke bis zum ersten
        // `>` — „<!-- Outlook chokes on web fonts -->“ verlor dabei ab „ on“
        // alles samt dem `--`, der Kommentar blieb offen und verschluckte
        // die halbe Mail (#11523, Cerberus-Vorlagen). Wegwerfen ist die
        // sichere Richtung: Was fehlt, kann nichts ausführen.
        if rest.starts_with("<!--") {
            if im_stil {
                sauber.push_str("<!--");
                rest = &rest[4..];
            } else {
                rest = &rest[kommentar_ende(rest)..];
            }
            continue;
        }

        let mut geschnitten = false;
        for element in [
            "script", "iframe", "object", "embed", "link", "meta", "base", "frameset", "frame",
            "select", "textarea",
        ] {
            if beginnt_mit_element(rest, element) {
                rest = ueberspringe_element(rest, element);
                geschnitten = true;
                break;
            }
        }
        if geschnitten {
            continue;
        }

        // Formulare: Nur die Marken fallen weg, ihr Inhalt bleibt. Manche
        // Vorlagen schliessen die ganze Mail in ein `<form>` ein; mit dem
        // Element verschwände der Text. Ein Feld oder Knopf in einer Mail
        // dient nur einem Zweck — etwas an einen Fremden zu schicken.
        if ["form", "input", "button"].iter().any(|element| {
            beginnt_mit_element(rest, element) || beginnt_mit_element(rest, &format!("/{element}"))
        }) {
            let ende = rest
                .find('>')
                .map(|stelle| stelle + 1)
                .unwrap_or(rest.len());
            rest = &rest[ende..];
            continue;
        }

        if beginnt_mit_element(rest, "style") {
            im_stil = true;
        } else if beginnt_mit_element(rest, "/style") {
            im_stil = false;
        }

        // Ein einzelnes `<` ohne Element ist Text und darf stehen bleiben.
        let ende = rest
            .find('>')
            .map(|stelle| stelle + 1)
            .unwrap_or(rest.len());
        let marke = &rest[..ende];
        sauber.push_str(&ereignisse_entfernen(marke));
        rest = &rest[ende..];
    }
    sauber.push_str(rest);
    sauber
}

/// Wo ein Kommentar endet, der am Anfang von `rest` beginnt — nach den
/// Regeln des HTML-Tokenizers, damit nichts als Kommentar wegfällt, was ein
/// Browser schon wieder als Markup liest, und umgekehrt: `<!-->` und
/// `<!--->` sind sofort zu Ende, sonst das erste `-->` oder `--!>`. Ohne
/// Ende reicht der Kommentar bis zum Schluss des Dokuments.
fn kommentar_ende(rest: &str) -> usize {
    let nach = &rest[4..];
    if nach.starts_with('>') {
        return 5;
    }
    if nach.starts_with("->") {
        return 6;
    }
    let regulaer = nach.find("-->").map(|stelle| stelle + 3);
    let mit_ausrufe = nach.find("--!>").map(|stelle| stelle + 4);
    let frueher = match (regulaer, mit_ausrufe) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    frueher.map_or(rest.len(), |ende| 4 + ende)
}

fn finde_ohne_gross(text: &str, zeichen: char) -> Option<usize> {
    text.find(zeichen)
}

/// Nur den Anfang vergleichen, nicht `rest.to_lowercase()`: Das wandelte
/// bei JEDER Marke den ganzen Rest des Dokuments um — bei einem Newsletter
/// mit 100 kB und tausenden Marken quadratisch viel Arbeit, und das bei
/// jedem Öffnen, seit der Kern beim Lesen noch einmal bereinigt.
fn beginnt_mit_element(rest: &str, element: &str) -> bool {
    let bytes = rest.as_bytes();
    let laenge = element.len();
    bytes.len() > laenge
        && bytes[0] == b'<'
        && bytes[1..=laenge].eq_ignore_ascii_case(element.as_bytes())
        && bytes.get(laenge + 1).is_none_or(|zeichen| {
            zeichen.is_ascii_whitespace() || *zeichen == b'>' || *zeichen == b'/'
        })
}

fn ueberspringe_element<'a>(rest: &'a str, element: &str) -> &'a str {
    let klein = rest.to_lowercase();
    let schluss = format!("</{element}>");
    match klein.find(&schluss) {
        Some(stelle) => &rest[stelle + schluss.len()..],
        // Kein Schlusszeichen: Dann gehört der Rest zum Element. Lieber zu
        // viel wegwerfen als ein offenes `<script>` stehen lassen.
        None => match rest.find('>') {
            Some(stelle) if !klein.starts_with("<script") => &rest[stelle + 1..],
            _ => "",
        },
    }
}

/// `onclick=…`, `onerror=…` und `javascript:` aus einer Marke entfernen.
fn ereignisse_entfernen(marke: &str) -> String {
    let klein = marke.to_lowercase();
    if !klein.contains(" on") && !klein.contains("javascript:") {
        return marke.to_owned();
    }

    let mut sauber = String::with_capacity(marke.len());
    let zeichen: Vec<char> = marke.chars().collect();
    let kleinbuchstaben: Vec<char> = klein.chars().collect();
    let mut stelle = 0;

    while stelle < zeichen.len() {
        let beginnt_ereignis = kleinbuchstaben[stelle].is_whitespace()
            && kleinbuchstaben
                .get(stelle + 1..stelle + 3)
                .is_some_and(|paar| paar == ['o', 'n']);

        if beginnt_ereignis {
            // Bis zum Ende des Attributwerts springen.
            let mut lauf = stelle + 1;
            while lauf < zeichen.len() && zeichen[lauf] != '=' && zeichen[lauf] != '>' {
                lauf += 1;
            }
            if lauf < zeichen.len() && zeichen[lauf] == '=' {
                lauf += 1;
                while lauf < zeichen.len() && zeichen[lauf].is_whitespace() {
                    lauf += 1;
                }
                let anfuehrung = zeichen.get(lauf).copied();
                match anfuehrung {
                    Some(zeichen_auf @ ('"' | '\'')) => {
                        lauf += 1;
                        while lauf < zeichen.len() && zeichen[lauf] != zeichen_auf {
                            lauf += 1;
                        }
                        lauf += 1;
                    }
                    _ => {
                        while lauf < zeichen.len()
                            && !zeichen[lauf].is_whitespace()
                            && zeichen[lauf] != '>'
                        {
                            lauf += 1;
                        }
                    }
                }
            }
            stelle = lauf;
            continue;
        }

        sauber.push(zeichen[stelle]);
        stelle += 1;
    }

    sauber.replace("javascript:", "entschaerft:")
}

/// Aus HTML einen lesbaren Text gewinnen.
///
/// Notnagel für Nachrichten, die **nur** HTML mitbringen — und das sind
/// mehr, als man denkt: Fast jeder Newsletter und jede Software, die Mails
/// aus Vorlagen baut, lässt den Textteil weg. Ohne diesen Weg bliebe die
/// Anzeige dort leer.
pub fn text_aus_html(html: &str) -> String {
    let mut text = String::with_capacity(html.len() / 2);
    let mut in_marke = false;
    let mut letzter_war_leer = true;

    for zeichen in html.chars() {
        match zeichen {
            '<' => in_marke = true,
            '>' => {
                in_marke = false;
                // Eine Marke trennt Wörter — ohne das klebt „EndeAnfang"
                // zusammen.
                if !letzter_war_leer {
                    text.push(' ');
                    letzter_war_leer = true;
                }
            }
            _ if in_marke => {}
            zeichen if zeichen.is_whitespace() => {
                if !letzter_war_leer {
                    text.push(' ');
                    letzter_war_leer = true;
                }
            }
            zeichen => {
                text.push(zeichen);
                letzter_war_leer = false;
            }
        }
    }

    entitaeten(text.trim())
}

fn entitaeten(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// Baut den Körper für die Anzeige.
pub fn als_koerper(text: Option<String>, html: Option<String>) -> Koerper {
    match (text, html) {
        // Liegt beides vor (multipart/alternative), gewinnt das HTML: Der
        // Textteil ist dort oft eine lieblose Kurzfassung. Der Ersatztext
        // wird trotzdem aus dem HTML gewonnen und nicht aus dem Textteil —
        // sonst zeigen zwei Oberflächen zwei verschiedene Inhalte.
        (_, Some(html)) => {
            // Noch einmal bereinigen, obwohl es beim Zerlegen schon geschah:
            // Was vor einer Verschärfung des Bereinigers in die Datenbank
            // kam, liegt dort in der alten Fassung. Doppelt bereinigen
            // ändert sauberes HTML nicht.
            let html = bereinigen(&html);
            let dokument = crate::dokument::aus_html(&html);
            // Der Ersatztext kommt aus dem DOKUMENT, nicht aus dem HTML:
            // Sonst zeigen Vorschau und geöffnete Mail zwei verschiedene
            // Inhalte, und niemand weiss, welcher stimmt.
            let text_ersatz = dokument.als_text();
            Koerper::Html {
                dokument,
                text_ersatz,
                html,
            }
        }
        (Some(text), None) => Koerper::Text { inhalt: text },
        (None, None) => Koerper::Text {
            inhalt: String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skripte_verschwinden_samt_inhalt() {
        let roh = r#"<p>Hallo</p><script>alert('x')</script><p>Welt</p>"#;
        let sauber = bereinigen(roh);
        assert!(!sauber.to_lowercase().contains("script"), "{sauber}");
        assert!(
            !sauber.contains("alert"),
            "der Inhalt blieb stehen: {sauber}"
        );
        assert!(sauber.contains("Hallo") && sauber.contains("Welt"));
    }

    #[test]
    fn ein_unabgeschlossenes_skript_frisst_den_rest() {
        // Ohne Schlusszeichen ist nicht entscheidbar, wo das Skript endet.
        // Dann lieber den Rest wegwerfen, als ein offenes <script> stehen
        // zu lassen.
        let sauber = bereinigen("<p>Hallo</p><script>alert('x')");
        assert!(!sauber.contains("alert"), "{sauber}");
        assert!(sauber.contains("Hallo"));
    }

    #[test]
    fn rahmen_und_fremde_einbindungen_fliegen_raus() {
        for boese in [
            "<iframe src='https://fremd.de/zaehler'></iframe>",
            "<object data='x.swf'></object>",
            "<embed src='x'>",
            "<link rel='stylesheet' href='https://fremd.de/a.css'>",
            "<base href='https://fremd.de/'>",
            "<meta http-equiv='refresh' content='0;url=https://fremd.de'>",
        ] {
            let sauber = bereinigen(&format!("<p>Text</p>{boese}"));
            assert!(
                !sauber.to_lowercase().contains("fremd.de") && !sauber.contains("swf"),
                "blieb stehen: {boese} → {sauber}"
            );
            assert!(sauber.contains("Text"));
        }
    }

    #[test]
    fn formulare_verlieren_ihre_marken_aber_nicht_den_text() {
        let sauber = bereinigen(
            r#"<form action="https://fremd.de/abschicken" method="post"><p>Ihre Meinung</p><input type="text" name="x"><textarea>vorbelegt</textarea><select><option>a</option></select><button type="submit">Senden</button></form>"#,
        );
        let klein = sauber.to_lowercase();
        for weg in [
            "<form",
            "</form",
            "<input",
            "<textarea",
            "<select",
            "<button",
            "fremd.de",
            "vorbelegt",
        ] {
            assert!(!klein.contains(weg), "{weg} blieb stehen: {sauber}");
        }
        assert!(
            sauber.contains("Ihre Meinung") && sauber.contains("Senden"),
            "{sauber}"
        );
        // Bereinigen ist idempotent: Der Kern bereinigt beim Lesen noch
        // einmal, und sauberes HTML darf sich dabei nicht ändern.
        assert_eq!(bereinigen(&sauber), sauber);
    }

    #[test]
    fn das_html_im_koerper_ist_bereinigt() {
        // Auch HTML, das vor einer Verschärfung in die Datenbank kam.
        let koerper = als_koerper(
            None,
            Some(r#"<p>Hallo</p><form action="https://fremd.de"><input name="a"></form><script>x()</script>"#.to_owned()),
        );
        match koerper {
            Koerper::Html { html, .. } => {
                assert!(html.contains("Hallo"));
                for weg in ["<form", "<input", "<script", "fremd.de"] {
                    assert!(!html.contains(weg), "{weg}: {html}");
                }
            }
            andere => panic!("falscher Körper: {andere:?}"),
        }
    }

    #[test]
    fn ereignis_attribute_werden_entfernt() {
        let sauber = bereinigen(r#"<img src="bild.png" onerror="stehlen()" alt="x">"#);
        assert!(!sauber.to_lowercase().contains("onerror"), "{sauber}");
        assert!(!sauber.contains("stehlen"), "{sauber}");
        // Der Rest der Marke bleibt — das Bild selbst ist nicht das Problem.
        assert!(
            sauber.contains("bild.png") && sauber.contains("alt="),
            "{sauber}"
        );
    }

    #[test]
    fn javascript_adressen_werden_entschaerft() {
        let sauber = bereinigen(r#"<a href="javascript:boese()">klick</a>"#);
        assert!(!sauber.contains("javascript:"), "{sauber}");
        assert!(sauber.contains("klick"));
    }

    /// #11523: Ein Kommentar mit „ on“ darin verlor sein `-->` und
    /// verschluckte alles bis zum nächsten Kommentarende (Cerberus-Vorlage:
    /// „Desktop Outlook chokes on web font references …“).
    #[test]
    fn kommentar_mit_on_verschluckt_nichts() {
        let roh = "<p>Davor</p><!-- Outlook chokes on web fonts --><p>Mitte</p><!-- zweiter --><p>Danach</p>";
        let sauber = bereinigen(roh);
        assert!(!sauber.contains("<!--"), "{sauber}");
        let text = crate::dokument::aus_html(&sauber).als_text();
        for teil in ["Davor", "Mitte", "Danach"] {
            assert!(text.contains(teil), "{teil} fehlt in {text:?}");
        }
    }

    /// Endet ein Kommentar für den Browser früher als gedacht, darf nichts
    /// dahinter als harmloser Kommentar durchrutschen.
    #[test]
    fn kommentare_enden_wie_im_browser() {
        for roh in [
            "<!--><script>alert(1)</script>-->",
            "<!---><script>alert(1)</script>-->",
            "<!-- x --!><script>alert(1)</script>-->",
        ] {
            let sauber = bereinigen(roh);
            assert!(!sauber.contains("alert"), "{roh} → {sauber}");
        }
        // Bedingte Kommentare: der Teil für alle ausser Outlook bleibt.
        let sauber = bereinigen(
            "<!--[if mso]><p>nur Outlook</p><![endif]--><!--[if !mso]><!--><p>alle</p><!--<![endif]-->",
        );
        assert_eq!(sauber, "<p>alle</p>");
    }

    /// Word und Outlook wickeln ihr Stylesheet in `<!-- … -->`. Dort ist es
    /// CSS, kein Kommentar — und „ only“ ist kein Ereignis-Attribut.
    #[test]
    fn stylesheet_im_kommentar_bleibt() {
        let roh = "<style><!--\n@media only screen and (max-width:600px) { p { margin:0 } }\np.MsoNormal { font-family:Calibri }\n--></style><p class=MsoNormal>Text</p>";
        let sauber = bereinigen(roh);
        assert_eq!(sauber, roh);
        // Nach dem Stylesheet gilt wieder: Kommentare fallen weg.
        let sauber = bereinigen(&format!("{roh}<!-- weg -->"));
        assert_eq!(sauber, roh);
    }

    /// Ein offenes `<!--` im Stylesheet darf das Ende des Stylesheets nicht
    /// verdecken: Hinter `</style>` wird wieder bereinigt, auch bei Marken
    /// in Grossbuchstaben.
    #[test]
    fn offener_kommentar_im_stylesheet_schuetzt_keine_ereignisse() {
        for stil in ["style", "STYLE", "Style"] {
            let roh = format!("<{stil}><!-- </{stil}><img src=x onerror=alert(1)><p>x</p>");
            let sauber = bereinigen(&roh);
            assert!(
                !sauber.to_ascii_lowercase().contains("onerror"),
                "{stil}: {sauber}"
            );
            assert!(sauber.contains("<p>x</p>"), "{stil}: {sauber}");
        }
    }

    #[test]
    fn gewoehnliches_html_bleibt_unangetastet() {
        // Der wichtigere Prüfpunkt: Ein Bereiniger, der zu viel wegnimmt,
        // macht Newsletter unlesbar — und das fällt niemandem als
        // Sicherheitsmassnahme auf, sondern als kaputte Anzeige.
        let roh = r#"<table width="100%"><tr><td style="color:#333">Angebot <b>1147</b></td></tr></table>"#;
        assert_eq!(bereinigen(roh), roh);
    }

    #[test]
    fn aus_html_wird_lesbarer_text() {
        let text = text_aus_html("<p>Guten Tag,</p><p>anbei das <b>Angebot</b>.</p>");
        assert_eq!(text, "Guten Tag, anbei das Angebot .");
    }

    #[test]
    fn entitaeten_werden_aufgeloest() {
        assert_eq!(
            text_aus_html("<p>M&uuml;ller &amp; S&ouml;hne</p>").contains("&amp;"),
            false
        );
        assert!(text_aus_html("<p>a &lt; b</p>").contains("a < b"));
    }

    #[test]
    fn eine_reine_textmail_bleibt_text_und_behaelt_ihre_absaetze() {
        // Der Fehler, der im Fenster sichtbar war: mail-parser rechnet
        // Textteile in HTML um, wenn man `html_bodies()` fragt. Wer das für
        // echtes HTML hält, macht daraus wieder Text — und dabei werden aus
        // Absätzen Leerzeichen.
        let roh = b"From: a@x\r\nTo: b@x\r\nSubject: Test\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nGuten Tag,\r\n\r\nkoennen Sie das anpassen?\r\n\r\nViele Gruesse\r\n";
        let zerlegung = zerlegen(roh, "n1").expect("zerlegbar");

        assert!(
            zerlegung.html.is_none(),
            "erzeugtes HTML als echtes genommen"
        );
        let text = zerlegung.text.expect("Textteil");
        assert!(
            text.contains("\n\n") || text.matches('\n').count() >= 2,
            "die Absätze sind weg: {text:?}"
        );

        match als_koerper(Some(text), None) {
            Koerper::Text { inhalt } => assert!(inhalt.contains("Guten Tag")),
            andere => panic!("falscher Körper: {andere:?}"),
        }
    }

    #[test]
    fn ohne_content_type_ist_es_eine_textmail() {
        // RFC 2045, 5.2: Fehlt die Kopfzeile, gilt text/plain in US-ASCII.
        // So schreiben cron, alte Geräte und viele Skripte.
        for roh in [
            "From: a@x\r\nSubject: x\r\n\r\nHallo Ziegel\r\n",
            // Ein Teil ganz ohne eigene Kopfzeilen.
            "From: a@x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n\
             --g\r\n\r\nHallo Ziegel\r\n--g--\r\n",
        ] {
            let zerlegung = zerlegen(roh.as_bytes(), "n1").expect("zerlegbar");
            assert!(zerlegung.html.is_none(), "erzeugtes HTML: {roh}");
            assert!(
                zerlegung
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains("Hallo Ziegel")),
                "kein Text: {roh}"
            );
            assert!(zerlegung.anhaenge.is_empty(), "als Anhang gezählt: {roh}");
            let (_, index) = crate::suche::indextext(&zerlegung);
            assert!(index.contains("Ziegel"), "nicht im Suchindex: {roh}");
        }
    }

    #[test]
    fn text_ohne_untertyp_ist_eine_textmail() {
        // #1850: `Content-Type: text` ist ungültig und gilt nach RFC 2045,
        // 5.2 als text/plain. mail-parser legt den Teil als Anhang ab.
        for roh in [
            "From: a@x\r\nContent-Type: text\r\n\r\nHallo Ziegel\r\n",
            "From: a@x\r\nContent-Type: TEXT; charset=utf-8\r\n\r\nHallo Ziegel \u{fc}ber\r\n",
            "From: a@x\r\nContent-Type: kaputt\r\n\r\nHallo Ziegel\r\n",
        ] {
            let zerlegung = zerlegen(roh.as_bytes(), "n1").expect("zerlegbar");
            let text = zerlegung.text.as_deref().unwrap_or_default();
            assert!(text.contains("Hallo Ziegel"), "kein Text: {text:?}");
            assert!(zerlegung.anhaenge.is_empty(), "als Anhang gezählt");
        }
        let roh = b"From: a@x\r\nContent-Type: text; charset=iso-8859-1\r\n\r\n\xfcber\r\n";
        let text = zerlegen(roh, "n1").and_then(|zerlegung| zerlegung.text);
        assert_eq!(text.as_deref().map(str::trim), Some("über"));
    }

    #[test]
    fn ein_benannter_teil_ohne_untertyp_bleibt_anhang() {
        let roh = b"From: a@x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n\
             --g\r\nContent-Type: text/plain\r\n\r\nDer Text\r\n\
             --g\r\nContent-Type: text\r\nContent-Disposition: attachment; filename=\"notiz\"\r\n\r\nAnhang\r\n--g--\r\n";
        let zerlegung = zerlegen(roh, "n1").expect("zerlegbar");
        assert!(
            zerlegung
                .text
                .as_deref()
                .is_some_and(|t| t.contains("Der Text"))
        );
        assert_eq!(zerlegung.anhaenge.len(), 1);
        assert_eq!(zerlegung.anhaenge[0].dateiname, "notiz");
        assert_eq!(zerlegung.anhaenge[0].id, "n1/anhang/0");
    }

    #[test]
    fn echtes_html_wird_als_html_erkannt() {
        let roh = b"From: a@x\r\nTo: b@x\r\nSubject: Test\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hallo <b>Welt</b></p>\r\n";
        let zerlegung = zerlegen(roh, "n1").expect("zerlegbar");
        assert!(zerlegung.html.is_some(), "echtes HTML nicht erkannt");
        assert!(zerlegung.html.unwrap().contains("<b>"));
    }

    #[test]
    fn ohne_textteil_traegt_das_html_den_text() {
        let koerper = als_koerper(None, Some("<p>Nur HTML</p>".to_owned()));
        match koerper {
            Koerper::Html { text_ersatz, .. } => assert!(text_ersatz.contains("Nur HTML")),
            andere => panic!("falscher Körper: {andere:?}"),
        }
    }
}
