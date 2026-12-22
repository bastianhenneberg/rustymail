//! Deutsche Wörter für die Aktionen, die wir kennen.
//!
//! Was eine Aktion tut und wie ihre Felder heißen, schreibt der Kanal in sein
//! Manifest, und nanohive reicht es wörtlich weiter. Unser Kanal `mail`
//! (`apps/kanal/channel.toml`, gleich in nanohive-mail) schreibt Englisch.
//!
//! **Übersetzt wird nur, was wörtlich bekannt ist.** Der Schlüssel ist der
//! englische Originaltext selbst, nicht nur der Name der Aktion: Ein Kanal,
//! der sich `mail` nennt und unter `draft` etwas anderes beschreibt, bekäme
//! sonst eine beruhigende deutsche Beschreibung, und ein Mensch entschiede
//! auf einen Text, den nanohive nie gesagt hat. Weicht ein Wort ab, steht
//! nanohives Text da.
//!
//! **Nur für die Anzeige.** Die Prüfsumme rechnet über den Vorschlag, wie
//! nanohive ihn schickt ([`crate::Vorschlag`]); die Übersetzung ändert daran
//! nichts.

/// Eine Aktion, wie sie im Manifest eines Kanals steht, und was wir zeigen.
struct Bekannt {
    kanal: &'static str,
    aktion: &'static str,
    beschreibung: &'static str,
    deutsch_aktion: &'static str,
    deutsch_beschreibung: &'static str,
    /// Name, Beschriftung im Manifest, deutsche Beschriftung.
    felder: &'static [(&'static str, &'static str, &'static str)],
}

const BEKANNT: [Bekannt; 1] = [Bekannt {
    kanal: "mail",
    aktion: "draft",
    beschreibung: "Leaves an answer to the sender in the drafts of the mailbox; a person reads, \
                   changes and sends it there",
    deutsch_aktion: "Antwort entwerfen",
    deutsch_beschreibung: "Legt eine Antwort an den Absender in die Entwürfe des Postfachs. \
                           Dort liest, ändert und verschickt sie ein Mensch.",
    felder: &[("text", "Answer", "Antwort")],
}];

fn bekannt(kanal: &str, aktion: &str) -> impl Iterator<Item = &'static Bekannt> {
    BEKANNT
        .iter()
        .filter(move |eine| eine.kanal == kanal && eine.aktion == aktion)
}

/// Der Name der Aktion. Deutsch nur, wenn auch ihre Beschreibung wörtlich die
/// bekannte ist: Erst die sagt, was sich hinter dem Namen verbirgt.
pub fn aktion<'a>(kanal: &str, aktion: &'a str, beschreibung: &str) -> &'a str {
    bekannt(kanal, aktion)
        .find(|eine| eine.beschreibung == beschreibung)
        .map_or(aktion, |eine| eine.deutsch_aktion)
}

/// Was die Aktion tut.
pub fn beschreibung<'a>(kanal: &str, aktion: &str, beschreibung: &'a str) -> &'a str {
    bekannt(kanal, aktion)
        .find(|eine| eine.beschreibung == beschreibung)
        .map_or(beschreibung, |eine| eine.deutsch_beschreibung)
}

/// Die Beschriftung des Feldes `name`.
pub fn beschriftung<'a>(kanal: &str, aktion: &str, name: &str, beschriftung: &'a str) -> &'a str {
    bekannt(kanal, aktion)
        .flat_map(|eine| eine.felder)
        .find(|(feld, englisch, _)| *feld == name && *englisch == beschriftung)
        .map_or(beschriftung, |(_, _, deutsch)| deutsch)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BESCHREIBUNG: &str = "Leaves an answer to the sender in the drafts of the mailbox; a \
                                person reads, changes and sends it there";

    #[test]
    fn der_kanal_mail_steht_deutsch_da() {
        assert_eq!(aktion("mail", "draft", BESCHREIBUNG), "Antwort entwerfen");
        assert_eq!(
            beschreibung("mail", "draft", BESCHREIBUNG),
            "Legt eine Antwort an den Absender in die Entwürfe des Postfachs. Dort liest, \
             ändert und verschickt sie ein Mensch."
        );
        assert_eq!(beschriftung("mail", "draft", "text", "Answer"), "Antwort");
    }

    /// Weicht auch nur ein Wort ab, zeigt die App nanohives Text.
    #[test]
    fn unbekanntes_bleibt_wie_es_kam() {
        let anders = "Sends the answer right away";
        assert_eq!(aktion("mail", "draft", anders), "draft");
        assert_eq!(beschreibung("mail", "draft", anders), anders);
        assert_eq!(aktion("lager", "draft", BESCHREIBUNG), "draft");
        assert_eq!(beschreibung("lager", "draft", BESCHREIBUNG), BESCHREIBUNG);
        assert_eq!(beschreibung("mail", "send", BESCHREIBUNG), BESCHREIBUNG);
        assert_eq!(beschriftung("mail", "draft", "text", "Answer "), "Answer ");
        assert_eq!(beschriftung("mail", "draft", "note", "Answer"), "Answer");
        assert_eq!(beschriftung("lager", "draft", "text", "Answer"), "Answer");
    }

    /// Die englischen Texte stehen wörtlich im Manifest unseres Kanals. Ändert
    /// es jemand dort, fällt dieser Test, statt dass die App still wieder
    /// Englisch zeigt.
    #[test]
    fn die_texte_stehen_so_im_manifest() {
        let manifest = include_str!("../../../apps/kanal/channel.toml");
        for eine in &BEKANNT {
            assert!(
                manifest.contains(&format!("name = \"{}\"", eine.aktion)),
                "{}",
                eine.aktion
            );
            assert!(
                manifest.contains(&format!("description = \"{}\"", eine.beschreibung)),
                "{}",
                eine.beschreibung
            );
            for (name, englisch, _) in eine.felder {
                assert!(
                    manifest.contains(&format!("name = \"{name}\", label = \"{englisch}\"")),
                    "{name}"
                );
            }
        }
    }
}
