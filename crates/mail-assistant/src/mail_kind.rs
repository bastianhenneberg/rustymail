//! What kind of mail it is, and what follows from that for the folder.
//!
//! qwen3:8b names the kind correctly almost every time and still files an
//! application under "Mandanten" or an electricity bill under "Bank"
//! (25.12.2026, #11989). Telling it the right folder for each kind in the
//! prompt mended one mail and broke another. So the model names the kind,
//! and where the kind settles the folder, [`settled_folder`] picks it.

use crate::schema::NO_FOLDER;

/// Where mail of one kind goes.
enum Place {
    /// A folder made for it, otherwise none: rather nowhere than wrong.
    OwnOrNone(&'static [&'static str]),
    /// The same, and the word may stand among others: "Meine Newsletter". A
    /// word has to begin with it: "Bewerbungen" contains "werbung".
    NamedOrNone(&'static [&'static str]),
    /// A folder made for it, otherwise the one the model chose: it may
    /// belong in one whose name does not say so ("Finanzen").
    OwnOrChosen(&'static [&'static str]),
    /// The one the model chose.
    Chosen,
}

struct Kind {
    /// What the model writes.
    name: &'static str,
    /// What belongs to it, for the prompt.
    meaning: &'static str,
    place: Place,
}

// i18n: keep-start — part of the prompt, and what people call such folders,
// in both languages
const KINDS: [Kind; 15] = [
    Kind {
        name: "Werbung",
        meaning: "Newsletter, Rabatte und Aktionen, Einladungen zu Webinaren, Umfragen",
        place: Place::NamedOrNone(&["newsletter", "werbung", "advertising"]),
    },
    Kind {
        name: "Verkaufsversuch",
        meaning: "ein Fremder bietet ungefragt seine Leistung oder Software an, oft mit der Bitte um ein Gespräch",
        place: Place::OwnOrNone(&[]),
    },
    Kind {
        name: "Paket",
        meaning: "eine Sendung oder Bestellung ist unterwegs, angekommen oder abzuholen",
        place: Place::OwnOrNone(&[
            "paket",
            "pakete",
            "bestellung",
            "bestellungen",
            "sendungen",
            "parcels",
            "packages",
            "orders",
        ]),
    },
    Kind {
        name: "Bewerbung",
        meaning: "jemand sucht für sich eine Stelle, eine Ausbildung oder ein Praktikum",
        place: Place::OwnOrNone(&[
            "bewerbung",
            "bewerbungen",
            "bewerber",
            "applications",
            "applicants",
            "jobs",
        ]),
    },
    Kind {
        name: "Anfrage",
        meaning: "ein neuer Kunde braucht etwas und fragt nach Preis, Termin oder Hilfe",
        place: Place::Chosen,
    },
    Kind {
        name: "Zusammenarbeit",
        meaning: "laufende Arbeit, ein Vorhaben, Ware oder Termine, von Kollegen, Lieferanten oder Kunden",
        place: Place::Chosen,
    },
    Kind {
        name: "Rechnung",
        meaning: "ein Unternehmen verlangt Geld: Rechnung, Abrechnung, Mahnung",
        place: Place::OwnOrChosen(&[
            "rechnung",
            "rechnungen",
            "belege",
            "buchhaltung",
            "invoices",
            "receipts",
            "bills",
        ]),
    },
    Kind {
        name: "Bank",
        meaning: "eine Bank schreibt zum Bankkonto, ein Kontoauszug, eine Kreditkarte",
        place: Place::OwnOrChosen(&[
            "bank",
            "banken",
            "konto",
            "konten",
            "kontoauszug",
            "kontoauszüge",
            "banking",
            "statements",
        ]),
    },
    Kind {
        name: "Reise",
        meaning: "eine gebuchte Reise, Fahrkarte oder Unterkunft",
        place: Place::OwnOrChosen(&["reise", "reisen", "urlaub", "travel", "trips"]),
    },
    Kind {
        name: "Meldung",
        meaning: "ein Programm meldet etwas zum Benutzerkonto: Code, Anmeldung, Passwort",
        place: Place::OwnOrNone(&[]),
    },
    Kind {
        name: "Behörde",
        meaning: "ein Amt, ein Gericht oder das Finanzamt schreibt",
        place: Place::Chosen,
    },
    Kind {
        name: "Versicherung",
        meaning: "eine Versicherung schreibt, auch zum Beitrag",
        place: Place::Chosen,
    },
    Kind {
        name: "Vertrag",
        meaning: "ein Vertrag zum Lesen oder Unterschreiben",
        place: Place::Chosen,
    },
    Kind {
        name: "Persönlich",
        meaning: "Familie oder Freunde schreiben privat, auch mit einer Bitte",
        place: Place::Chosen,
    },
    Kind {
        name: "Anderes",
        meaning: "alles Übrige",
        place: Place::Chosen,
    },
];
// i18n: keep-end

pub(crate) fn kind_names() -> Vec<&'static str> {
    KINDS.iter().map(|kind| kind.name).collect()
}

/// One line per kind.
pub(crate) fn kinds_for_prompt() -> String {
    KINDS
        .iter()
        .map(|kind| format!("- „{}“: {}", kind.name, kind.meaning)) // i18n: keep — part of the prompt
        .collect::<Vec<_>>()
        .join("\n")
}

/// The folder that follows from the kind, [`NO_FOLDER`] for "none fits".
/// `None` if the kind leaves it to the model or is not one of ours.
pub(crate) fn settled_folder<'a>(kind: &str, folder: &'a [String]) -> Option<&'a str> {
    let kind = KINDS.iter().find(|known| known.name == kind)?;
    match kind.place {
        Place::OwnOrNone(names) => Some(own_folder(folder, names).unwrap_or(NO_FOLDER)),
        Place::NamedOrNone(names) => {
            let named = |path: &&String| {
                let own = own_name(path);
                own.split(|c: char| !c.is_alphanumeric())
                    .any(|word| names.iter().any(|name| word.starts_with(name)))
            };
            Some(folder.iter().find(named).map_or(NO_FOLDER, String::as_str))
        }
        Place::OwnOrChosen(names) => own_folder(folder, names),
        Place::Chosen => None,
    }
}

/// The folder made for one kind of mail. Its whole name has to say so
/// ("Bank", "Bank & Konto", "Belege 2026"), not the one above it:
/// "Kunden / Bank Nord" is a customer and "Datenbank" no bank.
fn own_folder<'a>(folder: &'a [String], names: &[&str]) -> Option<&'a str> {
    let says_so = |path: &&String| {
        let own = own_name(path);
        let mut words = own
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !matches!(*word, "" | "und" | "and")) // i18n: keep — compared, not shown
            .filter(|word| !word.chars().all(|c| c.is_ascii_digit()))
            .peekable();
        words.peek().is_some() && words.all(|word| names.contains(&word))
    };
    folder.iter().find(says_so).map(String::as_str)
}

/// The name without the folders above it, in lower case.
fn own_name(path: &str) -> String {
    path.rsplit(" / ").next().unwrap_or(path).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled(kind: &str, folder: &[&str]) -> Option<String> {
        let folder: Vec<String> = folder.iter().map(|name| (*name).to_owned()).collect();
        settled_folder(kind, &folder).map(str::to_owned)
    }

    #[test]
    fn a_folder_of_its_own_wins() {
        for (kind, folder) in [
            ("Werbung", "Privat / Newsletter"),
            ("Werbung", "Meine Newsletter"),
            ("Paket", "Bestellungen"),
            ("Bewerbung", "Bewerbungen 2026"),
            ("Rechnung", "Rechnungen"),
            ("Bank", "Bank & Konto"),
            ("Reise", "Privat / Urlaub"),
        ] {
            let found = settled(kind, &["Kunden", folder, "Verträge"]);
            assert_eq!(found.as_deref(), Some(folder), "{kind}");
        }
    }

    #[test]
    fn without_one_it_is_none_or_what_the_model_chose() {
        for kind in [
            "Werbung",
            "Verkaufsversuch",
            "Paket",
            "Bewerbung",
            "Meldung",
        ] {
            assert_eq!(settled(kind, &["Kunden"]).as_deref(), Some(NO_FOLDER));
        }
        for kind in ["Rechnung", "Bank", "Reise", "Anderes", "Erfunden"] {
            assert_eq!(settled(kind, &["Kunden"]), None, "{kind}");
        }
    }

    #[test]
    fn only_the_whole_own_name_counts() {
        for folder in ["Kunden / Bank Nord", "Datenbank", "Bank / Haus", "2026"] {
            assert_eq!(settled("Bank", &[folder]), None, "{folder}");
        }
        let applications = settled("Werbung", &["Bewerbungen", "Werbung"]);
        assert_eq!(applications.as_deref(), Some("Werbung"));
        let below = settled("Werbung", &["Werbung / Kampagne"]);
        assert_eq!(below.as_deref(), Some(NO_FOLDER));
    }
}
