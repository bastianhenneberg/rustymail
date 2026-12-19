//! Externe Bilder eines Absenders ohne Nachfrage laden (#11657).
//!
//! Der Abruf eines externen Bildes verrät dem Absender, dass und wann gelesen
//! wurde. Wer das für einen Absender in Kauf nimmt, soll es einmal sagen
//! müssen und nicht bei jeder Mail.
//!
//! **Eine Absenderadresse ist leicht gefälscht.** Ohne Prüfung lüde die
//! Freigabe für `shop@beispiel.de` auch die Zählpixel von jedem, der diese
//! Adresse ins „Von" schreibt. Deshalb entscheidet der Kern je Nachricht, was
//! gilt — die Oberfläche fragt nur:
//!
//! | `Authentication-Results` des Empfangsservers    | Freigegebener Absender |
//! |--------------------------------------------------|------------------------|
//! | `dkim=pass` oder `dmarc=pass` für seine Domain   | lädt sofort            |
//! | da, aber nichts davon (`fail`, `none`, fremd)    | bleibt aus, mit Hinweis |
//! | `dmarc=fail`, auch neben einem `pass`            | bleibt aus, mit Hinweis |
//! | fehlt ganz                                       | lädt sofort            |
//!
//! Der letzte Fall ist eine bewusste Lücke: Mancher Server prüft nicht oder
//! schreibt es nicht hin, und dort wäre die Freigabe sonst wirkungslos.
//!
//! Gelesen wird der Kopf aus der abgelegten Rohfassung. Sie liegt immer da,
//! wo es Bilder zu zeigen gibt — kein zusätzlicher Kopf beim Abgleich, und
//! Bestand braucht kein Nachtragen.
//!
//! Geladen wird über denselben Weg wie nach einem Klick (`Kern::fremdes_bild`).

use mail_parser::{HeaderName, MessageParser};

use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{Kern, speicherfehler};
use crate::koerper;

/// Was für die externen Bilder einer Nachricht gilt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Bilderfreigabe {
    /// Der Absender ist nicht freigegeben: fragen.
    Keine,
    /// Freigegeben: ohne Nachfrage laden.
    Sofort,
    /// Freigegeben, aber ob die Mail wirklich von ihm kommt, hat der
    /// Empfangsserver nicht bestätigt. Bilder bleiben aus; die Oberfläche
    /// sagt, warum.
    NichtBestaetigt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Bilderstand {
    pub nachricht_id: String,
    /// Die Adresse, für die eine Freigabe gälte, kleingeschrieben. Leer, wenn
    /// es keine eindeutige gibt — dann gibt es auch nichts freizugeben.
    pub absender: String,
    pub freigabe: Bilderfreigabe,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Was für die externen Bilder dieser Nachrichten gilt, in derselben
    /// Reihenfolge. Nach jeder Änderung einer Freigabe neu fragen.
    pub async fn bilderstand(&self, nachricht_ids: Vec<String>) -> Ergebnis<Vec<Bilderstand>> {
        let speicher = self.speicher()?;
        let freigegeben = speicher.bilderfreigaben().map_err(speicherfehler)?;
        nachricht_ids
            .into_iter()
            .map(|nachricht_id| {
                let rohdaten = speicher
                    .rohfassung(&nachricht_id)
                    .map_err(speicherfehler)?
                    .and_then(|(_, rohdaten)| rohdaten)
                    .unwrap_or_default();
                let (absender, echt) = absender_pruefen(&rohdaten).unwrap_or_default();
                Ok(Bilderstand {
                    freigabe: match (freigegeben.contains(&absender), echt) {
                        (false, _) => Bilderfreigabe::Keine,
                        (true, true) => Bilderfreigabe::Sofort,
                        (true, false) => Bilderfreigabe::NichtBestaetigt,
                    },
                    nachricht_id,
                    absender,
                })
            })
            .collect()
    }

    /// Externe Bilder dieses Absenders künftig ohne Nachfrage laden.
    pub async fn bilderfreigabe_setzen(&self, absender: String) -> Ergebnis<()> {
        let absender = schreibweise(&absender);
        if !absender
            .split_once('@')
            .is_some_and(|(name, domain)| !name.is_empty() && !domain.is_empty())
        {
            return Err(Fehler::Eingabe {
                grund: format!("„{absender}“ ist keine Absenderadresse."),
            });
        }
        self.speicher()?
            .bilderfreigabe_setzen(&absender)
            .map_err(speicherfehler)
    }

    /// Wieder bei jeder Mail fragen.
    pub async fn bilderfreigabe_entfernen(&self, absender: String) -> Ergebnis<()> {
        self.speicher()?
            .bilderfreigabe_entfernen(&schreibweise(&absender))
            .map_err(speicherfehler)
    }

    /// Alle freigegebenen Absender, nach dem Alphabet — für die Einstellungen.
    pub async fn bilderfreigaben(&self) -> Ergebnis<Vec<String>> {
        self.speicher()?.bilderfreigaben().map_err(speicherfehler)
    }
}

/// So steht eine Adresse in der Freigabe: „Shop@Beispiel.DE“ und
/// „shop@beispiel.de“ sind derselbe Absender.
fn schreibweise(adresse: &str) -> String {
    adresse.trim().to_lowercase()
}

/// Der Absender einer Nachricht und ob die Freigabe für ihn gelten darf.
///
/// `None` ohne eindeutigen Absender. Zwei Adressen im „Von" sind erlaubt, aber
/// selten, und geprüft hat der Server nur eine davon: Dann gilt keine.
fn absender_pruefen(rohdaten: &[u8]) -> Option<(String, bool)> {
    let nachricht = MessageParser::default().parse_headers(rohdaten)?;
    let koepfe = nachricht.headers();
    let mut von = koepfe
        .all(HeaderName::From)
        .flat_map(|kopf| koerper::adressen(kopf.value().as_address()));
    let (Some(absender), None) = (von.next(), von.next()) else {
        return None;
    };
    let absender = schreibweise(&absender.adresse);
    let (_, domain) = absender.rsplit_once('@')?;

    // Nur der OBERSTE zählt: Jeder Server setzt seinen Kopf über die, die
    // schon da sind. Was darunter steht, hat die Mail mitgebracht, und dort
    // kann jeder `dkim=pass` hineinschreiben. Deshalb auch nicht
    // `koepfe.get(…)` — das liefert den letzten.
    let echt = koepfe
        .all(HeaderName::AuthenticationResults)
        .next()
        .is_none_or(|kopf| bestaetigt(&String::from_utf8_lossy(kopf.raw_value()), domain));
    Some((absender, echt))
}

/// Ob ein `Authentication-Results` (RFC 8601) die Domain des „Von" bestätigt.
fn bestaetigt(kopf: &str, domain: &str) -> bool {
    let mut bestanden = false;
    for pruefung in pruefungen(kopf) {
        let angabe = |name: &str| {
            pruefung
                .iter()
                .skip(1)
                .find(|(schluessel, _)| schluessel == name)
                .map(|(_, wert)| wert.as_str())
        };
        // Die erste Angabe ist Verfahren und Ergebnis. Der Name des Servers
        // davor ist keine Angabe und fällt weg; Microsoft lässt ihn aus.
        let Some((verfahren, ergebnis)) = pruefung.first() else {
            continue;
        };
        match (verfahren.as_str(), ergebnis.as_str()) {
            // DMARC prüft immer die Domain des „Von". Steht sie dabei, muss
            // es auch diese sein.
            ("dmarc", "pass") => {
                bestanden |= angabe("header.from").is_none_or(|von| deckt(von, domain));
            }
            ("dmarc", "fail") => return false,
            // Eine gültige Signatur sagt nur, WER unterschrieben hat. Ohne
            // den Vergleich käme jede Fälschung durch, die der Fälscher mit
            // seiner eigenen Domain signiert.
            ("dkim", "pass") => {
                bestanden |= angabe("header.d")
                    .or_else(|| angabe("header.i").and_then(|wer| wer.rsplit('@').next()))
                    .is_some_and(|wer| deckt(wer, domain));
            }
            _ => {}
        }
    }
    bestanden
}

/// Ob `geprueft` für `domain` sprechen darf: dieselbe oder eine darüber.
/// Umgekehrt nicht — wem eine Unterdomain gehört, der ist nicht die Domain.
/// Die lockere Ausrichtung von DMARC kennt auch diese Richtung; sie meldet
/// dann der Server selbst mit `dmarc=pass`.
fn deckt(geprueft: &str, domain: &str) -> bool {
    let geprueft = geprueft.trim_end_matches('.');
    geprueft == domain
        || (geprueft.contains('.')
            && domain
                .strip_suffix(geprueft)
                .is_some_and(|davor| davor.ends_with('.')))
}

/// Zerlegt den Kopf in seine Prüfungen, jede eine Folge von `name=wert`,
/// alles kleingeschrieben.
///
/// Kommentare und Anführungszeichen werden gelesen und nicht überlesen: In
/// beiden steht auch Text, den der Absender bestimmt (seine Umschlagadresse,
/// sein HELO), und darin darf ein `; dkim=pass` nichts bewirken.
fn pruefungen(kopf: &str) -> Vec<Vec<(String, String)>> {
    let mut alle = vec![vec![String::new()]];
    let mut zeichen = kopf.chars();
    let mut tiefe = 0_u32;
    let mut in_anfuehrung = false;
    while let Some(eines) = zeichen.next() {
        let woerter = alle.last_mut().expect("nie leer");
        let wort = woerter.last_mut().expect("nie leer");
        match eines {
            '\\' if tiefe > 0 || in_anfuehrung => {
                let naechstes = zeichen.next();
                if tiefe == 0 {
                    wort.extend(naechstes);
                }
            }
            '"' if tiefe == 0 => in_anfuehrung = !in_anfuehrung,
            _ if in_anfuehrung => wort.push(eines),
            '(' => tiefe += 1,
            ')' => tiefe = tiefe.saturating_sub(1),
            _ if tiefe > 0 => {}
            ';' => alle.push(vec![String::new()]),
            _ if eines.is_whitespace() => {
                if !wort.is_empty() {
                    woerter.push(String::new());
                }
            }
            _ => wort.push(eines),
        }
    }

    alle.into_iter()
        .map(|woerter| {
            // Um das Gleichheitszeichen darf Platz sein: „dkim = pass“.
            let mut angaben: Vec<String> = Vec::new();
            for wort in woerter.into_iter().filter(|wort| !wort.is_empty()) {
                match angaben.last_mut() {
                    Some(davor)
                        if (wort.starts_with('=') && !davor.contains('='))
                            || davor.find('=') == Some(davor.len() - 1) =>
                    {
                        davor.push_str(&wort);
                    }
                    _ => angaben.push(wort),
                }
            }
            angaben
                .iter()
                .filter_map(|angabe| angabe.split_once('='))
                .map(|(name, wert)| {
                    // „dkim/1=pass“: die Fassung des Verfahrens zählt nicht.
                    let name = name.split('/').next().unwrap_or_default();
                    (name.to_lowercase(), wert.to_lowercase())
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests;
