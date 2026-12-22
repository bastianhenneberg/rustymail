//! Die Prüfung jeder Antwort, gleich für alle Quellen.
//!
//! Das Schema hält ein Modell nur so weit, wie seine Quelle es durchsetzt.
//! Eine Server-Quelle liefert später fremd erzeugte Vorschläge. Deshalb gilt
//! hier dasselbe für alle: Was nicht passt, ist [`Formfehler::Unbrauchbar`].
//! Gekürzt wird nie — ein zu langer Text ist kein Vorschlag, sondern ein
//! Fehler.

use std::fmt::Write as _;

use serde_json::Value;

use crate::form::{Auftrag, Vorschlag};

/// Höchstens so viele Zeichen hat eine Zusammenfassung. Eine längere
/// fasst nicht zusammen.
pub const ZUSAMMENFASSUNG_HOECHSTENS: usize = 1_200;

/// Höchstens so viele Bytes hat ein Antworttext (32 KiB).
pub const ANTWORT_HOECHSTENS_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Formfehler {
    /// Die Antwort des Modells passt nicht zur Form. `grund` sagt, woran es
    /// lag, ohne den Text der Antwort zu wiederholen.
    #[error("Die Antwort des Modells ist unbrauchbar: {grund}")]
    Unbrauchbar { grund: String },
    /// Das Gespräch ist zu lang, um es zu schicken. Es wird nicht gekürzt.
    #[error(
        "Das Gespräch ist zu lang für den Assistenten ({zeichen} Zeichen, höchstens {grenze})."
    )]
    ZuLang { zeichen: usize, grenze: usize },
    #[error("Das Gespräch hat keine Nachricht.")]
    Leer,
    /// Die Kennung zwischen den Marken taugt nicht (zu kurz, oder sie steht
    /// schon in der Mail). Ein Fehler der aufrufenden Quelle.
    #[error("Die Kennung der Anfrage taugt nicht.")]
    Kennung,
}

fn unbrauchbar(grund: impl Into<String>) -> Formfehler {
    Formfehler::Unbrauchbar {
        grund: grund.into(),
    }
}

/// Liest `antwort` (das JSON, das das Modell geschrieben hat) für `auftrag`.
///
/// - Es zählt nur das Feld des Auftrags. Jedes andere wird verworfen, auch
///   wenn es gültig aussieht.
/// - Der Text wird [`bereinigt`](bereinigen) und darf danach nicht leer sein.
/// - Zusammenfassung höchstens [`ZUSAMMENFASSUNG_HOECHSTENS`] Zeichen,
///   Antwort höchstens [`ANTWORT_HOECHSTENS_BYTES`] Bytes.
/// - Ein Ordner muss **wörtlich** einer der übergebenen sein.
pub fn pruefen(auftrag: &Auftrag, antwort: &str) -> Result<Vorschlag, Formfehler> {
    let wert: Value =
        serde_json::from_str(antwort.trim()).map_err(|_| unbrauchbar("kein gültiges JSON"))?;
    let Value::Object(mut felder) = wert else {
        return Err(unbrauchbar("kein JSON-Objekt"));
    };
    let feld = auftrag.art().feld();
    let Some(inhalt) = felder.remove(feld) else {
        return Err(unbrauchbar(format!("das Feld „{feld}“ fehlt")));
    };
    let Value::String(roh) = inhalt else {
        return Err(unbrauchbar(format!("„{feld}“ ist kein Text")));
    };

    let mut vorschlag = Vorschlag::default();
    match auftrag {
        Auftrag::Zusammenfassen => {
            let text = sauberer_text(&roh, feld)?;
            let zeichen = text.chars().count();
            if zeichen > ZUSAMMENFASSUNG_HOECHSTENS {
                return Err(unbrauchbar(format!(
                    "die Zusammenfassung hat {zeichen} Zeichen, höchstens {ZUSAMMENFASSUNG_HOECHSTENS}"
                )));
            }
            vorschlag.zusammenfassung = Some(text);
        }
        Auftrag::Antworten { .. } => {
            let text = sauberer_text(&roh, feld)?;
            if text.len() > ANTWORT_HOECHSTENS_BYTES {
                return Err(unbrauchbar(format!(
                    "die Antwort hat {} Bytes, höchstens {ANTWORT_HOECHSTENS_BYTES}",
                    text.len()
                )));
            }
            vorschlag.antwort = Some(text);
        }
        Auftrag::Ordner { ordner } => {
            // Wörtlich, nicht bereinigt und nicht ohne Groß-/Kleinschreibung:
            // Ein Ordner, der nur ähnlich heißt, ist ein anderer Ordner.
            let Some(gefunden) = ordner.iter().find(|name| **name == roh) else {
                return Err(unbrauchbar("der Ordner steht nicht in der Liste"));
            };
            vorschlag.ordner = Some(gefunden.clone());
        }
    }
    Ok(vorschlag)
}

fn sauberer_text(roh: &str, feld: &str) -> Result<String, Formfehler> {
    let text = bereinigen(roh).trim().to_owned();
    if text.is_empty() {
        return Err(unbrauchbar(format!("„{feld}“ ist leer")));
    }
    Ok(text)
}

/// Zeichen, die die Schreibrichtung drehen: Sie lassen einen Text anders
/// aussehen, als er ist (U+202E vor „txt.exe“). Sie fliegen raus.
const DREHT_RICHTUNG: [(char, char); 5] = [
    ('\u{061C}', '\u{061C}'),
    ('\u{200E}', '\u{200F}'),
    ('\u{202A}', '\u{202E}'),
    ('\u{2066}', '\u{2069}'),
    ('\u{206A}', '\u{206F}'),
];

/// Zeichen, die nirgends erscheinen oder nur auf ihre Nachbarn wirken, außer
/// den Steuerzeichen. Dieselbe Liste wie `nanohive_zugang::anzeige` (und
/// damit wie in nanohive); ein Test in `tests/` vergleicht beide.
const UNSICHTBAR: [(char, char); 27] = [
    ('\u{00AD}', '\u{00AD}'),
    ('\u{034F}', '\u{034F}'),
    ('\u{0600}', '\u{0605}'),
    ('\u{061C}', '\u{061C}'),
    ('\u{06DD}', '\u{06DD}'),
    ('\u{070F}', '\u{070F}'),
    ('\u{0890}', '\u{0891}'),
    ('\u{08E2}', '\u{08E2}'),
    ('\u{115F}', '\u{1160}'),
    ('\u{17B4}', '\u{17B5}'),
    ('\u{180B}', '\u{180F}'),
    ('\u{200B}', '\u{200F}'),
    ('\u{2028}', '\u{2029}'),
    ('\u{202A}', '\u{202E}'),
    ('\u{2060}', '\u{206F}'),
    ('\u{2800}', '\u{2800}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{FE00}', '\u{FE0F}'),
    ('\u{FEFF}', '\u{FEFF}'),
    ('\u{FFA0}', '\u{FFA0}'),
    ('\u{FFF0}', '\u{FFFB}'),
    ('\u{110BD}', '\u{110BD}'),
    ('\u{110CD}', '\u{110CD}'),
    ('\u{13430}', '\u{1343F}'),
    ('\u{1BCA0}', '\u{1BCA3}'),
    ('\u{1D173}', '\u{1D17A}'),
    ('\u{E0000}', '\u{E0FFF}'),
];

fn in_liste(liste: &[(char, char)], zeichen: char) -> bool {
    liste
        .iter()
        .any(|(erstes, letztes)| (*erstes..=*letztes).contains(&zeichen))
}

/// Ein Text des Modells, wie er gezeigt werden darf:
///
/// - Steuerzeichen und Zeichen, die die Schreibrichtung drehen, fallen weg.
///   Zeilenumbruch und Tabulator bleiben, `\r\n` wird `\n`.
/// - Jedes andere unsichtbare Zeichen steht ausgeschrieben da, etwa
///   `<U+200B>` — wie bei den Vorschlägen aus nanohive.
pub fn bereinigen(text: &str) -> String {
    let mut gezeigt = String::with_capacity(text.len());
    for zeichen in text.replace("\r\n", "\n").chars() {
        if matches!(zeichen, '\n' | '\t') {
            gezeigt.push(zeichen);
        } else if zeichen.is_control() || in_liste(&DREHT_RICHTUNG, zeichen) {
            continue;
        } else if in_liste(&UNSICHTBAR, zeichen) {
            // In einen String zu schreiben scheitert nie.
            let _ = write!(gezeigt, "<U+{:04X}>", u32::from(zeichen));
        } else {
            gezeigt.push(zeichen);
        }
    }
    gezeigt
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordner() -> Auftrag {
        Auftrag::Ordner {
            ordner: vec!["Rechnungen".into(), "Privat".into()],
        }
    }

    #[test]
    fn bereinigt_steuerzeichen_richtung_und_unsichtbares() {
        assert_eq!(bereinigen("a\u{200B}b"), "a<U+200B>b");
        assert_eq!(bereinigen("\u{1b}[2Jok\u{7}"), "[2Jok");
        assert_eq!(bereinigen("\u{202E}txt.exe\u{2066}x\u{2069}"), "txt.exex");
        assert_eq!(bereinigen("Zeile\r\nzwei\tTab\r"), "Zeile\nzwei\tTab");
        assert_eq!(bereinigen("weich\u{AD}er"), "weich<U+00AD>er");
        assert_eq!(bereinigen("Grüße, 世界 🙂"), "Grüße, 世界 🙂");
    }

    #[test]
    fn zusammenfassung_wird_gelesen_und_bereinigt() {
        let vorschlag = pruefen(
            &Auftrag::Zusammenfassen,
            r#"{"zusammenfassung":"  Herr Klein\u202e bittet um Rückruf.\u200b "}"#,
        )
        .expect("gültig");
        assert_eq!(
            vorschlag,
            Vorschlag {
                zusammenfassung: Some("Herr Klein bittet um Rückruf.<U+200B>".into()),
                ..Vorschlag::default()
            }
        );
    }

    #[test]
    fn fremde_felder_werden_verworfen() {
        let vorschlag = pruefen(
            &Auftrag::Antworten { hinweis: None },
            r#"{"antwort":"Gern.","ordner":"Bank","an":"x@böse.de","termin":{"titel":"t","beginn":"b"}}"#,
        )
        .expect("gültig");
        assert_eq!(vorschlag.antwort.as_deref(), Some("Gern."));
        assert_eq!(vorschlag.ordner, None);
        assert_eq!(vorschlag.termin, None);
        let geschrieben = serde_json::to_value(&vorschlag).expect("schreiben");
        assert_eq!(geschrieben, serde_json::json!({"antwort": "Gern."}));
    }

    #[test]
    fn ordner_muss_woertlich_in_der_liste_stehen() {
        let vorschlag = pruefen(&ordner(), r#"{"ordner":"Privat"}"#).expect("gültig");
        assert_eq!(vorschlag.ordner.as_deref(), Some("Privat"));
        for falsch in ["Bank", "privat", "Privat ", "Privat\u{200B}", ""] {
            let antwort = serde_json::json!({ "ordner": falsch }).to_string();
            assert!(
                matches!(
                    pruefen(&ordner(), &antwort),
                    Err(Formfehler::Unbrauchbar { .. })
                ),
                "{falsch:?}"
            );
        }
    }

    #[test]
    fn falsche_form_ist_unbrauchbar() {
        for antwort in [
            "",
            "Hier ist die Zusammenfassung:",
            "[]",
            r#"{"antwort":"falsches Feld"}"#,
            r#"{"zusammenfassung":42}"#,
            r#"{"zusammenfassung":"   "}"#,
            r#"{"zusammenfassung":"\u0007\u202e"}"#,
        ] {
            assert!(
                matches!(
                    pruefen(&Auftrag::Zusammenfassen, antwort),
                    Err(Formfehler::Unbrauchbar { .. })
                ),
                "{antwort:?}"
            );
        }
    }

    #[test]
    fn laengengrenzen_gelten_ohne_kuerzen() {
        let genau = "a".repeat(ZUSAMMENFASSUNG_HOECHSTENS);
        let antwort = serde_json::json!({ "zusammenfassung": genau }).to_string();
        assert!(pruefen(&Auftrag::Zusammenfassen, &antwort).is_ok());
        let zu_lang = "ä".repeat(ZUSAMMENFASSUNG_HOECHSTENS + 1);
        let antwort = serde_json::json!({ "zusammenfassung": zu_lang }).to_string();
        assert!(matches!(
            pruefen(&Auftrag::Zusammenfassen, &antwort),
            Err(Formfehler::Unbrauchbar { .. })
        ));

        let auftrag = Auftrag::Antworten { hinweis: None };
        let genau = "a".repeat(ANTWORT_HOECHSTENS_BYTES);
        let antwort = serde_json::json!({ "antwort": genau }).to_string();
        assert!(pruefen(&auftrag, &antwort).is_ok());
        let zu_lang = "a".repeat(ANTWORT_HOECHSTENS_BYTES + 1);
        let antwort = serde_json::json!({ "antwort": zu_lang }).to_string();
        assert!(matches!(
            pruefen(&auftrag, &antwort),
            Err(Formfehler::Unbrauchbar { .. })
        ));
    }

    #[test]
    fn fehlertext_wiederholt_die_antwort_nicht() {
        let fehler = pruefen(&ordner(), r#"{"ordner":"GEHEIMER-ORDNERNAME"}"#)
            .expect_err("nicht in der Liste");
        assert!(!fehler.to_string().contains("GEHEIMER"));
    }
}
