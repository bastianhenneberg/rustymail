//! Die Mailliste filtern und sortieren (#11664) — hier und nicht in den
//! Oberflächen, damit Desktop, Android und iOS dasselbe zeigen.
//!
//! - **Filter** gelten dem Gespräch und werden nicht gemerkt: Wer morgen den
//!   Posteingang öffnet, soll alles sehen.
//! - **Sortierung** merkt sich der Kern je Ordner.
//! - Beides wirkt vor dem Blättern: „Älteste zuerst" beginnt mit dem ältesten
//!   Gespräch im Bestand, nicht mit dem ältesten der ersten Seite.
//!
//! Gezeigt wird, was auf dem Gerät liegt, und das sind anfangs nur die
//! neuesten Mails eines Ordners. Ob ältere fehlen können, sagt
//! `ThreadSeite::aeltere_beim_server`; `Kern::aeltere_nachholen` holt sie
//! (#11666).
//!
//! Ein weiterer Filter braucht einen Fall in beiden `Listenfilter` und seine
//! Bedingung in `mail_store` (`liste.rs`, `gruppen`) — sonst nichts. Woher
//! „Mit Anhang" weiss, was einen hat: `anhangbefund`.

use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;

use mail_store::{Absenderangabe, Listenmarke, Threadzeile, Zeitfolge};

use crate::ansicht::{ThreadSeite, ThreadZeile};
use crate::fehler::{Ergebnis, Fehler};
use crate::gegenueber;
use crate::kern::{ERSTES_FENSTER, Kern, speicherfehler, zerlege};

/// Welche Gespräche die Liste zeigt. Ein Gespräch gilt als ungelesen oder
/// markiert, sobald eine seiner Nachrichten es ist, und es hat einen Anhang,
/// sobald eine einen hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Listenfilter {
    #[default]
    Alle,
    Ungelesen,
    Markiert,
    MitAnhang,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Sortierung {
    #[default]
    NeuesteZuerst,
    AeltesteZuerst,
    /// Nach dem Namen, der in der Zeile steht — in „Gesendet" also nach dem
    /// Empfänger. Bei gleichem Namen das neueste Gespräch zuerst.
    Absender,
}

impl Sortierung {
    /// So steht sie in `ordner.sortierung`. Nie umbenennen.
    fn schluessel(self) -> &'static str {
        match self {
            Self::NeuesteZuerst => "neueste",
            Self::AeltesteZuerst => "aelteste",
            Self::Absender => "absender",
        }
    }

    /// Unbekanntes (aus einer neueren Fassung) gilt als nie gewählt.
    fn aus(schluessel: &str) -> Self {
        [Self::AeltesteZuerst, Self::Absender]
            .into_iter()
            .find(|art| art.schluessel() == schluessel)
            .unwrap_or_default()
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Eine Seite der Mailliste, gefiltert und in der gemerkten Sortierung
    /// des Ordners — **nur aus der Datenbank**, wie `threads`.
    ///
    /// `marke` ist `None` für die erste Seite und sonst die `weitere_marke`
    /// der vorigen. Sie gilt nur für denselben Filter und dieselbe
    /// Sortierung: Nach einem Wechsel von vorn beginnen.
    ///
    /// `behalten` ist das gerade offene Gespräch. Es bleibt in der Liste,
    /// auch wenn es dem Filter nicht mehr entspricht — geöffnet heisst
    /// gelesen, und sonst verschwände es aus „Ungelesen" beim Lesen.
    pub async fn gespraechsliste(
        &self,
        ordner_id: String,
        filter: Listenfilter,
        marke: Option<String>,
        anzahl: u32,
        behalten: Option<String>,
    ) -> Ergebnis<ThreadSeite> {
        let sortierung = self.sortierung(ordner_id.clone()).await?;
        self.liste_lesen(
            &ordner_id,
            filter,
            sortierung,
            marke.as_deref(),
            anzahl,
            behalten.as_deref(),
        )
    }

    /// Die gemerkte Sortierung eines Ordners, sonst neueste zuerst.
    pub async fn sortierung(&self, ordner_id: String) -> Ergebnis<Sortierung> {
        Ok(self
            .speicher()?
            .sortierung(&ordner_id)
            .map_err(speicherfehler)?
            .as_deref()
            .map(Sortierung::aus)
            .unwrap_or_default())
    }

    /// Merkt die Sortierung dieses Ordners auf diesem Gerät.
    pub async fn sortierung_setzen(
        &self,
        ordner_id: String,
        sortierung: Sortierung,
    ) -> Ergebnis<()> {
        let (konto_id, pfad) = zerlege(&ordner_id)?;
        let speicher = self.speicher()?;
        // Vor seinem ersten Abgleich steht ein Ordner noch nicht in der
        // Datenbank, gewählt werden kann trotzdem schon.
        speicher
            .ordner_sichern(&ordner_id, &konto_id, &pfad, '/')
            .map_err(speicherfehler)?;
        speicher
            .sortierung_merken(&ordner_id, sortierung.schluessel())
            .map_err(speicherfehler)
    }
}

/// Der Platz einer Zeile in der Liste, als Blättermarke. Der Name ist leer,
/// wo nach der Zeit sortiert wird.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Platz {
    name: String,
    letzte: i64,
    thread: String,
}

impl Platz {
    fn als_marke(&self) -> String {
        serde_json::json!([self.name, self.letzte, self.thread]).to_string()
    }

    fn aus_marke(marke: &str) -> Ergebnis<Self> {
        let (name, letzte, thread) =
            serde_json::from_str(marke).map_err(|_| Fehler::NichtGefunden {
                was: format!("Blättermarke „{marke}“"),
            })?;
        Ok(Self {
            name,
            letzte,
            thread,
        })
    }

    /// Nach Name, ohne Namen zuletzt; darin das neueste zuerst.
    fn nach_absender(&self, andere: &Self) -> Ordering {
        let rang = |platz: &Self| {
            (
                platz.name.is_empty(),
                platz.name.clone(),
                Reverse(platz.letzte),
                platz.thread.clone(),
            )
        };
        rang(self).cmp(&rang(andere))
    }
}

impl Kern {
    pub(crate) fn liste_lesen(
        &self,
        ordner_id: &str,
        filter: Listenfilter,
        sortierung: Sortierung,
        marke: Option<&str>,
        anzahl: u32,
        behalten: Option<&str>,
    ) -> Ergebnis<ThreadSeite> {
        let nach = marke.map(Platz::aus_marke).transpose()?;
        let anzahl = anzahl.max(1);
        let gefiltert = match filter {
            Listenfilter::Alle => mail_store::Listenfilter::Alle,
            Listenfilter::Ungelesen => mail_store::Listenfilter::Ungelesen,
            Listenfilter::Markiert => mail_store::Listenfilter::Markiert,
            Listenfilter::MitAnhang => mail_store::Listenfilter::MitAnhang,
        };
        let nach_zeit = |folge| -> Ergebnis<Vec<(Platz, Threadzeile)>> {
            let marke = nach.as_ref().map(|platz| Listenmarke {
                letzte_nachricht_am: platz.letzte,
                thread_schluessel: platz.thread.clone(),
            });
            Ok(self
                .speicher()?
                .gespraeche(
                    ordner_id,
                    gefiltert,
                    folge,
                    marke.as_ref(),
                    behalten,
                    anzahl,
                )
                .map_err(speicherfehler)?
                .into_iter()
                .map(|zeile| (platz(String::new(), &zeile), zeile))
                .collect())
        };
        let zeilen = match sortierung {
            Sortierung::NeuesteZuerst => nach_zeit(Zeitfolge::NeuesteZuerst)?,
            Sortierung::AeltesteZuerst => nach_zeit(Zeitfolge::AeltesteZuerst)?,
            Sortierung::Absender => {
                self.nach_absender(ordner_id, gefiltert, nach.as_ref(), anzahl, behalten)?
            }
        };

        // Nur setzen, wenn die Seite voll war — sonst blättert die Oberfläche
        // ins Leere und zeigt einen Mehr-Knopf, hinter dem nichts ist.
        let weitere_marke = (zeilen.len() >= anzahl as usize)
            .then(|| zeilen.last().map(|(platz, _)| platz.als_marke()))
            .flatten();
        let zeilen = zeilen
            .into_iter()
            .map(|(_, zeile)| self.listenzeile(ordner_id, zeile))
            .collect::<Ergebnis<_>>()?;
        let aeltere_beim_server = self
            .speicher()?
            .aeltere_moeglich(ordner_id, ERSTES_FENSTER)
            .map_err(speicherfehler)?;
        Ok(ThreadSeite {
            zeilen,
            weitere_marke,
            aeltere_beim_server,
        })
    }

    fn listenzeile(&self, ordner_id: &str, zeile: Threadzeile) -> Ergebnis<ThreadZeile> {
        let gegenueber = self.gegenueber(ordner_id, &zeile.thread_schluessel)?;
        let anzahl = self.anzahl_mit_gesendet(ordner_id, &zeile.thread_schluessel, zeile.anzahl)?;
        Ok(ThreadZeile {
            absenderbild: gegenueber.bild,
            beteiligte: gegenueber.namen,
            thread_id: zeile.thread_schluessel,
            betreff: if zeile.betreff.trim().is_empty() {
                "(ohne Betreff)".to_owned()
            } else {
                zeile.betreff
            },
            // Kommt mit dem Textkörper nach.
            vorschau: String::new(),
            letzte_nachricht_am: zeile.letzte_nachricht_am,
            anzahl,
            ungelesen: zeile.ungelesen,
            markiert: zeile.markiert,
            hat_anhang: zeile.hat_anhang,
            schlummert_bis: zeile.schlummert_bis,
        })
    }

    /// Die Anzahl, die die Leseansicht zeigen wird: samt den eigenen
    /// Antworten aus „Gesendet“, die `gespraech` dazuholt. Ist „Gesendet“
    /// unbekannt oder selbst offen, bleibt es bei der des Ordners.
    pub(crate) fn anzahl_mit_gesendet(
        &self,
        ordner_id: &str,
        thread_id: &str,
        im_ordner: u32,
    ) -> Ergebnis<u32> {
        let (konto_id, _) = zerlege(ordner_id)?;
        let Some(gesendet) = self
            .postbuch
            .gesendet(&konto_id)
            .filter(|gesendet| gesendet != ordner_id)
        else {
            return Ok(im_ordner);
        };
        self.speicher()?
            .gespraech_anzahl(ordner_id, Some(&gesendet), thread_id)
            .map_err(speicherfehler)
    }

    /// Nach dem gezeigten Namen lässt sich nicht in SQL ordnen: Er entsteht
    /// aus allen Absendern des Gesprächs (`gegenueber::kurznamen`). Also
    /// jedes Gespräch des Ordners benennen, ordnen, und nur die Seite
    /// fertigstellen.
    fn nach_absender(
        &self,
        ordner_id: &str,
        filter: mail_store::Listenfilter,
        nach: Option<&Platz>,
        anzahl: u32,
        behalten: Option<&str>,
    ) -> Ergebnis<Vec<(Platz, Threadzeile)>> {
        let (gruppen, angaben) = {
            let speicher = self.speicher()?;
            (
                speicher
                    .gespraeche_ohne_betreff(ordner_id, filter, behalten)
                    .map_err(speicherfehler)?,
                speicher
                    .absenderangaben(ordner_id)
                    .map_err(speicherfehler)?,
            )
        };
        let mut je_gespraech: HashMap<&str, Vec<&Absenderangabe>> = HashMap::new();
        for angabe in &angaben {
            je_gespraech
                .entry(&angabe.thread_schluessel)
                .or_default()
                .push(angabe);
        }

        let sicht = self.ordnersicht(ordner_id)?;
        let mut zeilen = Vec::with_capacity(gruppen.len());
        for zeile in gruppen {
            let angaben = je_gespraech
                .get(zeile.thread_schluessel.as_str())
                .map(Vec::as_slice)
                .unwrap_or_default();
            let namen = match sicht.namen(angaben) {
                Some(namen) => namen,
                // Wohin eine alte gesendete Mail ging, weiss nur das
                // Gespräch. Einzeln gefragt, denn davon gibt es wenige.
                None => self.gegenueber(ordner_id, &zeile.thread_schluessel)?.namen,
            };
            zeilen.push((platz(sortierform(&namen.join(", ")), &zeile), zeile));
        }
        zeilen.sort_by(|(einer, _), (anderer, _)| einer.nach_absender(anderer));
        if let Some(nach) = nach {
            zeilen.retain(|(platz, _)| platz.nach_absender(nach).is_gt());
        }
        zeilen.truncate(anzahl as usize);

        let speicher = self.speicher()?;
        for (_, zeile) in &mut zeilen {
            speicher
                .betreffe_eintragen(ordner_id, std::slice::from_mut(zeile))
                .map_err(speicherfehler)?;
        }
        Ok(zeilen)
    }
}

fn platz(name: String, zeile: &Threadzeile) -> Platz {
    Platz {
        name,
        letzte: zeile.letzte_nachricht_am,
        thread: zeile.thread_schluessel.clone(),
    }
}

/// Ein Name, wie das Telefonbuch ihn ordnet (DIN 5007-1): Groß- und
/// Kleinschreibung zählen nicht, ä steht bei a und ß bei ss, Satzzeichen und
/// Bildchen davor zählen nicht. Ohne das „An: " aus „Gesendet" — sonst
/// stünden dort alle unter A.
///
/// Nicht `mail_store::suchform`: Die macht auch aus „ae" ein „a", damit die
/// Suche beide Schreibweisen findet, und ordnete „Michael" vor „Micha".
fn sortierform(name: &str) -> String {
    let name = name.strip_prefix(gegenueber::AN).unwrap_or(name);
    let mut form = String::with_capacity(name.len());
    for zeichen in name
        .trim_start_matches(|z: char| !z.is_alphanumeric())
        .chars()
        .filter(|z| !('\u{0300}'..='\u{036F}').contains(z))
        .flat_map(char::to_lowercase)
    {
        match zeichen {
            'à'..='å' => form.push('a'),
            'æ' => form.push_str("ae"),
            'ç' | 'ć' | 'č' => form.push('c'),
            'è'..='ë' | 'ę' | 'ě' => form.push('e'),
            'ì'..='ï' | 'ı' => form.push('i'),
            'ł' => form.push('l'),
            'ñ' | 'ń' | 'ň' => form.push('n'),
            'ò'..='ö' | 'ø' | 'ő' => form.push('o'),
            'œ' => form.push_str("oe"),
            'ř' => form.push('r'),
            'ś' | 'ş' | 'š' => form.push('s'),
            'ß' => form.push_str("ss"),
            'ù'..='ü' | 'ů' | 'ű' => form.push('u'),
            'ý' | 'ÿ' => form.push('y'),
            'ź' | 'ż' | 'ž' => form.push('z'),
            anderes => form.push(anderes),
        }
    }
    form
}

#[cfg(test)]
#[path = "sortierung_tests.rs"]
mod tests;
