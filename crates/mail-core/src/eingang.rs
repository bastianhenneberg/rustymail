//! Der Eingang ab einer gemerkten Stelle, lückenlos (#11680).
//!
//! Für Dienste ohne Fenster, die jede neue Mail genau einmal weiterreichen.
//! `neue_post` taugt dafür nicht: Es schweigt beim ersten Abgleich nach dem
//! Start, und der Abgleich selbst liest nach einer langen Pause nur das
//! neueste Fenster.
//!
//! **Gesehen ist nicht erledigt.** Die Marke sagt, bis wohin der Server schon
//! befragt ist; damit kostet eine Runde ohne neue Post fast nichts. Was
//! gefunden, aber noch nicht weitergereicht ist, steht in `offen`. So geht
//! auch dann nichts verloren, wenn eine Mail liegen bleibt und spätere
//! durchkommen.
//!
//! **Wer aufruft, speichert.** Hier steht nichts in der Datenbank. Der Ablauf:
//!
//! 1. Beim Einschalten [`Kern::eingang_vormerken`], das Ergebnis speichern.
//! 2. Je Runde [`Kern::eingang_neue`], danach die Stelle speichern, und zwar
//!    in EINEM Schritt: Eine neue Marke ohne die neuen Offenen verliert Mails.
//! 3. Je Mail in `offen`: [`Kern::eingang_lesen`], weiterreichen,
//!    [`Eingangsstelle::erledigt`], speichern.
//!
//! Bricht es vor dem Speichern ab, kommt die Mail noch einmal, mit derselben
//! [`Eingangspost::id`]. Daran erkennt der Empfänger sie wieder.

use std::collections::{HashMap, HashSet};

use mail_proto::{Fundort, Kontobackend, Kopfzeilen, Rohfund, pruefsumme};

use crate::fehler::{Ergebnis, Fehler};
use crate::kern::Kern;
use crate::konto::Protokoll;

/// So viele Kopfzeilen je Anfrage.
const KOPFZEILEN_JE_ANFRAGE: usize = 200;

/// Was vom Eingang eines Kontos schon gesehen ist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Eingangsstelle {
    /// Der Eingang, wie der Server ihn anspricht.
    pub pfad: String,
    /// Die UIDVALIDITY, zu der die Kennungen gehören (nur IMAP).
    pub bestand: Option<u32>,
    /// Ab hier wird der Server das nächste Mal gefragt.
    pub marke: Option<String>,
    /// Gefunden und noch nicht erledigt, die älteste zuerst.
    pub offen: Vec<Eingangsmail>,
    /// Je erledigter Kennung das Merkmal der Mail. Leer, wenn der Server ihre
    /// Kopfzeilen nicht herausgab.
    pub bekannte: HashMap<String, String>,
}

impl Eingangsstelle {
    /// Diese Mail ist weitergereicht oder beiseitegelegt.
    pub fn erledigt(&mut self, mail: &Eingangsmail) {
        self.weg(mail);
        self.bekannte
            .insert(mail.kennung.clone(), mail.merkmal.clone());
    }

    /// Diese Mail liegt nicht mehr im Eingang ([`Eingangslesung::Weg`]). Kehrt
    /// sie zurück, ist sie wieder neu.
    pub fn weg(&mut self, mail: &Eingangsmail) {
        self.offen.retain(|offene| offene.kennung != mail.kennung);
    }
}

/// Eine Mail im Eingang.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eingangsmail {
    pub kennung: String,
    /// Woran die Mail unter einer neuen Kennung wiederzuerkennen ist.
    pub merkmal: String,
}

/// Was eine Runde durch den Eingang geändert hat — damit ein Speicher nur
/// das schreibt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Eingangsrunde {
    /// So viele sind am Ende von `offen` dazugekommen.
    pub neue: usize,
    /// Der Server hat alle Mails neu nummeriert: Die Stelle ist im Ganzen eine
    /// andere, nicht nur um `neue` länger.
    pub neu_nummeriert: bool,
}

/// Eine Mail, wie sie beim Server liegt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eingangspost {
    /// SHA-256 der Rohfassung. Bleibt gleich, wenn der Server neu nummeriert.
    /// Die Message-ID taugt dafür nicht, die wählt der Absender.
    pub id: String,
    pub roh: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Eingangslesung {
    Post(Eingangspost),
    /// Gelöscht oder verschoben, seit die Runde sie fand.
    Weg,
    /// Die Kennung meint inzwischen eine fremde Mail. Erst die nächste Runde
    /// ([`Kern::eingang_neue`]), dann weiter.
    NeuNummeriert,
}

impl Kern {
    /// Die Stelle beim Einschalten: Was jetzt im Eingang liegt, gilt als
    /// erledigt.
    pub async fn eingang_vormerken(&self, konto_id: &str) -> Ergebnis<Eingangsstelle> {
        let backend = self.backend(konto_id)?;
        let pfad = self.eingang_pfad(konto_id, &*backend).await?;
        let liste = backend.kennungen(&pfad).await?;
        let mails = mit_merkmal(&*backend, &pfad, liste.uidvalidity, liste.kennungen).await?;
        tracing::info!(konto_id, anzahl = mails.len(), "Eingang vorgemerkt");
        Ok(Eingangsstelle {
            pfad,
            bestand: liste.uidvalidity,
            marke: liste.marke,
            offen: Vec::new(),
            bekannte: mails
                .into_iter()
                .map(|mail| (mail.kennung, mail.merkmal))
                .collect(),
        })
    }

    /// Legt in `stelle.offen`, was seit der Marke kam, gleich wie viel. Bei
    /// einem Fehler bleibt die Stelle, wie sie war.
    pub async fn eingang_neue(
        &self,
        konto_id: &str,
        stelle: &mut Eingangsstelle,
    ) -> Ergebnis<Eingangsrunde> {
        let backend = self.backend(konto_id)?;
        if let Some(marke) = &stelle.marke
            && let Some(liste) = backend
                .neue_kennungen(&stelle.pfad, stelle.bestand, marke)
                .await?
        {
            let neue = unbekannte(stelle, liste.kennungen);
            let neue = mit_merkmal(&*backend, &stelle.pfad, stelle.bestand, neue).await?;
            return Ok(dazu(stelle, neue, liste.marke));
        }

        // Von der Marke aus geht es nicht weiter: alles vergleichen.
        let pfad = self.eingang_pfad(konto_id, &*backend).await?;
        let liste = backend.kennungen(&pfad).await?;
        if !neu_nummeriert(stelle, liste.uidvalidity, &liste.kennungen) {
            let neue = unbekannte(stelle, liste.kennungen);
            let neue = mit_merkmal(&*backend, &pfad, liste.uidvalidity, neue).await?;
            stelle.pfad = pfad;
            return Ok(dazu(stelle, neue, liste.marke));
        }

        let mails = mit_merkmal(&*backend, &pfad, liste.uidvalidity, liste.kennungen).await?;
        let (offen, bekannte) = wiedererkennen(stelle, liste.uidvalidity, mails);
        tracing::warn!(
            konto_id,
            offen = offen.len(),
            "Der Server hat den Eingang neu nummeriert"
        );
        let neue = offen.len();
        *stelle = Eingangsstelle {
            pfad,
            bestand: liste.uidvalidity,
            marke: liste.marke,
            offen,
            bekannte,
        };
        Ok(Eingangsrunde {
            neue,
            neu_nummeriert: true,
        })
    }

    /// Wie groß eine Mail aus `stelle.offen` ist, in Byte, ohne sie zu holen.
    /// [`Kern::eingang_lesen`] hat keine Grenze und legt die ganze Mail in den
    /// Speicher; wer eine braucht, fragt vorher. `None`: Der Server nennt
    /// keine Größe, meist weil die Mail weg ist.
    pub async fn eingang_groesse(
        &self,
        konto_id: &str,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Option<u32>> {
        let kopfzeilen = self
            .backend(konto_id)?
            .kopfzeilen_von(
                &stelle.pfad,
                stelle.bestand,
                std::slice::from_ref(&mail.kennung),
            )
            .await?;
        Ok(kopfzeilen
            .unwrap_or_default()
            .iter()
            .find(|kopf| kopf.kennung == mail.kennung)
            .map(|kopf| kopf.groesse))
    }

    /// Holt eine Mail aus `stelle.offen`.
    pub async fn eingang_lesen(
        &self,
        konto_id: &str,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Eingangslesung> {
        let fundort = Fundort {
            kennung: mail.kennung.clone(),
            uidvalidity: stelle.bestand,
        };
        let fund = self
            .backend(konto_id)?
            .rohfassung_von(&stelle.pfad, &fundort)
            .await?;
        Ok(match fund {
            Rohfund::Da(roh) => Eingangslesung::Post(Eingangspost {
                id: pruefsumme(&roh),
                roh,
            }),
            Rohfund::Weg => Eingangslesung::Weg,
            Rohfund::AndererBestand => Eingangslesung::NeuNummeriert,
        })
    }

    async fn eingang_pfad(&self, konto_id: &str, backend: &dyn Kontobackend) -> Ergebnis<String> {
        match Protokoll::aus_text(&self.konto_zeile(konto_id)?.protokoll) {
            // So heisst er bei jedem Server (RFC 9051, Abschnitt 5.1).
            Protokoll::Imap => Ok("INBOX".to_owned()),
            Protokoll::Jmap => backend
                .ordner()
                .await?
                .into_iter()
                .find(|ordner| ordner.rolle.as_deref() == Some("inbox"))
                .map(|ordner| ordner.pfad)
                .ok_or_else(|| Fehler::NichtGefunden {
                    was: "Posteingang".to_owned(),
                }),
        }
    }
}

fn unbekannte(stelle: &Eingangsstelle, mut kennungen: Vec<String>) -> Vec<String> {
    let offene: HashSet<&str> = stelle.offen.iter().map(|m| m.kennung.as_str()).collect();
    kennungen.retain(|kennung| {
        !stelle.bekannte.contains_key(kennung) && !offene.contains(kennung.as_str())
    });
    kennungen
}

fn dazu(
    stelle: &mut Eingangsstelle,
    neue: Vec<Eingangsmail>,
    marke: Option<String>,
) -> Eingangsrunde {
    let runde = Eingangsrunde {
        neue: neue.len(),
        neu_nummeriert: false,
    };
    stelle.offen.extend(neue);
    stelle.marke = marke;
    runde
}

/// Ob die Kennungen in `stelle` nichts mehr bedeuten. IMAP sagt es mit der
/// UIDVALIDITY. JMAP sagt es nicht; dort ist es so, wenn keine einzige
/// erledigte mehr da ist — nach einem Umzug des Servers etwa. Hat stattdessen
/// nur jemand den Eingang geleert, schadet die Annahme nicht: Wiedererkannt
/// wird dann nichts.
fn neu_nummeriert(stelle: &Eingangsstelle, bestand: Option<u32>, kennungen: &[String]) -> bool {
    stelle.bestand != bestand
        || (bestand.is_none()
            && !stelle.bekannte.is_empty()
            && !kennungen.is_empty()
            && !kennungen
                .iter()
                .any(|kennung| stelle.bekannte.contains_key(kennung)))
}

/// Teilt `mails` in offene und solche, die unter alter Kennung schon erledigt
/// sind. Gezählt, nicht nur verglichen: War eine Mail erledigt und liegen
/// jetzt zwei gleiche da, ist die jüngere neu.
fn wiedererkennen(
    alt: &Eingangsstelle,
    bestand: Option<u32>,
    mails: Vec<Eingangsmail>,
) -> (Vec<Eingangsmail>, HashMap<String, String>) {
    let mut erledigte: HashMap<&str, usize> = HashMap::new();
    for merkmal in alt.bekannte.values().filter(|merkmal| !merkmal.is_empty()) {
        *erledigte.entry(merkmal).or_default() += 1;
    }
    let mut bekannte = match bestand {
        // Alte UIDs meinen jetzt andere Mails.
        Some(_) => HashMap::new(),
        // JMAP-Kennungen werden nicht wiederverwendet, und eine erledigte
        // Mail kann in den Eingang zurückkehren.
        None => alt.bekannte.clone(),
    };
    let mut offen = Vec::new();
    for mail in mails {
        match erledigte.get_mut(mail.merkmal.as_str()) {
            Some(anzahl) if *anzahl > 0 => {
                *anzahl -= 1;
                bekannte.insert(mail.kennung, mail.merkmal);
            }
            _ => offen.push(mail),
        }
    }
    (offen, bekannte)
}

/// Holt zu jeder Kennung das Merkmal, in derselben Reihenfolge. Eine Mail
/// ohne Kopfzeilen bleibt dabei: Ob es sie noch gibt, zeigt das Lesen.
async fn mit_merkmal(
    backend: &dyn Kontobackend,
    pfad: &str,
    bestand: Option<u32>,
    kennungen: Vec<String>,
) -> Ergebnis<Vec<Eingangsmail>> {
    let mut merkmale: HashMap<String, String> = HashMap::new();
    for teil in kennungen.chunks(KOPFZEILEN_JE_ANFRAGE) {
        let kopfzeilen = backend
            .kopfzeilen_von(pfad, bestand, teil)
            .await?
            .ok_or_else(|| Fehler::NichtErreichbar {
                grund: "Der Server nummeriert den Eingang gerade neu".to_owned(),
            })?;
        merkmale.extend(
            kopfzeilen
                .iter()
                .map(|kopf| (kopf.kennung.clone(), merkmal(kopf))),
        );
    }
    Ok(kennungen
        .into_iter()
        .map(|kennung| Eingangsmail {
            merkmal: merkmale.remove(&kennung).unwrap_or_default(),
            kennung,
        })
        .collect())
}

/// Gespeichert wird nur die Prüfsumme: Betreff und Absender gehören nicht in
/// die Datenbank eines Dienstes.
fn merkmal(kopf: &Kopfzeilen) -> String {
    let teile = [
        kopf.message_id.as_deref().unwrap_or_default(),
        &kopf.gesendet_am.to_string(),
        &kopf.von,
        &kopf.betreff,
        &kopf.groesse.to_string(),
    ];
    pruefsumme(teile.join("\0").as_bytes())
}

#[cfg(test)]
#[path = "eingang_tests.rs"]
mod tests;
