//! Ergänzung aus der Mutationsprobe (#11698): Schutzregeln, die man aus
//! `stalwart.rs` und `Headers::of` entfernen konnte, ohne dass ein Test fiel.
//! Je Fall ein echter Kopf, an einer Stelle verändert. Das Kürzel nennt die
//! Mutation im Bericht.

use mail_provenance::{Headers, Schreiber};

const ECHT: &str = include_str!("../proben/echt-shop.eml");

fn beweist(roh: &str, domain: &str) -> bool {
    Headers::of(roh.as_bytes()).prove_by(Schreiber::Stalwart, "mx.example.org", domain)
}

#[test]
fn jede_schutzregel_wird_gebraucht() {
    assert!(beweist(ECHT, "shop.example"));
    let helo = "spf=pass (mx.example.org: domain of postmaster@out.shop.example";
    let mut offen = Vec::new();
    for (kuerzel, von, zu) in [
        ("S4", "\nReceived-SPF: ", "\nX-Spam-Result: "),
        ("A6", "id 4D1812998000600;", "id ;"),
        ("A7", "id 4D1812998000600;", "id 4D1812998000600 x;"),
        ("L5", "smtp.helo=", "smtp.mailfrom="),
        ("L6", "smtp.mailfrom=", "smtp.helo="),
        ("L12", "smtp.helo=out.shop.example;\r\n\t", "smtp.helo=x;"),
        ("L12", "smtp.helo=out.shop.example;", "smtp.helo=x;\r\n\t"),
        ("K1", helo, "spf=pass (a;b"),
        ("K1", helo, "spf=pass (a=b"),
        ("K2", helo, "spf=pass (a\u{1}b"),
        ("W2", "smtp.helo=out", "smtp.helo=o\u{1}ut"),
        ("W3", "smtp.helo=out.shop.example", "smtp.helo="),
        ("W7", "iprev=pass", "iprev="),
        ("H5", "Received: from ", "Received: of "),
        (
            "O1",
            "\nAuthentication-Results",
            "\n\r\nAuthentication-Results",
        ),
    ] {
        assert_eq!(ECHT.matches(von).count(), 1, "{kuerzel} {von}");
        let roh = ECHT.replacen(von, zu, 1);
        if beweist(&roh, "shop.example") {
            offen.push(kuerzel);
        }
    }
    // S7: Eine leere Domain ist auch dann keine, wenn die Zeile sie nennt.
    let leer = ECHT.replacen("header.from=shop.example", "header.from=\"\"", 1);
    assert_ne!(leer, ECHT);
    if beweist(&leer, "") {
        offen.push("S7");
    }
    assert!(offen.is_empty(), "gilt als bewiesen: {offen:?}");
}
