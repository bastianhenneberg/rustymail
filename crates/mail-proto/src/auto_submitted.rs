//! `Auto-Submitted` (RFC 3834 §5): whether a program sent a mail, and as what.

/// What a mail without the field counts as; the RFC's own word for "a person
/// sent this".
pub const NOT_AUTO_SUBMITTED: &str = "no";

/// The keyword from the value of the field, lowercase: `auto-replied` for an
/// answer such as an out-of-office notice, `auto-generated` for a system mail,
/// or whatever else stands there. `None`: the mail has no such field.
///
/// Parameters and comments fall away: `Auto-Generated (cron); owner-email=…`
/// is `auto-generated`.
pub fn keyword(value: Option<&str>) -> String {
    let value = after_comments(value.unwrap_or_default());
    let end = value
        .find(|ch: char| ch.is_whitespace() || matches!(ch, ';' | '('))
        .unwrap_or(value.len());
    match &value[..end] {
        "" => NOT_AUTO_SUBMITTED.to_owned(),
        word => word.to_ascii_lowercase(),
    }
}

/// `text` without the blanks and comments it starts with. Comments nest, and a
/// backslash takes the next character as it is (RFC 5322 §3.2.2).
fn after_comments(text: &str) -> &str {
    let mut rest = text.trim_start();
    while rest.starts_with('(') {
        let mut depth = 0u32;
        let mut escaped = false;
        let end = rest.char_indices().find_map(|(index, ch)| {
            match ch {
                _ if escaped => {
                    escaped = false;
                    return None;
                }
                '\\' => escaped = true,
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(index + 1)
        });
        rest = end.map_or("", |end| rest[end..].trim_start());
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_keyword_is_kept() {
        for (value, expected) in [
            ("auto-replied", "auto-replied"),
            (" Auto-Replied\r\n", "auto-replied"),
            (
                "AUTO-GENERATED (cron) ; owner-email=\"a@b.example\"",
                "auto-generated",
            ),
            ("auto-notified;x=y", "auto-notified"),
            ("(a (nested) \\) one) auto-replied", "auto-replied"),
            ("(one) (two)\r\n\tauto-replied", "auto-replied"),
            ("no", "no"),
            ("No (a person)", "no"),
            // Nothing readable in it: as if the field were missing.
            ("", "no"),
            ("(never closed auto-replied", "no"),
            ("; x=y", "no"),
        ] {
            assert_eq!(keyword(Some(value)), expected, "{value:?}");
        }
        assert_eq!(keyword(None), "no");
    }
}
