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

/// Steht vor den Empfängern, wo man selbst der Absender ist.
pub(crate) const AN: &str = "An: ";

/// Wem ein Ordner gehört — für die Namen vieler Gespräche auf einmal.
pub(crate) struct Ordnersicht {
    eigene: String,
    gesendet: bool,
}

impl Ordnersicht {
    /// Dieselben Namen wie `Kern::gegenueber`, aus den Nachrichten eines
    /// Gesprächs in diesem Ordner, neueste zuerst. `None`, wenn der
    /// Empfänger dort nicht steht.
    pub(crate) fn namen(&self, mails: &[&mail_store::Absenderangabe]) -> Option<Vec<String>> {
        if !self.gesendet {
            let mut fremde: Vec<Adresse> = Vec::new();
            for mail in mails {
                if fremde.len() == ABSENDER_HOECHSTENS {
                    break;
                }
                let adresse = &mail.von_adresse;
                if !adresse.trim().is_empty()
                    && !gleiche_adresse(adresse, &self.eigene)
                    && !fremde.iter().any(|da| gleiche_adresse(&da.adresse, adresse))
                {
                    fremde.push(Adresse {
                        name: mail.von_name.clone(),
                        adresse: adresse.clone(),
                    });
                }
            }
            if !fremde.is_empty() {
                return Some(kurznamen(&fremde));
            }
        }
        let (an, kopie) = aus_json(mails.first()?.empfaenger.as_deref()?)?;
        Some(vec![an_wen(&an, &kopie, &self.eigene)])
    }
}

/// Wie `Speicher::fremde_absender`.
const ABSENDER_HOECHSTENS: usize = 10;

impl Kern {
    pub(crate) fn ordnersicht(&self, ordner_id: &str) -> Ergebnis<Ordnersicht> {
        let (konto_id, _) = crate::kern::zerlege(ordner_id)?;
        let konto = self.speicher()?.konto(&konto_id).map_err(speicherfehler)?;
        Ok(Ordnersicht {
            eigene: konto.map(|konto| konto.adresse).unwrap_or_default(),
            gesendet: self.postbuch.gesendet(&konto_id).as_deref() == Some(ordner_id),
        })
    }

    /// Das Gegenüber eines Gesprächs in einem Ordner: die fremden Absender,
    /// der letzte zuerst. Hat man dort nur selbst geschrieben, die Empfänger
    /// — in „Gesendet“ immer die, auch wenn die Mail unter einer Zweitadresse
    /// hinausging.
    ///
    /// Die Empfänger legt der Abgleich ab. Bei Bestand von vor Fassung 11
    /// stehen sie in der Rohfassung, oder sie sind nicht bekannt.
    pub(crate) fn gegenueber(&self, ordner_id: &str, thread_id: &str) -> Ergebnis<Gegenueber> {
        let (konto_id, _) = crate::kern::zerlege(ordner_id)?;
        let speicher = self.speicher()?;
        let eigene = speicher
            .konto(&konto_id)
            .map_err(speicherfehler)?
            .map(|konto| konto.adresse)
            .unwrap_or_default();
        let fremde = |ordner_id: Option<&str>| -> Ergebnis<Vec<Adresse>> {
            Ok(speicher
                .fremde_absender(&konto_id, ordner_id, thread_id, &eigene)
                .map_err(speicherfehler)?
                .into_iter()
                .map(absender)
                .collect())
        };

        let gesendet = self.postbuch.gesendet(&konto_id).as_deref() == Some(ordner_id);
        if !gesendet {
            let personen = fremde(Some(ordner_id))?;
            if let Some(letzter) = personen.first() {
                return Ok(Gegenueber {
                    bild: Absenderbild::von(letzter),
                    namen: kurznamen(&personen),
                });
            }
        }
        let zeile = speicher
            .empfaenger_der_neuesten(ordner_id, thread_id)
            .map_err(speicherfehler)?;
        let bekannt = zeile.empfaenger.as_deref().and_then(aus_json).or_else(|| {
            let (_, an, kopie) = schreiben::beteiligte(&zeile.kopf?)?;
            Some((an, kopie))
        });
        if let Some((an, kopie)) = bekannt {
            return Ok(Gegenueber {
                namen: vec![an_wen(&an, &kopie, &eigene)],
                bild: Absenderbild::fuer_empfaenger(&[an, kopie].concat(), &eigene),
            });
        }
        // Alter Bestand, dessen Rohfassung nie geholt wurde. Am ehesten ging
        // die Mail an den, der im Gespräch zuletzt geschrieben hat.
        let letzter = fremde(None)?.into_iter().next();
        Ok(Gegenueber {
            bild: letzter.as_ref().and_then(Absenderbild::von),
            namen: vec![match &letzter {
                Some(person) => format!("{AN}{}", anzeigename(person)),
                None => format!("{AN}…"),
            }],
        })
    }

    /// Trägt Empfänger und Absendernamen für höchstens `anzahl` Nachrichten
    /// von vor Fassung 11 nach, aus der abgelegten Rohfassung. 0 heisst:
    /// fertig.
    pub(crate) fn empfaenger_nachtragen(&self, anzahl: u32) -> Ergebnis<u32> {
        let offen = self
            .speicher()?
            .ohne_empfaenger(anzahl)
            .map_err(speicherfehler)?;
        // Zerlegt wird ohne die Sperre, geschrieben in einem Zug.
        let fertig: Vec<_> = offen
            .iter()
            .map(|(id, von, roh)| (id, aus_kopf(von, roh)))
            .collect();
        let speicher = self.speicher()?;
        for (id, (empfaenger, von_name)) in &fertig {
            speicher
                .empfaenger_nachtragen(id, empfaenger, von_name.as_deref())
                .map_err(speicherfehler)?;
        }
        Ok(fertig.len() as u32)
    }

    /// Setzt Bilder, Namen und die Anzahl samt „Gesendet“ an Suchtreffer.
    pub(crate) fn mit_gegenueber(
        &self,
        mut treffer: Vec<Suchtreffer>,
    ) -> Ergebnis<Vec<Suchtreffer>> {
        for fund in &mut treffer {
            let gegenueber = self.gegenueber(&fund.ordner_id, &fund.zeile.thread_id)?;
            fund.zeile.absenderbild = gegenueber.bild;
            fund.zeile.beteiligte = gegenueber.namen;
            fund.zeile.anzahl = self.anzahl_mit_gesendet(
                &fund.ordner_id,
                &fund.zeile.thread_id,
                fund.zeile.anzahl,
            )?;
        }
        Ok(treffer)
    }
}

/// Mehr Empfänger legt niemand ab: Eine Zeile zeigt ein paar Namen, und ein
/// Rundschreiben an tausend Leute soll die Liste nicht bremsen.
const EMPFAENGER_HOECHSTENS: usize = 20;

/// An und Kopie für die Spalte `empfaenger` (`schema/011_empfaenger.sql`).
pub(crate) fn als_json(an: &[Adresse], kopie: &[Adresse]) -> String {
    let liste = |personen: &[Adresse]| -> Vec<(Option<String>, String)> {
        personen
            .iter()
            .take(EMPFAENGER_HOECHSTENS)
            .map(|person| (person.name.clone(), person.adresse.clone()))
            .collect()
    };
    serde_json::json!([liste(an), liste(kopie)]).to_string()
}

fn aus_json(json: &str) -> Option<(Vec<Adresse>, Vec<Adresse>)> {
    type Liste = Vec<(Option<String>, String)>;
    let (an, kopie): (Liste, Liste) = serde_json::from_str(json).ok()?;
    let adressen = |liste: Liste| {
        liste
            .into_iter()
            .map(|(name, adresse)| Adresse { name, adresse })
            .collect()
    };
    Some((adressen(an), adressen(kopie)))
}

pub(crate) fn adressen(anschriften: &[mail_proto::Anschrift]) -> Vec<Adresse> {
    anschriften
        .iter()
        .map(|person| Adresse {
            name: person.name.clone(),
            adresse: person.adresse.clone(),
        })
        .collect()
}

/// Empfänger (als JSON) und Absendername aus einer Rohfassung. Lässt sie
/// sich nicht lesen, hat sie keine — sonst käme sie bei jedem Nachtragen
/// wieder.
pub(crate) fn aus_kopf(von_adresse: &str, roh: &[u8]) -> (String, Option<String>) {
    let (von, an, kopie) = schreiben::beteiligte(roh).unwrap_or_default();
    let von_name = von
        .filter(|von| gleiche_adresse(&von.adresse, von_adresse))
        .and_then(|von| von.name)
        .filter(|name| !name.trim().is_empty());
    (als_json(&an, &kopie), von_name)
}

/// Der Absender einer abgelegten Nachricht; den Namen notfalls aus ihrer
/// Rohfassung.
fn absender(zeile: mail_store::Absenderzeile) -> Adresse {
    let name = zeile
        .name
        .or_else(|| aus_kopf(&zeile.adresse, &zeile.kopf?).1);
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
        Some(liste) => format!("{AN}{}", kurznamen(&liste).join(", ")),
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
        [einer] => vec![anzeigename(einer)],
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

fn anzeigename(person: &Adresse) -> String {
    name(person).unwrap_or(&person.adresse).to_owned()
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
    fn empfaenger_ueberstehen_die_ablage() {
        let person = |name: Option<&str>, adresse: &str| Adresse {
            name: name.map(str::to_owned),
            adresse: adresse.to_owned(),
        };
        let an = vec![
            person(Some("\"Ünal\", Özlem"), "o@b.de"),
            person(None, "a@b.de"),
        ];
        let kopie = vec![person(Some("Max"), "m@b.de")];
        let json = als_json(&an, &kopie);
        let zurueck = aus_json(&json).expect("lesbar");
        let paare = |liste: &[Adresse]| -> Vec<_> {
            liste
                .iter()
                .map(|p| (p.name.clone(), p.adresse.clone()))
                .collect()
        };
        assert_eq!(paare(&zurueck.0), paare(&an));
        assert_eq!(paare(&zurueck.1), paare(&kopie));
        assert_eq!(als_json(&[], &[]), "[[],[]]");
        assert!(aus_json("kaputt").is_none());
        let viele = vec![person(None, "a@b.de"); 1_000];
        assert_eq!(
            aus_json(&als_json(&viele, &[])).expect("lesbar").0.len(),
            20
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
