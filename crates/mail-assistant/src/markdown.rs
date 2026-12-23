//! Takes Markdown out of what a model wrote (#11819).
//!
//! The instructions ask for plain text, but small models write `**bold**`
//! anyway. All apps show plain text, so the marks go away here, in one
//! place. List items stay as text with "- ".

/// `text` without Markdown marks. Lines stay lines.
pub fn plain_text(text: &str) -> String {
    plain_text_like(text, "")
}

/// Like [`plain_text`], but a mark that the human's own `original` contains
/// is theirs and stays.
pub(crate) fn plain_text_like(text: &str, original: &str) -> String {
    let own = |mark: &str| original.contains(mark);
    let own_line = |start: &str| {
        original
            .lines()
            .any(|line| line.trim_start().starts_with(start))
    };
    let (own_heading, own_star) = (own_line("#"), own_line("* "));
    text.split('\n')
        // A code fence is only a mark; its content stays.
        .filter(|line| own("```") || !line.trim_start().starts_with("```"))
        .map(|line| {
            let mut line = line.to_owned();
            if !own_heading {
                line = without_heading(&line);
            }
            if !own_star {
                line = with_dash(&line);
            }
            for mark in ["**", "__", "*", "`"] {
                if !own(mark) {
                    line = without_pairs(&line, mark);
                }
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `## Title` → `Title`. "#1" and "#hashtag" are not headings.
fn without_heading(line: &str) -> String {
    let start = line.trim_start();
    let rest = start.trim_start_matches('#');
    let level = start.len() - rest.len();
    if (1..=6).contains(&level) && rest.starts_with(' ') {
        rest.trim_start().to_owned()
    } else {
        line.to_owned()
    }
}

/// `* item` → `- item`, with its indentation.
fn with_dash(line: &str) -> String {
    let start = line.trim_start();
    match start.strip_prefix("* ") {
        Some(item) => format!("{}- {item}", &line[..line.len() - start.len()]),
        None => line.to_owned(),
    }
}

/// Removes `mark` where it encloses text: it opens before a character and
/// not inside a word, and closes after a character. "3 * 4" and
/// "snake__case" stay.
fn without_pairs(line: &str, mark: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find(mark) {
        let (before, after) = (&rest[..open], &rest[open + mark.len()..]);
        let last = before
            .chars()
            .next_back()
            .or_else(|| out.chars().next_back());
        let opens = !last.is_some_and(char::is_alphanumeric)
            && after.chars().next().is_some_and(|c| !c.is_whitespace());
        let close = opens.then(|| closing(after, mark)).flatten();
        out.push_str(before);
        match close {
            Some(close) => {
                out.push_str(&after[..close]);
                rest = &after[close + mark.len()..];
            }
            None => {
                out.push_str(mark);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn closing(after: &str, mark: &str) -> Option<usize> {
    after.match_indices(mark).map(|(at, _)| at).find(|at| {
        let inside = after[..*at].chars().next_back();
        let behind = after[at + mark.len()..].chars().next();
        inside.is_some_and(|c| !c.is_whitespace()) && !behind.is_some_and(char::is_alphanumeric)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_go_text_and_lists_stay() {
        for (markdown, plain) in [
            (
                "**Eva Klein** bietet **4 Fenster** an.",
                "Eva Klein bietet 4 Fenster an.",
            ),
            ("**Frist:** 15. Januar", "Frist: 15. Januar"),
            (
                "__wichtig__ und *kursiv* und `code`",
                "wichtig und kursiv und code",
            ),
            (
                "## Offen\n- Termin\n* Preis\n  * netto",
                "Offen\n- Termin\n- Preis\n  - netto",
            ),
            ("***beides***", "beides"),
            ("```\nText\n```", "Text"),
        ] {
            assert_eq!(plain_text(markdown), plain);
        }
    }

    #[test]
    fn what_is_not_markdown_stays() {
        for text in [
            "3 * 4 * 5 = 60",
            "2 ** 3",
            "snake__case__name",
            "Ticket #1 und #hashtag",
            "#1",
            "Preis* zzgl. Porto",
            "[Datum] oder [Betrag]",
            "a_b_c und info_x@beispiel.example",
        ] {
            assert_eq!(plain_text(text), text);
        }
    }

    #[test]
    fn the_humans_own_marks_stay() {
        assert_eq!(
            plain_text_like("**Achtung** neu", "**Achtung** new"),
            "**Achtung** neu"
        );
        assert_eq!(plain_text_like("# Titel", "# titel"), "# Titel");
        assert_eq!(
            plain_text_like("**Achtung** neu", "Achtung neu"),
            "Achtung neu"
        );
    }
}
