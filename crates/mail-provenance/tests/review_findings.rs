//! Findings of the independent review (#11698), each as a red test: here
//! something counts as proven that does not stand there like that. The basis is
//! always a real header from `samples/`, changed in exactly one place.
//!
//! None of the cases arises from what a stranger can write over port 25. They
//! contradict the sentence "Every deviation means: no proof" in `stalwart.rs`.

use mail_provenance::{Headers, Writer};

const REAL: &str = include_str!("../samples/real-shop.eml");

fn proves(raw: &[u8], domain: &str) -> bool {
    Headers::of(raw).prove_by(Writer::Stalwart, "mx.example.org", domain)
}

fn replaced(from: &str, to: &str) -> String {
    assert!(proves(REAL.as_bytes(), "shop.example"));
    assert_eq!(REAL.matches(from).count(), 1, "{from}");
    REAL.replacen(from, to, 1)
}

/// Finding 1: `Headers::of` silently drops a line without a colon. The three
/// fields then do not stand directly one below the other.
#[test]
fn a_line_that_is_no_field_invalidates_the_header() {
    for before in ["Received: ", "Authentication-Results: ", "Received-SPF: "] {
        let raw = replaced(&format!("\n{before}"), &format!("\nno field\r\n{before}"));
        assert!(!proves(raw.as_bytes(), "shop.example"), "before {before}");
    }
}

/// Finding 1, second form: a continuation after the dropped line slides into
/// the field above. The `pass` here belongs to no result.
#[test]
fn a_continuation_does_not_hang_on_the_second_to_last_field() {
    let raw = replaced(
        "\r\n\tdmarc=pass header.from",
        "\r\nno field\r\n\tdmarc=pass header.from",
    );
    assert!(!proves(raw.as_bytes(), "shop.example"));
}

/// Finding 2: `trim` removes every Unicode whitespace and control character,
/// not only space and tab. After RFC 5322, section 2.2, a field name consists
/// only of visible ASCII.
#[test]
fn a_field_name_with_foreign_spaces_is_not_the_server_one() {
    for foreign in ["\u{a0}", "\u{2003}", "\u{b}", "\u{c}", "\u{85}"] {
        let raw = replaced("\nReceived: ", &format!("\n{foreign}Received{foreign}: "));
        assert!(!proves(raw.as_bytes(), "shop.example"), "{foreign:?}");
    }
}

/// Finding 2 in the value: at the end of a line, characters disappear that
/// anywhere else belong to the domain or invalidate the line.
#[test]
fn no_part_of_the_value_disappears_at_the_end_of_a_line() {
    for foreign in ["\u{a0}", "\u{3000}", "\u{b}", "\u{85}"] {
        let raw = replaced(
            "header.from=shop.example policy",
            &format!("header.from=shop.example{foreign}\r\n\tpolicy"),
        );
        assert!(!proves(raw.as_bytes(), "shop.example"), "{foreign:?}");
    }
}

/// Finding 3: every invalid byte becomes U+FFFD, after which different domains
/// are equal.
#[test]
fn different_bytes_are_not_the_same_domain() {
    let mut raw = REAL.as_bytes().to_vec();
    let at = REAL.find("header.from=shop").unwrap() + "header.from=".len();
    raw[at] = 0xff;
    let asked = String::from_utf8_lossy(b"\xfehop.example");
    assert!(!proves(&raw, &asked));
}

/// Finding 4: Stalwart never writes `header.from` in quotes (`push_pvalue`).
/// If it is read anyway, then with its escapes: compared is `a\"b.example`,
/// what stands there is `a"b.example`.
#[test]
fn an_escape_does_not_belong_to_the_domain() {
    let raw = replaced("header.from=shop.example", r#"header.from="a\"b.example""#);
    assert!(!proves(raw.as_bytes(), r#"a\"b.example"#));
}
