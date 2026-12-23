//! Message-Ids and reply prefixes as they appear in headers.

/// `<abc@example.com>` → `abc@example.com`.
///
/// The angle brackets belong to the header syntax, not to the id. Whoever
/// leaves them in will at some point compare `<a@b>` with `a@b` and find
/// nothing — that is the bug that splits threads for no reason.
pub fn clean_id(raw_data: &str) -> String {
    raw_data
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim()
        .to_owned()
}

/// Does the subject carry a reply or forward prefix?
pub fn is_reply(subject: &str) -> bool {
    prefix_len(subject.trim_start()) > 0
}

/// Length of a leading reply prefix in bytes, or 0.
///
/// German prefixes are included: in a German mailbox `AW:` is more common
/// than `Re:`, and `WG:` is the forward. A client that only knows `Re:`
/// tears every other thread apart here.
pub fn prefix_len(rest: &str) -> usize {
    const PREFIXES: &[&str] = &[
        "re:",
        "aw:",
        "antw:",
        "antwort:",
        "fwd:",
        "fw:",
        "wg:",
        "weitergeleitet:",
        "sv:",
        "vs:",
    ];

    let lower = rest.to_lowercase();
    for prefix in PREFIXES {
        if lower.starts_with(prefix) {
            return prefix.len();
        }
        // `Re[2]:` and `Re(2):` come from Outlook and some webmailers.
        if let Some(body) = prefix.strip_suffix(':') {
            for (open, closed) in [('[', ']'), ('(', ')')] {
                let begin = format!("{body}{open}");
                if lower.starts_with(&begin)
                    && let Some(end) = lower[begin.len()..].find(closed)
                {
                    let until = begin.len() + end + 1;
                    if lower[until..].starts_with(':') {
                        return until + 1;
                    }
                }
            }
        }
    }
    0
}
