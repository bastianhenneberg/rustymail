//! Message-Ids und Antwortpräfixe, wie sie in Kopfzeilen stehen.

/// `<abc@example.com>` → `abc@example.com`.
///
/// Die spitzen Klammern gehören zur Kopfzeilensyntax, nicht zur Kennung. Wer
/// sie stehen lässt, vergleicht irgendwann `<a@b>` mit `a@b` und findet
/// nichts — das ist der Fehler, der Gespräche grundlos aufspaltet.
pub fn saeubere_id(rohdaten: &str) -> String {
    rohdaten
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim()
        .to_owned()
}

/// Trägt der Betreff ein Antwort- oder Weiterleitungspräfix?
pub fn ist_antwort(betreff: &str) -> bool {
    praefix_laenge(betreff.trim_start()) > 0
}

/// Länge eines führenden Antwortpräfixes in Bytes, oder 0.
///
/// Deutsche Präfixe gehören dazu: In einem deutschen Postfach ist `AW:`
/// häufiger als `Re:`, und `WG:` ist die Weiterleitung. Ein Client, der nur
/// `Re:` kennt, zerreisst hier jeden zweiten Strang.
pub fn praefix_laenge(rest: &str) -> usize {
    const PRAEFIXE: &[&str] = &[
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

    let klein = rest.to_lowercase();
    for praefix in PRAEFIXE {
        if klein.starts_with(praefix) {
            return praefix.len();
        }
        // `Re[2]:` und `Re(2):` kommen von Outlook und einigen Webmailern.
        if let Some(rumpf) = praefix.strip_suffix(':') {
            for (auf, zu) in [('[', ']'), ('(', ')')] {
                let beginn = format!("{rumpf}{auf}");
                if klein.starts_with(&beginn)
                    && let Some(ende) = klein[beginn.len()..].find(zu)
                {
                    let bis = beginn.len() + ende + 1;
                    if klein[bis..].starts_with(':') {
                        return bis + 1;
                    }
                }
            }
        }
    }
    0
}
