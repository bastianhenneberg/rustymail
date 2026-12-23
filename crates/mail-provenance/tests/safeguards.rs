//! Addition from the mutation test (#11698): safeguards that could be removed
//! from `stalwart.rs` and `Headers::of` without a test failing. Per case a real
//! header, changed in one place. The tag names the mutation in the report.

use mail_provenance::{Headers, Writer};

const REAL: &str = include_str!("../samples/real-shop.eml");

fn proves(raw: &str, domain: &str) -> bool {
    Headers::of(raw.as_bytes()).prove_by(Writer::Stalwart, "mx.example.org", domain)
}

#[test]
fn every_safeguard_is_needed() {
    assert!(proves(REAL, "shop.example"));
    let helo = "spf=pass (mx.example.org: domain of postmaster@out.shop.example";
    let mut open = Vec::new();
    for (tag, from, to) in [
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
        assert_eq!(REAL.matches(from).count(), 1, "{tag} {from}");
        let raw = REAL.replacen(from, to, 1);
        if proves(&raw, "shop.example") {
            open.push(tag);
        }
    }
    // S7: an empty domain is none, even when the line names it.
    let empty = REAL.replacen("header.from=shop.example", "header.from=\"\"", 1);
    assert_ne!(empty, REAL);
    if proves(&empty, "") {
        open.push("S7");
    }
    assert!(open.is_empty(), "counts as proven: {open:?}");
}
