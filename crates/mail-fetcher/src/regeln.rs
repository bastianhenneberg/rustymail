//! Wann eine Mail hinaus darf.
//!
//! **Im Zweifel geht nichts hinaus.** Fehlt die Marke, ist das Konto aus, und
//! zwar bis ein Mensch es wieder einschaltet: So schaltet jedes Gerät ab. Ist
//! der Mailserver nicht zu erreichen, weiß niemand, ob sie noch steht, also
//! wartet auch, was schon geholt ist. Gefragt wird unmittelbar vor **jeder**
//! Übergabe, auch vor jeder Wiederholung (#11714).
//!
//! **Ein Gerätewechsel verliert nichts.** Vor jeder Übergabe liegt beim Server,
//! was schon weitergereicht ist ([`crate::uebergabestand`]). Wer übernimmt,
//! wartet, bis die letzte Anfrage des vorigen Geräts vorbei sein muss, und holt
//! dann genau den Rest nach.
//!
//! Der Ablauf einer Runde:
//!
//! 1. [`Regeln::beginnen`] fragt nach der Marke und findet neue Mails.
//! 2. Je Mail aus [`Runde::offene`]: [`Regeln::gilt`], dann lesen.
//! 3. Vor **jedem einzelnen** Versuch [`Regeln::darf_hinaus`]. Ohne
//!    [`Freigabe`] geht die Mail nicht hinaus, und die Runde ist zu Ende.
//! 4. Der Ausgang: angekommen oder endgültig abgelehnt heißt
//!    [`Regeln::abschliessen`], sonst [`Regeln::nicht_angekommen`].
//! 5. [`Regeln::beenden`].
//!
//! **Eine Runde darf jederzeit abbrechen**, auch mitten in einer Frage. Wer sie
//! verwirft, verliert nichts: Die nächste liest die Stelle aus dem Speicher.
//! Was nicht abgeschlossen ist, kommt mit derselben Id noch einmal.

use std::collections::HashSet;
use std::fmt::Display;
use std::time::{Duration, SystemTime};

use thiserror::Error;

use crate::eingang::{Eingangsmail, Eingangsrunde, Eingangsstelle};
use crate::jetzt_ms;
use crate::marke::UEBERNAHME_WARTET;
use crate::postfach::{FRIST, Postfach, Postfachfehler};
use crate::uebergabestand::{Erbe, Uebergabestand};

/// So lange vor der Übergabe darf die Frage nach der Marke gestellt sein. Die
/// Frage selbst bricht nach [`FRIST`] ab, aber deren Uhr steht im Ruhezustand
/// still; deshalb zählt hier die Wanduhr.
const MARKE_ALT: Duration = Duration::from_secs(FRIST.as_secs() + 5);

/// **Kürzer als das muss ein Versuch enden**, vom Ja aus
/// [`Regeln::darf_hinaus`] an, sonst abbrechen. Darauf verlässt sich, wer
/// übernimmt: [`UEBERNAHME_WARTET`] nach dem Wechsel der Marke ist die letzte
/// Anfrage des vorigen Geräts vorbei. Ein Dienst prüft seine Frist am besten
/// beim Bauen: `const _: () = assert!(MEINE_FRIST.as_secs() < …)`.
pub const UEBERGABE_HOECHSTENS: Duration =
    Duration::from_secs(UEBERNAHME_WARTET.as_secs() - MARKE_ALT.as_secs());

/// Warum eine Mail nicht mehr offen ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Abschluss {
    /// Der Empfänger hat sie, unter dieser Id.
    Uebergeben(String),
    /// Sie liegt nicht mehr im Eingang.
    Weg,
    /// Der Empfänger bekommt sie nie. Ein Mensch muss sie finden können.
    Beiseite {
        id: Option<String>,
        betreff: Option<String>,
        grund: String,
    },
}

/// Ein eingeschaltetes Konto, wie es im Speicher steht. Vor jeder Runde neu zu
/// lesen.
#[derive(Debug, Clone, Copy)]
pub struct Abholkonto<'a> {
    pub id: &'a str,
    /// Für das Protokoll.
    pub name: &'a str,
    /// Bei jedem Einschalten eine andere.
    pub einschaltung: i64,
    /// Die Kennung der eigenen Marke. `None`: ohne Marke eingeschaltet.
    pub marke: Option<&'a str>,
    /// Vorher holt dieses Gerät nicht ab (Unix-Millisekunden): nach dem
    /// Übernehmen die Zeit von dann plus [`UEBERNAHME_WARTET`].
    pub ab: Option<i64>,
    /// Die Marken, deren Reste noch nachzuholen sind.
    pub erbt: Option<&'a [String]>,
}

/// Der Speicher des Dienstes für EIN Konto unter EINER Einschaltung.
///
/// Während eine Runde läuft, kann jemand das Konto ab- und wieder einschalten.
/// Was `bool` zurückgibt, prüft deshalb im selben Schritt, ob das Konto noch
/// unter dieser Einschaltung läuft. Wenn nicht, ändert es nichts am Eingang und
/// antwortet `false`.
///
/// Was gespeichert ist, muss einen Stromausfall überstehen.
pub trait Speicher: Send + Sync {
    type Fehler: Display + Send;

    /// Läuft das Konto noch unter dieser Einschaltung?
    fn gilt(&self) -> Result<bool, Self::Fehler>;
    /// `None`: Es ist noch keine gespeichert.
    fn stelle(&self) -> Result<Option<Eingangsstelle>, Self::Fehler>;
    /// Was `runde` an `stelle` geändert hat, in EINEM Schritt: Eine neue Marke
    /// ohne die neuen Offenen verlöre Mails.
    fn runde_merken(
        &self,
        stelle: &Eingangsstelle,
        runde: Eingangsrunde,
    ) -> Result<bool, Self::Fehler>;
    /// Gleich geht eine Anfrage mit dieser Mail hinaus. Gilt, bis sie
    /// abgeschlossen ist.
    fn unterwegs_merken(&self, kennung: &str) -> Result<(), Self::Fehler>;
    /// Die offenen, die der Empfänger vielleicht schon hat.
    fn unterwegs(&self) -> Result<HashSet<String>, Self::Fehler>;
    /// Diese Mail ist nicht mehr offen. Außer bei [`Abschluss::Weg`] kommt sie
    /// zu den bekannten. Dass der Empfänger sie hat, ist auch zu merken, wenn
    /// die Antwort `false` ist.
    fn abschliessen(&self, mail: &Eingangsmail, wie: &Abschluss) -> Result<bool, Self::Fehler>;
    /// Das Nachholen ist geklärt: Offen ist, was in `stelle` steht, die
    /// unklaren muss ein Mensch finden können, und [`Abholkonto::erbt`] ist ab
    /// jetzt leer. In EINEM Schritt.
    fn erbe_antreten(&self, stelle: &Eingangsstelle, erbe: &Erbe) -> Result<bool, Self::Fehler>;
    /// Ein anderes Gerät ist dran, oder jemand schaltete ab: Das Konto ist aus,
    /// die eigene Marke vergessen.
    fn abgeloest(&self) -> Result<(), Self::Fehler>;
}

#[derive(Debug, Error)]
pub enum Stoerung<F: Display> {
    #[error(transparent)]
    Postfach(#[from] Postfachfehler),
    #[error("{0}")]
    Speicher(F),
}

/// Was zwischen zwei Runden im Speicher bleibt. Je Konto eines, solange der
/// Dienst läuft.
#[derive(Default)]
pub struct Gedaechtnis {
    /// Die Stelle und die Einschaltung, zu der sie gehört. Leer nach jeder
    /// Runde, die nicht zu Ende kam: Dann gilt, was gespeichert ist.
    stelle: Option<(i64, Eingangsstelle)>,
    /// Offene, die der Empfänger vielleicht schon hat, und die Einschaltung
    /// dazu.
    unklar: Option<(i64, HashSet<String>)>,
    /// Was zuletzt beim Server hinterlegt ist, und unter welcher Einschaltung.
    hinterlegt: Option<(i64, Uebergabestand)>,
}

impl Gedaechtnis {
    /// Nach einem Fehler beim Speichern und bei jedem ausgeschalteten Konto.
    pub fn stelle_verwerfen(&mut self) {
        self.stelle = None;
    }

    fn ist_unklar(&self, kennung: &str) -> bool {
        self.unklar
            .as_ref()
            .is_some_and(|(_, unklare)| unklare.contains(kennung))
    }

    fn unklar_setzen(&mut self, kennung: &str, unklar: bool) {
        if let Some((_, unklare)) = &mut self.unklar {
            if unklar {
                unklare.insert(kennung.to_owned());
            } else {
                unklare.remove(kennung);
            }
        }
    }
}

/// Eine laufende Runde.
pub struct Runde {
    stelle: Eingangsstelle,
    /// Die Mail, die zuletzt als unterwegs vermerkt ist.
    unterwegs: Option<String>,
}

impl Runde {
    pub fn stelle(&self) -> &Eingangsstelle {
        &self.stelle
    }

    /// Die älteste zuerst.
    pub fn offene(&self) -> Vec<Eingangsmail> {
        self.stelle.offen.clone()
    }
}

/// Wie eine Runde beginnt.
pub enum Beginn {
    Runde(Runde),
    /// Das Konto ist aus oder inzwischen anders eingeschaltet.
    Aus,
    /// Übernommen, und das vorige Gerät ist noch nicht sicher fertig.
    Wartet(Duration),
    /// Was es offen ließ, ist jetzt offen. Gleich die nächste Runde beginnen.
    Geerbt,
}

/// Die Erlaubnis für EINEN Versuch.
#[must_use = "danach muss der Versuch folgen"]
#[derive(Debug)]
pub struct Freigabe {
    kennung: String,
    /// Der Empfänger kann sie schon von einem früheren Versuch haben.
    schon_unklar: bool,
}

pub struct Regeln<'a, S> {
    pub postfach: &'a dyn Postfach,
    pub speicher: &'a S,
    pub konto: Abholkonto<'a>,
    pub gedaechtnis: &'a mut Gedaechtnis,
    /// Erfährt, was gerade beginnt. Für eine Wache, die merkt, wenn es hängt.
    pub schritt: &'a (dyn Fn(&'static str) + Send + Sync),
}

impl<S: Speicher> Regeln<'_, S> {
    pub async fn beginnen(&mut self) -> Result<Beginn, Stoerung<S::Fehler>> {
        let einschaltung = self.konto.einschaltung;
        if self.gedaechtnis.unklar.as_ref().map(|(wann, _)| *wann) != Some(einschaltung) {
            let unterwegs = self.speicher.unterwegs().map_err(Stoerung::Speicher)?;
            self.gedaechtnis.unklar = Some((einschaltung, unterwegs));
        }
        (self.schritt)("nach der Marke fragen");
        if !self.marke_steht().await? {
            self.abgeben(None).await;
            return Ok(Beginn::Aus);
        }
        let wartet = self.konto.ab.map_or(0, |ab| ab - jetzt_ms());
        if let Ok(wartet @ 1..) = u64::try_from(wartet) {
            return Ok(Beginn::Wartet(Duration::from_millis(wartet)));
        }
        if let Some(vorgaenger) = self.konto.erbt {
            self.erben(vorgaenger).await?;
            return Ok(Beginn::Geerbt);
        }

        let mut stelle = match self.gemerkte_stelle() {
            Some(stelle) => stelle,
            None => self.gespeicherte_stelle()?.unwrap_or_default(),
        };
        let vorher = (stelle.pfad.clone(), stelle.bestand, stelle.marke.clone());
        (self.schritt)("nach neuen Mails fragen");
        let gefunden = self.postfach.neue(self.konto.id, &mut stelle).await?;
        // Eine stille Runde schreibt nicht: Der Speicher wartet jedes Mal auf
        // die Platte.
        let still = gefunden == Eingangsrunde::default()
            && vorher == (stelle.pfad.clone(), stelle.bestand, stelle.marke.clone());
        if !still
            && !self
                .speicher
                .runde_merken(&stelle, gefunden)
                .map_err(Stoerung::Speicher)?
        {
            return Ok(Beginn::Aus);
        }
        if gefunden.neu_nummeriert {
            // Die alten Kennungen meinen jetzt andere Mails.
            self.gedaechtnis.unklar = Some((einschaltung, HashSet::new()));
        }
        Ok(Beginn::Runde(Runde {
            stelle,
            unterwegs: None,
        }))
    }

    /// Läuft das Konto noch unter dieser Einschaltung? Vor jeder Mail zu
    /// fragen; wenn nicht, ist die Runde zu Ende.
    pub fn gilt(&self) -> Result<bool, Stoerung<S::Fehler>> {
        self.speicher.gilt().map_err(Stoerung::Speicher)
    }

    /// Darf diese Mail jetzt hinaus? Unmittelbar vor jedem Versuch zu fragen,
    /// auch vor jeder Wiederholung; danach kommt nur noch der Versuch selbst,
    /// und er endet nach [`UEBERGABE_HOECHSTENS`].
    ///
    /// `None`: Sie bleibt offen, und die Runde ist zu Ende. Was das nächste
    /// Gerät wissen muss, ist dann schon hinterlegt.
    pub async fn darf_hinaus(
        &mut self,
        runde: &mut Runde,
        mail: &Eingangsmail,
    ) -> Result<Option<Freigabe>, Stoerung<S::Fehler>> {
        if runde.unterwegs.as_ref() != Some(&mail.kennung) {
            self.speicher
                .unterwegs_merken(&mail.kennung)
                .map_err(Stoerung::Speicher)?;
            runde.unterwegs = Some(mail.kennung.clone());
        }
        if !self.gilt()? {
            return Ok(None);
        }
        self.hinterlegen(&runde.stelle, Some(&mail.kennung)).await?;
        if !self.marke_steht_noch().await? {
            self.abgeben(Some(&runde.stelle)).await;
            return Ok(None);
        }
        let schon_unklar = self.gedaechtnis.ist_unklar(&mail.kennung);
        self.gedaechtnis.unklar_setzen(&mail.kennung, true);
        Ok(Some(Freigabe {
            kennung: mail.kennung.clone(),
            schon_unklar,
        }))
    }

    /// Der Versuch ist vorbei, und die Mail bleibt offen. `vielleicht_da`: Der
    /// Empfänger kann sie trotzdem haben, etwa nach einer Frist ohne Antwort.
    pub fn nicht_angekommen(&mut self, freigabe: Freigabe, vielleicht_da: bool) {
        self.gedaechtnis
            .unklar_setzen(&freigabe.kennung, freigabe.schon_unklar || vielleicht_da);
    }

    /// Diese Mail ist nicht mehr offen. `false`: Die Runde ist zu Ende.
    pub fn abschliessen(
        &mut self,
        runde: &mut Runde,
        mail: &Eingangsmail,
        wie: &Abschluss,
    ) -> Result<bool, Stoerung<S::Fehler>> {
        self.gedaechtnis.unklar_setzen(&mail.kennung, false);
        let gemerkt = self
            .speicher
            .abschliessen(mail, wie)
            .map_err(Stoerung::Speicher)?;
        if *wie == Abschluss::Weg {
            runde.stelle.weg(mail);
        } else {
            runde.stelle.erledigt(mail);
        }
        Ok(gemerkt)
    }

    /// Alle offenen sind durch. Nur dann zu rufen.
    pub async fn beenden(&mut self, runde: Runde) -> Result<(), Stoerung<S::Fehler>> {
        self.hinterlegen(&runde.stelle, None).await?;
        self.gedaechtnis.stelle = Some((self.konto.einschaltung, runde.stelle));
        Ok(())
    }

    fn gemerkte_stelle(&mut self) -> Option<Eingangsstelle> {
        self.gedaechtnis
            .stelle
            .take()
            .filter(|(einschaltung, _)| *einschaltung == self.konto.einschaltung)
            .map(|(_, stelle)| stelle)
    }

    fn gespeicherte_stelle(&self) -> Result<Option<Eingangsstelle>, Stoerung<S::Fehler>> {
        self.speicher.stelle().map_err(Stoerung::Speicher)
    }

    /// Fragt nach der Marke und schaltet ab, wenn sie nicht mehr gilt. Ein
    /// Fehler heißt nie „aus“.
    async fn marke_steht(&self) -> Result<bool, Stoerung<S::Fehler>> {
        let gilt = self
            .postfach
            .marke_gilt(self.konto.id, self.konto.marke)
            .await?;
        if !gilt {
            tracing::warn!(
                konto = self.konto.name,
                "die Marke fehlt oder gehört einem anderen Gerät"
            );
            self.speicher.abgeloest().map_err(Stoerung::Speicher)?;
        }
        Ok(gilt)
    }

    /// Dasselbe unmittelbar vor einer Übergabe. Kam die Antwort erst nach einem
    /// Ruhezustand an, sagt sie nichts mehr und zählt nicht.
    async fn marke_steht_noch(&self) -> Result<bool, Stoerung<S::Fehler>> {
        loop {
            let gefragt = SystemTime::now();
            if !self.marke_steht().await? {
                return Ok(false);
            }
            if gefragt.elapsed().map_or(true, |alt| alt <= MARKE_ALT) {
                return Ok(true);
            }
        }
    }

    /// Hinterlegt beim Server, was weitergereicht ist, wenn es sich geändert
    /// hat. `gleich` ist die Mail, die danach hinausgeht. Misslingt es, geht
    /// nichts hinaus: Wer übernimmt, reichte sie sonst noch einmal weiter.
    async fn hinterlegen(
        &mut self,
        stelle: &Eingangsstelle,
        gleich: Option<&str>,
    ) -> Result<(), Stoerung<S::Fehler>> {
        let Some(marke) = self.konto.marke else {
            return Ok(());
        };
        let stand = Uebergabestand::aus_stelle(stelle, |kennung| {
            gleich == Some(kennung) || self.gedaechtnis.ist_unklar(kennung)
        });
        let Some(stand) = stand.map(|stand| (self.konto.einschaltung, stand)) else {
            return Ok(());
        };
        if self.gedaechtnis.hinterlegt.as_ref() == Some(&stand) || !self.gilt()? {
            return Ok(());
        }
        self.gedaechtnis.hinterlegt = None;
        let geschrieben = self
            .postfach
            .stand_hinterlegen(self.konto.id, marke, &stand.1)
            .await;
        if let Err(Postfachfehler::GehtNicht(grund)) = &geschrieben {
            // Der Server nimmt ihn nicht. Steht auch kein früherer mehr da,
            // darf es ohne weitergehen: Wer übernimmt, erfährt dann, dass
            // niemand es weiß. Ein veralteter dagegen gäbe Mails doppelt aus.
            self.postfach.stand_loeschen(self.konto.id, marke).await?;
            tracing::warn!(
                konto = self.konto.name,
                grund,
                "der Mailserver nimmt keinen Übergabestand an; ein Gerätewechsel holt nichts nach"
            );
        } else {
            geschrieben?;
        }
        self.gedaechtnis.hinterlegt = Some(stand);
        Ok(())
    }

    /// Ein anderes Gerät ist dran: Sagt ihm ein letztes Mal, was offen blieb.
    /// Gelingt es nicht, gilt dort der Stand von vor der letzten Übergabe.
    async fn abgeben(&mut self, stelle: Option<&Eingangsstelle>) {
        // Wer selbst noch nichts nachgeholt hat, hat auch nichts zu sagen: Es
        // gilt, was das Gerät davor hinterließ.
        let (Some(marke), None) = (self.konto.marke, self.konto.erbt) else {
            return;
        };
        (self.schritt)("den Stand für das nächste Gerät hinterlegen");
        let stelle = stelle
            .cloned()
            .or_else(|| self.gemerkte_stelle())
            .or_else(|| self.gespeicherte_stelle().ok().flatten());
        let stand = stelle.and_then(|stelle| {
            Uebergabestand::aus_stelle(&stelle, |kennung| self.gedaechtnis.ist_unklar(kennung))
        });
        self.gedaechtnis.hinterlegt = None;
        if let Err(fehler) = self
            .postfach
            .stand_abgeben(self.konto.id, marke, stand.as_ref())
            .await
        {
            tracing::warn!(konto = self.konto.name, %fehler, "der letzte Stand ist nicht hinterlegt");
        }
    }

    /// Das vorige Gerät ist sicher fertig: nachholen, was es offen ließ.
    async fn erben(&mut self, vorgaenger: &[String]) -> Result<(), Stoerung<S::Fehler>> {
        (self.schritt)("nachsehen, was das vorige Gerät offen ließ");
        let mut stelle = self.gespeicherte_stelle()?.unwrap_or_default();
        let erbe = self
            .postfach
            .erben(self.konto.id, vorgaenger, &mut stelle)
            .await?;
        if !self
            .speicher
            .erbe_antreten(&stelle, &erbe)
            .map_err(Stoerung::Speicher)?
        {
            return Ok(());
        }
        // Erst der eigene Stand, dann der alte weg: Dazwischen darf wieder ein
        // anderes Gerät übernehmen.
        self.hinterlegen(&stelle, None).await?;
        for alte in vorgaenger {
            if let Err(fehler) = self.postfach.stand_loeschen(self.konto.id, alte).await {
                tracing::warn!(konto = self.konto.name, %fehler, "ein alter Stand blieb beim Server");
            }
        }
        Ok(())
    }
}
