//! Message-Ids und Antwortpräfixe, wie sie in Kopfzeilen stehen.

/// `<abc@example.com>` → `abc@example.com`.
///
/// Die spitzen Klammern gehören zur Kopfzeilensyntax, nicht zur Kennung. Wer
/// sie stehen lässt, vergleicht irgendwann `<a@b>` mit `a@b` und findet
/// nichts — das ist der Fehler, der Gespräche grundlos aufspaltet.
pub fn clean_id(raw_data: &str) -> String {
    raw_data
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim()
        .to_owned()
}

/// Trägt der Betreff ein Antwort- oder Weiterleitungspräfix?
pub fn is_reply(subject: &str) -> bool {
    prefix_len(subject.trim_start()) > 0
}

/// Länge eines führenden Antwortpräfixes in Bytes, oder 0.
///
/// Deutsche Präfixe gehören dazu: In einem deutschen Postfach ist `AW:`
/// häufiger als `Re:`, und `WG:` ist die Weiterleitung. Ein Client, der nur
/// `Re:` kennt, zerreisst hier jeden zweiten Strang.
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
        // `Re[2]:` und `Re(2):` kommen von Outlook und einigen Webmailern.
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
