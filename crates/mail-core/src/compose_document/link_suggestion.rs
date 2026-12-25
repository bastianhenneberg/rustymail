//! The link suggestion (#11905): which target a selected text itself names.
//!
//! Whoever selects "www.beispiel.de" or "anna@beispiel.de" and wants a link
//! means exactly that address. The surfaces put the suggestion into the link
//! field, where it can be changed; nothing is linked without confirmation.
//! Therefore: rather no suggestion than a wrong one.

use super::html::link_target;

/// Endings of file names that look like a domain. None of them is a common
/// top-level domain; "rechnung.pdf" is a file, not a web address.
const FILE_ENDINGS: [&str; 28] = [
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "txt", "rtf", "csv",
    "xml", "json", "html", "htm", "ics", "eml", "png", "jpg", "jpeg", "gif", "svg", "webp", "zip",
    "exe", "mp4",
];

/// The complete target if `text` is a web address (with or without `https://`)
/// or a mail address, otherwise `None`. Punctuation around it, as it gets
/// selected along with a sentence, does not count.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn suggest_link(text: &str) -> Option<String> {
    let text = bare(text);
    if text.is_empty() || text.contains(|c: char| c.is_whitespace() || c == super::IMAGE_CHAR) {
        return None;
    }
    if let Some(target) = link_target(text) {
        let (scheme, rest) = target.split_once(':')?;
        let named = match scheme.to_ascii_lowercase().as_str() {
            "mailto" => is_mail_address(rest.split('?').next()?),
            "tel" => rest.contains(|c: char| c.is_ascii_digit()),
            _ => rest
                .trim_start_matches('/')
                .starts_with(char::is_alphanumeric),
        };
        return named.then_some(target);
    }
    if text.contains('@') && !text.contains('/') {
        return is_mail_address(text).then(|| format!("mailto:{text}"));
    }
    let host_and_port = text.split(['/', '?', '#']).next()?;
    let (host, port) = match host_and_port.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host_and_port, None),
    };
    // "javascript:…" and the like do not get past here either.
    if port.is_some_and(|port| port.parse::<u16>().is_err()) || !is_domain(host) {
        return None;
    }
    let lower = host.to_lowercase();
    let ending = lower.rsplit('.').next()?;
    if !lower.starts_with("www.") && FILE_ENDINGS.contains(&ending) {
        return None;
    }
    Some(format!("https://{text}"))
}

/// Without what surrounds an address in a sentence: quotation marks, brackets,
/// the punctuation at the end. A closing bracket stays if it belongs to the
/// address (`…/Rust_(Sprache)`). `\u{22}` is the straight quotation mark.
fn bare(text: &str) -> &str {
    let mut text = text
        .trim()
        .trim_start_matches(['<', '(', '[', '\u{22}', '\'', '„', '“', '»', '«', '‚', '‘']);
    loop {
        let shorter = text.trim_end_matches([
            '.', ',', ';', ':', '!', '?', '…', '>', ']', '\u{22}', '\'', '“', '”', '«', '»', '‘',
            '’',
        ]);
        let shorter = match shorter.strip_suffix(')') {
            Some(inside) if !inside.contains('(') => inside,
            _ => shorter,
        };
        if shorter.len() == text.len() {
            return text;
        }
        text = shorter;
    }
}

fn is_mail_address(text: &str) -> bool {
    let Some((name, domain)) = text.split_once('@') else {
        return false;
    };
    let allowed = |c: char| c.is_alphanumeric() || "!#$%&'*+-/=?^_`{|}~.".contains(c);
    !name.is_empty()
        && name.chars().all(allowed)
        && !name.starts_with('.')
        && !name.ends_with('.')
        && is_domain(domain)
}

/// At least two labels, the last one letters only. Umlauts and other scripts
/// count (IDN); numbers with dots, dates and "z.B" do not.
fn is_domain(text: &str) -> bool {
    let labels: Vec<&str> = text.split('.').collect();
    let label = |label: &&str| {
        !label.is_empty()
            && label.chars().count() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    let Some(ending) = labels.last().filter(|_| labels.len() > 1) else {
        return false;
    };
    let letters = ending.chars().all(char::is_alphabetic) && ending.chars().count() > 1;
    // "Ende.Dann": a missing space after a sentence, not an address.
    let sentence = ending.starts_with(char::is_uppercase) && ending.contains(char::is_lowercase);
    labels.iter().all(label)
        && (letters && !sentence || ending.to_ascii_lowercase().starts_with("xn--"))
}

#[cfg(test)]
mod tests {
    use super::suggest_link;

    fn suggested(text: &str) -> Option<String> {
        suggest_link(text)
    }

    #[test]
    fn web_addresses() {
        for (text, target) in [
            ("www.beispiel.de", "https://www.beispiel.de"),
            ("beispiel.de", "https://beispiel.de"),
            ("Beispiel.DE", "https://Beispiel.DE"),
            ("https://beispiel.de/a?b=c", "https://beispiel.de/a?b=c"),
            ("http://localhost:8080/x", "http://localhost:8080/x"),
            ("beispiel.de:8443/pfad", "https://beispiel.de:8443/pfad"),
            ("beispiel.de/@anna", "https://beispiel.de/@anna"),
            ("sub.beispiel.co.uk#oben", "https://sub.beispiel.co.uk#oben"),
        ] {
            assert_eq!(suggested(text).as_deref(), Some(target), "{text}");
        }
    }

    #[test]
    fn mail_addresses() {
        for (text, target) in [
            ("anna@beispiel.de", "mailto:anna@beispiel.de"),
            (
                "anna.berger+rechnung@mail.beispiel.de",
                "mailto:anna.berger+rechnung@mail.beispiel.de",
            ),
            ("mailto:anna@beispiel.de", "mailto:anna@beispiel.de"),
        ] {
            assert_eq!(suggested(text).as_deref(), Some(target), "{text}");
        }
        for text in [
            "anna@beispiel",
            "@beispiel.de",
            "anna@",
            "a@b@c.de",
            "@anna",
            "mailto:anna",
        ] {
            assert_eq!(suggested(text), None, "{text}");
        }
    }

    #[test]
    fn punctuation_of_the_sentence_does_not_belong_to_it() {
        for (text, target) in [
            ("www.beispiel.de.", "https://www.beispiel.de"),
            (" www.beispiel.de, ", "https://www.beispiel.de"),
            ("(beispiel.de).", "https://beispiel.de"),
            ("„beispiel.de“", "https://beispiel.de"),
            ("<anna@beispiel.de>", "mailto:anna@beispiel.de"),
            ("anna@beispiel.de!", "mailto:anna@beispiel.de"),
            (
                "https://beispiel.de/Rust_(Sprache)",
                "https://beispiel.de/Rust_(Sprache)",
            ),
        ] {
            assert_eq!(suggested(text).as_deref(), Some(target), "{text}");
        }
    }

    #[test]
    fn umlaut_domains() {
        assert_eq!(suggested("müller.de").as_deref(), Some("https://müller.de"));
        assert_eq!(
            suggested("info@müller.de").as_deref(),
            Some("mailto:info@müller.de")
        );
        assert_eq!(suggested("пример.рф").as_deref(), Some("https://пример.рф"));
        assert_eq!(
            suggested("xn--mller-kva.xn--p1ai").as_deref(),
            Some("https://xn--mller-kva.xn--p1ai")
        );
    }

    /// Rather none than a wrong one.
    #[test]
    fn ordinary_text_gets_no_suggestion() {
        for text in [
            "",
            "  ",
            ".",
            "hier klicken",
            "Impressum",
            "www.",
            "www",
            "z.B.",
            "z.B",
            "12.03.2026",
            "1.5",
            "192.168.1.1",
            "Ende.Dann",
            "rechnung.pdf",
            "Bild.JPG",
            "a..de",
            "-a.de",
            "siehe www.beispiel.de",
            "www.beispiel.de und mehr",
            "zeile.de\nzwei.de",
            "javascript:alert(1)",
            "javascript:alert.de",
            "data:text/html,x.de",
            "file:///etc/passwd",
            "https://",
            "https://.",
            "beispiel.de:pfad",
        ] {
            assert_eq!(suggested(text), None, "{text:?}");
        }
    }

    /// The link field takes every suggestion as it is.
    #[test]
    fn a_suggestion_is_a_complete_link() {
        for text in [
            "www.beispiel.de",
            "anna@beispiel.de",
            "müller.de/ä",
            "tel:+4952221234",
        ] {
            let target = suggested(text).expect(text);
            assert_eq!(super::super::complete_link(&target).as_ref(), Some(&target));
        }
    }
}
