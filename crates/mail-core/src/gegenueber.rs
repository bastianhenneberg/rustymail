//! Mit wem ein Gespräch geführt wird: der Kreis und die Namen einer
//! Listenzeile. Beides aus einer Hand, damit nie ein Bild neben dem Namen
//! eines anderen steht.

use crate::absenderbild::{Absenderbild, gleiche_adresse, vorname_zuerst};
use crate::ansicht::{Adresse, Suchtreffer};
use crate::fehler::Ergebnis;
use crate::kern::{Kern, speicherfehler};
use crate::schreiben;

pub(crate) struct Gegenueber {
    pub bild: Option<Absenderbild>,
    /// Für `ThreadZeile::beteiligte`, nie man selbst.
    pub namen: Vec<String>,
}

impl Kern {
    /// Das Gegenüber eines Gesprächs in einem Ordner: die fremden Absender,
    /// der letzte zuerst. Hat man dort nur selbst geschrieben, die Empfänger
    /// — in „Gesendet“ immer die, auch wenn die Mail unter einer Zweitadresse
    /// hinausging.
    ///
    /// Die Empfänger stehen nur in der Rohfassung. Ist sie noch nicht geholt,
    /// gilt, wer sonst im Gespräch geschrieben hat.
    pub(crate) fn gegenueber(&self, ordner_id: &str, thread_id: &str) -> Ergebnis<Gegenueber> {
        let (konto_id, _) = crate::kern::zerlege(ordner_id)?;
        let speicher = self.speicher()?;
        let eigene = speicher
            .konto(&konto_id)
            .map_err(speicherfehler)?
            .map(|konto| konto.adresse)
            .unwrap_or_default();
        let fremde = |ordner_id: Option<&str>| -> Ergebnis<Option<Gegenueber>> {
            let personen: Vec<Adresse> = speicher
                .fremde_absender(&konto_id, ordner_id, thread_id, &eigene)
                .map_err(speicherfehler)?
                .into_iter()
                .map(absender)
                .collect();
            Ok(personen.first().map(|letzter| Gegenueber {
                bild: Absenderbild::von(letzter),
                namen: kurznamen(&personen),
            }))
        };

        let gesendet = self.postbuch.gesendet(&konto_id).as_deref() == Some(ordner_id);
        if !gesendet && let Some(gegenueber) = fremde(Some(ordner_id))? {
            return Ok(gegenueber);
        }
        let kopf = speicher
            .kopf_der_neuesten(ordner_id, thread_id)
            .map_err(speicherfehler)?
            .and_then(|roh| schreiben::beteiligte(&roh));
        if let Some((_, an, kopie)) = kopf {
            return Ok(Gegenueber {
                namen: vec![an_wen(&an, &kopie, &eigene)],
                bild: Absenderbild::fuer_empfaenger(&[an, kopie].concat(), &eigene),
            });
        }
        Ok(fremde(None)?.unwrap_or_else(|| Gegenueber {
            bild: None,
            namen: vec!["(Empfänger noch nicht geladen)".to_owned()],
        }))
    }

    /// Setzt Bilder und Namen an Suchtreffer.
    pub(crate) fn mit_gegenueber(
        &self,
        mut treffer: Vec<Suchtreffer>,
    ) -> Ergebnis<Vec<Suchtreffer>> {
        for fund in &mut treffer {
            let gegenueber = self.gegenueber(&fund.ordner_id, &fund.zeile.thread_id)?;
            fund.zeile.absenderbild = gegenueber.bild;
            fund.zeile.beteiligte = gegenueber.namen;
        }
        Ok(treffer)
    }
}

/// Der Absender einer abgelegten Nachricht; den Namen notfalls aus ihrer
/// Rohfassung.
fn absender(zeile: mail_store::Absenderzeile) -> Adresse {
    let name = zeile.name.or_else(|| {
        let (von, _, _) = schreiben::beteiligte(&zeile.kopf?)?;
        von.filter(|von| gleiche_adresse(&von.adresse, &zeile.adresse))?
            .name
    });
    Adresse {
        name,
        adresse: zeile.adresse,
    }
}

/// „An: Eva Klein“. Wer nur in Kopie steht, zählt erst, wenn sonst niemand
/// Fremdes da ist.
fn an_wen(an: &[Adresse], kopie: &[Adresse], eigene_adresse: &str) -> String {
    let fremde = |liste: &[Adresse]| -> Vec<Adresse> {
        liste
            .iter()
            .filter(|person| !gleiche_adresse(&person.adresse, eigene_adresse))
            .cloned()
            .collect()
    };
    let empfaenger = [an, kopie]
        .into_iter()
        .map(fremde)
        .find(|liste| !liste.is_empty());
    match empfaenger {
        Some(liste) => format!("An: {}", kurznamen(&liste).join(", ")),
        None if an.is_empty() && kopie.is_empty() => "(ohne Empfänger)".to_owned(),
        None => "An: mich".to_owned(),
    }
}

/// Die Namen, so kurz, wie es ihre Zahl verlangt: einer ganz, zwei als „Eva
/// Klein, Max M.“, ab drei nur Vornamen. Nach der Zahl und nicht nach der
/// Breite — die kennt der Kern nicht, und so steht überall dasselbe.
fn kurznamen(personen: &[Adresse]) -> Vec<String> {
    // Dieselbe Person unter zwei Adressen steht nur einmal da.
    let mut einmal: Vec<&Adresse> = Vec::new();
    for person in personen {
        let name = ganzer_name(person).to_lowercase();
        if !einmal
            .iter()
            .any(|da| ganzer_name(da).to_lowercase() == name)
        {
            einmal.push(person);
        }
    }
    match einmal.as_slice() {
        // Allein so, wie der Name in der Mail steht, auch „Muster, Max“.
        [einer] => vec![name(einer).unwrap_or(&einer.adresse).to_owned()],
        [erster, zweiter] => vec![ganzer_name(erster), mit_anfangsbuchstabe(zweiter)],
        viele => {
            let vornamen: Vec<String> = viele.iter().map(|person| vorname(person)).collect();
            viele
                .iter()
                .zip(&vornamen)
                .map(|(person, vorname)| {
                    // Zwei Lenas: dann doch „Lena S.“.
                    if vornamen
                        .iter()
                        .filter(|anderer| *anderer == vorname)
                        .count()
                        > 1
                    {
                        mit_anfangsbuchstabe(person)
                    } else {
                        vorname.clone()
                    }
                })
                .collect()
        }
    }
}

/// Der Anzeigename, wenn er etwas hergibt.
fn name(person: &Adresse) -> Option<&str> {
    let name = person.name.as_deref()?.trim_matches(|z: char| {
        z.is_whitespace() || matches!(z, '"' | '\'' | '„' | '“' | '”' | '‚' | '‘' | '’')
    });
    name.contains(char::is_alphanumeric).then_some(name)
}

/// Der Name für eine Aufzählung: Ein Komma darin sähe aus wie zwei Leute.
fn ganzer_name(person: &Adresse) -> String {
    name(person).map_or_else(|| person.adresse.trim().to_owned(), vorname_zuerst)
}

/// Vorname und Nachname, oder `None`, wo sich nichts sinnvoll kürzen lässt:
/// eine Adresse, ein einzelnes Wort, „Agentur 24“, „Stadtwerke GmbH“.
fn zerlegt(person: &Adresse) -> Option<(String, String)> {
    let name = vorname_zuerst(name(person)?);
    let woerter: Vec<&str> = name
        .split_whitespace()
        .filter(|wort| wort.contains(char::is_alphanumeric))
        .collect();
    let (nachname, davor) = woerter.split_last()?;
    let firma = !nachname.starts_with(char::is_alphabetic)
        || nachname.chars().filter(|z| z.is_uppercase()).count() > 1;
    // „Dr.“ und „Prof.“ sind keine Vornamen.
    let vorname = davor.iter().find(|wort| !wort.ends_with('.'))?;
    (!firma).then(|| ((*vorname).to_owned(), (*nachname).to_owned()))
}

/// „Max M.“
fn mit_anfangsbuchstabe(person: &Adresse) -> String {
    match zerlegt(person) {
        Some((vorname, nachname)) => {
            let anfang: String = nachname.chars().take(1).collect();
            format!("{vorname} {anfang}.")
        }
        None => ganzer_name(person),
    }
}

fn vorname(person: &Adresse) -> String {
    zerlegt(person).map_or_else(|| ganzer_name(person), |(vorname, _)| vorname)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zeile(namen: &[&str]) -> String {
        let personen: Vec<Adresse> = namen
            .iter()
            .enumerate()
            .map(|(stelle, name)| Adresse {
                name: (!name.contains('@')).then(|| (*name).to_owned()),
                adresse: if name.contains('@') {
                    (*name).to_owned()
                } else {
                    format!("p{stelle}@beispiel.de")
                },
            })
            .collect();
        kurznamen(&personen).join(", ")
    }

    #[test]
    fn einer_steht_mit_ganzem_namen_da() {
        for (name, soll) in [
            ("Eva Klein", "Eva Klein"),
            ("Muster, Max", "Muster, Max"),
            ("\"Eva Klein\"", "Eva Klein"),
            ("Karl-Heinz Lang (Vertrieb)", "Karl-Heinz Lang (Vertrieb)"),
            ("🎉 Party Laden", "🎉 Party Laden"),
            ("info@beispiel.de", "info@beispiel.de"),
        ] {
            assert_eq!(zeile(&[name]), soll);
        }
        for leer in ["", "  ", "🎉", "\"\""] {
            assert_eq!(zeile(&[leer]), "p0@beispiel.de", "{leer:?}");
        }
    }

    #[test]
    fn zwei_kuerzen_den_zweiten() {
        for (zweiter, soll) in [
            ("Max Muster", "Max M."),
            ("Muster, Max", "Max M."),
            ("Özlem Ünal", "Özlem Ü."),
            ("Karl-Heinz Lang (Vertrieb)", "Karl-Heinz L."),
            ("Dr. Max Muster", "Max M."),
            ("J. R. Tolkien", "J. R. Tolkien"),
            ("GitHub", "GitHub"),
            ("Agentur 24", "Agentur 24"),
            ("Stadtwerke Musterstadt GmbH", "Stadtwerke Musterstadt GmbH"),
            ("info@beispiel.de", "info@beispiel.de"),
        ] {
            assert_eq!(zeile(&["Eva Klein", zweiter]), format!("Eva Klein, {soll}"));
        }
        assert_eq!(zeile(&["Klein, Eva", "Max Muster"]), "Eva Klein, Max M.");
        assert_eq!(
            zeile(&["Eva Klein", "Klein, Eva"]),
            "Eva Klein",
            "zwei Adressen"
        );
    }

    #[test]
    fn ab_drei_nur_vornamen() {
        assert_eq!(
            zeile(&["Eva Klein", "Muster, Max", "GitHub", "info@x.de"]),
            "Eva, Max, GitHub, info@x.de"
        );
        assert_eq!(
            zeile(&["Lena Sommer", "Max Muster", "Lena Berg"]),
            "Lena S., Max, Lena B."
        );
    }

    #[test]
    fn kopie_zaehlt_nur_ohne_andere_empfaenger() {
        let person = |name: &str| Adresse {
            name: Some(name.to_owned()),
            adresse: format!("{}@beispiel.de", name.to_lowercase()),
        };
        let (ich, eva, max) = (person("Ich"), person("Eva"), person("Max"));
        let an = |an: &[&Adresse], kopie: &[&Adresse]| {
            let liste = |von: &[&Adresse]| von.iter().map(|p| (*p).clone()).collect::<Vec<_>>();
            an_wen(&liste(an), &liste(kopie), "ICH@beispiel.de")
        };
        assert_eq!(an(&[&ich, &eva], &[&max]), "An: Eva");
        assert_eq!(an(&[&ich], &[&max]), "An: Max");
        assert_eq!(an(&[&ich], &[]), "An: mich");
    }
}
