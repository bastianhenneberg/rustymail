//! Befunde der unabhängigen Prüfung (#11698), jeder als roter Test: Hier gilt
//! etwas als bewiesen, das so nicht dasteht. Grundlage ist immer ein echter
//! Kopf aus `proben/`, an genau einer Stelle verändert.
//!
//! Keiner der Fälle entsteht aus dem, was ein Fremder über Port 25 schreiben
//! kann. Sie widersprechen dem Satz „Jede Abweichung heißt: kein Beweis“ in
//! `stalwart.rs`.

use mail_provenance::{Headers, Schreiber};

const ECHT: &str = include_str!("../proben/echt-shop.eml");

fn beweist(roh: &[u8], domain: &str) -> bool {
    Headers::of(roh).prove_by(Schreiber::Stalwart, "mx.example.org", domain)
}

fn ersetzt(von: &str, zu: &str) -> String {
    assert!(beweist(ECHT.as_bytes(), "shop.example"));
    assert_eq!(ECHT.matches(von).count(), 1, "{von}");
    ECHT.replacen(von, zu, 1)
}

/// Befund 1: `Headers::of` lässt eine Zeile ohne Doppelpunkt still weg. Die
/// drei Felder stehen dann nicht unmittelbar untereinander.
#[test]
fn eine_zeile_die_kein_feld_ist_macht_den_kopf_ungueltig() {
    for vor in ["Received: ", "Authentication-Results: ", "Received-SPF: "] {
        let roh = ersetzt(&format!("\n{vor}"), &format!("\nkein Feld\r\n{vor}"));
        assert!(!beweist(roh.as_bytes(), "shop.example"), "vor {vor}");
    }
}

/// Befund 1, zweite Form: Eine Fortsetzung hinter der weggelassenen Zeile
/// rutscht in das Feld darüber. Das `pass` gehört hier zu keinem Ergebnis.
#[test]
fn eine_fortsetzung_haengt_nicht_am_vorletzten_feld() {
    let roh = ersetzt(
        "\r\n\tdmarc=pass header.from",
        "\r\nkein Feld\r\n\tdmarc=pass header.from",
    );
    assert!(!beweist(roh.as_bytes(), "shop.example"));
}

/// Befund 2: `trim` entfernt jeden Leerraum aus Unicode und Steuerzeichen,
/// nicht nur Leerzeichen und Tab. Ein Feldname besteht nach RFC 5322,
/// Abschnitt 2.2, nur aus sichtbarem ASCII.
#[test]
fn ein_feldname_mit_fremden_leerzeichen_ist_nicht_der_des_servers() {
    for fremd in ["\u{a0}", "\u{2003}", "\u{b}", "\u{c}", "\u{85}"] {
        let roh = ersetzt("\nReceived: ", &format!("\n{fremd}Received{fremd}: "));
        assert!(!beweist(roh.as_bytes(), "shop.example"), "{fremd:?}");
    }
}

/// Befund 2 im Wert: Am Zeilenende verschwinden Zeichen, die an jeder anderen
/// Stelle zur Domain gehören oder die Zeile ungültig machen.
#[test]
fn am_zeilenende_verschwindet_kein_teil_des_werts() {
    for fremd in ["\u{a0}", "\u{3000}", "\u{b}", "\u{85}"] {
        let roh = ersetzt(
            "header.from=shop.example policy",
            &format!("header.from=shop.example{fremd}\r\n\tpolicy"),
        );
        assert!(!beweist(roh.as_bytes(), "shop.example"), "{fremd:?}");
    }
}

/// Befund 3: Aus jedem ungültigen Byte wird U+FFFD, danach sind verschiedene
/// Domains gleich.
#[test]
fn verschiedene_bytes_sind_nicht_dieselbe_domain() {
    let mut roh = ECHT.as_bytes().to_vec();
    let ort = ECHT.find("header.from=shop").unwrap() + "header.from=".len();
    roh[ort] = 0xff;
    let gefragt = String::from_utf8_lossy(b"\xfehop.example");
    assert!(!beweist(&roh, &gefragt));
}

/// Befund 4: `header.from` in Anführungszeichen schreibt Stalwart nie
/// (`push_pvalue`). Wird es doch gelesen, dann samt Escapes: Verglichen wird
/// `a\"b.example`, dasteht `a"b.example`.
#[test]
fn ein_escape_gehoert_nicht_zur_domain() {
    let roh = ersetzt("header.from=shop.example", r#"header.from="a\"b.example""#);
    assert!(!beweist(roh.as_bytes(), r#"a\"b.example"#));
}
