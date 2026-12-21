//! Ein Konto: neue Mails finden und weiterreichen.
//!
//! Eine Runde fragt zuerst nach der Marke, dann nach neuen Mails, und geht die
//! offenen durch, die älteste zuerst. Abgehakt ist eine Mail erst nach der
//! Zusage von nanohive. Bleibt eine liegen, kommen die späteren trotzdem
//! durch; sie steht weiter unter den offenen.
//!
//! **Im Zweifel geht nichts hinaus.** Fehlt die Marke, ist das Konto aus, und
//! zwar bis ein Mensch es wieder einschaltet: So schaltet jedes Gerät ab. Ist
//! der Mailserver nicht zu erreichen, weiß niemand, ob sie noch steht, also
//! wartet auch, was schon geholt ist. Gefragt wird unmittelbar vor **jeder**
//! Übergabe, auch vor jeder Wiederholung (#11714).
//!
//! **Ein Gerätewechsel verliert nichts.** Vor jeder Übergabe liegt beim Server,
//! was schon weitergereicht ist (`mail_core::uebergabestand`). Wer übernimmt,
//! wartet, bis die letzte Anfrage des vorigen Geräts vorbei sein muss, und holt
//! dann genau den Rest nach.
//!
//! **Eine Runde darf jederzeit abbrechen.** Kommt sie nicht voran, verwirft
//! [`Wache`] sie, und die nächste liest die Stelle aus der Datenbank. Was nicht
//! abgehakt ist, kommt mit derselben Id noch einmal.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use mail_core::UEBERNAHME_WARTET;
use mail_core::eingang::{Eingangslesung, Eingangsmail, Eingangsrunde, Eingangsstelle};
use mail_core::uebergabestand::{Erbe, Uebergabestand};
use serde_json::Value;
use thiserror::Error;
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::ablage::{Ablage, Abschluss, Kanalkonto, jetzt_ms};
use crate::nanohive::{ANTWORT_FRIST, Kontostand, Nanohive, Uebergabe};
use crate::post::Post;
use crate::postfach::{FRIST, Postfach, Postfachfehler};
use crate::wache::{Haengt, Wache};

/// Größere Mails bekommt nanohive nicht. Sie liegen beim Lesen ganz im
/// Speicher, und üblich sind bei Mailservern 25 bis 50 MB.
pub const MAIL_HOECHSTENS: usize = 64 * 1024 * 1024;

/// So oft darf ein Server eine Mail nicht herausgeben, bevor es ohne sie
/// weitergeht.
const LESEVERSUCHE: u32 = 5;

/// Nach einem abgelehnten Passwort: Manche sperren ein Konto nach wenigen
/// falschen.
const NACH_ABLEHNUNG: Duration = Duration::from_secs(300);
const NACH_AUSFALL: Duration = Duration::from_secs(30);
/// So oft wird ein ausgeschaltetes Konto angesehen. nanohive erfährt davon nur
/// den Zustand.
const AUSGESCHALTETE: Duration = Duration::from_secs(15 * 60);

/// So lange vor der Übergabe darf die Frage nach der Marke gestellt sein. Die
/// Frage selbst bricht nach [`FRIST`] ab, aber deren Uhr steht im Ruhezustand
/// still; deshalb zählt hier die Wanduhr.
const MARKE_ALT: Duration = Duration::from_secs(FRIST.as_secs() + 5);

// Darauf verlässt sich, wer übernimmt: So lange nach dem Wechsel der Marke ist
// die letzte Anfrage des vorigen Geräts vorbei.
const _: () = assert!(MARKE_ALT.as_secs() + ANTWORT_FRIST.as_secs() < UEBERNAHME_WARTET.as_secs());

pub struct Abholer {
    pub konto_id: String,
    pub ablage: Arc<Ablage>,
    pub postfach: Arc<dyn Postfach>,
    pub nanohive: Arc<Nanohive>,
    pub takt: Duration,
    pub wache: Wache,
    pub max_text: usize,
    /// Nur eine Mail zur Zeit im Speicher, über alle Konten.
    pub lesesperre: Arc<Semaphore>,
}

#[derive(Debug, Error)]
enum Stoerung {
    #[error(transparent)]
    Postfach(#[from] Postfachfehler),
    #[error("kanal.sqlite3: {0}")]
    Ablage(#[from] rusqlite::Error),
}

#[derive(Debug, PartialEq, Eq)]
enum Weiter {
    Naechste,
    /// Die Runde ist zu Ende: abgeschaltet, oder der Server nummeriert neu.
    Ende,
    /// Die eigene Marke gilt nicht mehr.
    Abgeloest,
}

/// Was zwischen zwei Runden im Speicher bleibt.
#[derive(Default)]
struct Merkposten {
    /// Die Stelle und die Einschaltung, zu der sie gehört. Leer nach jedem
    /// Fehler beim Schreiben: Dann gilt, was in der Datenbank steht.
    stelle: Option<(i64, Eingangsstelle)>,
    versuche: HashMap<String, u32>,
    gemeldet: Option<Kontostand>,
    /// Offene, die nanohive vielleicht schon hat, und die Einschaltung dazu.
    unklar: Option<(i64, HashSet<String>)>,
    /// Was zuletzt beim Server hinterlegt ist, und unter welcher Einschaltung.
    hinterlegt: Option<(i64, Uebergabestand)>,
}

impl Merkposten {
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

impl Abholer {
    /// Läuft, bis es das Konto nicht mehr gibt.
    pub async fn laufen(self) {
        let mut posten = Merkposten::default();
        let mut angesehen: Option<Instant> = None;
        loop {
            let konto = match self.ablage.konto(&self.konto_id) {
                Ok(Some(konto)) => konto,
                Ok(None) => return,
                Err(fehler) => {
                    tracing::error!(konto_id = self.konto_id, %fehler, "kanal.sqlite3");
                    tokio::time::sleep(NACH_AUSFALL).await;
                    continue;
                }
            };
            if konto.an {
                angesehen = None;
            } else {
                posten.stelle = None;
                if angesehen.is_some_and(|wann| wann.elapsed() < AUSGESCHALTETE) {
                    tokio::time::sleep(self.takt).await;
                    continue;
                }
                angesehen = Some(Instant::now());
            }
            let beginn = Instant::now();
            let durchgang = self.durchgang(&konto, &mut posten);
            let pause = match self.wache.bewachen(durchgang).await {
                Ok(pause) => pause,
                Err(Haengt { schritt }) => {
                    tracing::warn!(
                        konto = konto.name,
                        schritt,
                        sekunden = beginn.elapsed().as_secs(),
                        "die Runde hängt; sie beginnt neu"
                    );
                    self.takt
                }
            };
            tokio::time::sleep(pause).await;
        }
    }

    /// Einmal nach dem Konto sehen. Sagt, wie lange danach Ruhe sein soll.
    async fn durchgang(&self, konto: &Kanalkonto, posten: &mut Merkposten) -> Duration {
        let ergebnis = if konto.an {
            self.runde(konto, posten).await
        } else {
            self.ansehen(konto, posten).await
        };
        match ergebnis {
            Ok(pause) => pause,
            Err(stoerung) => self.gestoert(konto, &stoerung, posten).await,
        }
    }

    /// Ein ausgeschaltetes Konto: nur der Zustand.
    async fn ansehen(
        &self,
        konto: &Kanalkonto,
        posten: &mut Merkposten,
    ) -> Result<Duration, Stoerung> {
        self.wache.schritt("beim Mailserver anmelden");
        self.postfach.pruefen(&self.konto_id).await?;
        self.melden(konto, Kontostand::Gut, None, posten).await;
        Ok(self.takt)
    }

    /// Sagt nanohive, was los ist, und wie lange Ruhe sein soll.
    async fn gestoert(
        &self,
        konto: &Kanalkonto,
        stoerung: &Stoerung,
        posten: &mut Merkposten,
    ) -> Duration {
        let grund = stoerung.to_string();
        let (stand, pause) = match stoerung {
            Stoerung::Ablage(_) => {
                tracing::error!(konto = konto.name, grund, "die Datenbank des Dienstes");
                posten.stelle = None;
                return NACH_AUSFALL;
            }
            Stoerung::Postfach(Postfachfehler::Anmeldung(_)) => {
                (Kontostand::AnmeldungNoetig, NACH_ABLEHNUNG)
            }
            Stoerung::Postfach(_) => (
                Kontostand::Unerreichbar,
                NACH_AUSFALL.min(self.takt.max(Duration::from_secs(1))),
            ),
        };
        tracing::warn!(konto = konto.name, grund, "das Postfach ist gestört");
        self.melden(konto, stand, Some(&grund), posten).await;
        pause
    }

    /// Meldet den Zustand, wenn er sich geändert hat.
    async fn melden(
        &self,
        konto: &Kanalkonto,
        stand: Kontostand,
        grund: Option<&str>,
        posten: &mut Merkposten,
    ) {
        if posten.gemeldet == Some(stand) {
            return;
        }
        self.wache.schritt("nanohive den Zustand melden");
        self.nanohive
            .konto_melden(&konto.name, &konto.adresse, stand)
            .await;
        posten.gemeldet = Some(stand);
        if let Err(fehler) = self
            .ablage
            .stand_merken(&self.konto_id, stand.wort(), grund)
        {
            tracing::error!(%fehler, "der Zustand steht nicht in kanal.sqlite3");
        }
    }

    /// Sagt, wie lange danach Ruhe sein soll.
    async fn runde(
        &self,
        konto: &Kanalkonto,
        posten: &mut Merkposten,
    ) -> Result<Duration, Stoerung> {
        if posten.unklar.as_ref().map(|(wann, _)| *wann) != Some(konto.einschaltung) {
            posten.unklar = Some((konto.einschaltung, self.ablage.unterwegs(&self.konto_id)?));
        }
        self.wache.schritt("nach der Marke fragen");
        if !self.marke_steht(konto).await? {
            self.abgeben(konto, posten).await;
            return Ok(self.takt);
        }
        let wartet = konto.ab.map_or(0, |ab| ab - jetzt_ms());
        if let Ok(wartet @ 1..) = u64::try_from(wartet) {
            self.melden(konto, Kontostand::Gut, None, posten).await;
            return Ok(self.takt.min(Duration::from_millis(wartet)));
        }
        if let Some(vorgaenger) = &konto.erbt {
            self.erben(konto, vorgaenger, posten).await?;
            return Ok(Duration::ZERO);
        }

        let gemerkte = posten.stelle.take();
        let mut stelle = match gemerkte {
            Some((einschaltung, stelle)) if einschaltung == konto.einschaltung => stelle,
            _ => self.ablage.stelle(&self.konto_id)?.unwrap_or_default(),
        };
        let vorher = (stelle.pfad.clone(), stelle.bestand, stelle.marke.clone());
        self.wache.schritt("nach neuen Mails fragen");
        let gefunden = self.postfach.neue(&self.konto_id, &mut stelle).await?;
        // Eine stille Runde schreibt nicht: FULL wartet jedes Mal auf die
        // Platte.
        let still = gefunden == Eingangsrunde::default()
            && vorher == (stelle.pfad.clone(), stelle.bestand, stelle.marke.clone());
        if !still
            && !self
                .ablage
                .runde_merken(&self.konto_id, konto.einschaltung, &stelle, gefunden)?
        {
            return Ok(self.takt);
        }
        if gefunden.neu_nummeriert {
            // Die alten Kennungen meinen jetzt andere Mails.
            posten.unklar = Some((konto.einschaltung, HashSet::new()));
        }
        self.melden(konto, Kontostand::Gut, None, posten).await;

        for mail in stelle.offen.clone() {
            match self.eine(konto, &mut stelle, &mail, posten).await? {
                Weiter::Naechste => {}
                Weiter::Ende => return Ok(self.takt),
                Weiter::Abgeloest => {
                    posten.stelle = Some((konto.einschaltung, stelle));
                    self.abgeben(konto, posten).await;
                    return Ok(self.takt);
                }
            }
        }
        self.hinterlegen(konto, &stelle, posten, None).await?;
        posten.stelle = Some((konto.einschaltung, stelle));
        Ok(self.takt)
    }

    /// Fragt nach der Marke und schaltet ab, wenn sie nicht mehr gilt. Ein
    /// Fehler heißt nie „aus“.
    async fn marke_steht(&self, konto: &Kanalkonto) -> Result<bool, Stoerung> {
        let gilt = self
            .postfach
            .marke_gilt(&self.konto_id, konto.marke.as_deref())
            .await?;
        if !gilt {
            tracing::warn!(
                konto = konto.name,
                "die Marke fehlt oder gehört einem anderen Gerät"
            );
            self.ablage.ausschalten(
                &self.konto_id,
                Some(konto.einschaltung),
                "Auf einem anderen Gerät abgeschaltet oder übernommen.",
            )?;
            self.ablage.marke_vergessen(&self.konto_id)?;
        }
        Ok(gilt)
    }

    /// Fragt unmittelbar vor einer Übergabe nach der Marke. Kam die Antwort
    /// erst nach einem Ruhezustand an, sagt sie nichts mehr und zählt nicht.
    async fn darf_hinaus(&self, konto: &Kanalkonto) -> Result<bool, Stoerung> {
        loop {
            let gefragt = SystemTime::now();
            if !self.marke_steht(konto).await? {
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
        &self,
        konto: &Kanalkonto,
        stelle: &Eingangsstelle,
        posten: &mut Merkposten,
        gleich: Option<&str>,
    ) -> Result<(), Stoerung> {
        let Some(marke) = &konto.marke else {
            return Ok(());
        };
        let stand = Uebergabestand::aus_stelle(stelle, |kennung| {
            gleich == Some(kennung) || posten.ist_unklar(kennung)
        });
        let Some(stand) = stand.map(|stand| (konto.einschaltung, stand)) else {
            return Ok(());
        };
        if posten.hinterlegt.as_ref() == Some(&stand)
            || !self.ablage.gilt(&self.konto_id, konto.einschaltung)?
        {
            return Ok(());
        }
        posten.hinterlegt = None;
        let geschrieben = self
            .postfach
            .stand_hinterlegen(&self.konto_id, marke, &stand.1)
            .await;
        if let Err(Postfachfehler::GehtNicht(grund)) = &geschrieben {
            // Der Server nimmt ihn nicht. Steht auch kein früherer mehr da,
            // darf es ohne weitergehen: Wer übernimmt, erfährt dann, dass
            // niemand es weiß. Ein veralteter dagegen gäbe Mails doppelt aus.
            self.postfach.stand_loeschen(&self.konto_id, marke).await?;
            tracing::warn!(
                konto = konto.name,
                grund,
                "der Mailserver nimmt keinen Übergabestand an; ein Gerätewechsel holt nichts nach"
            );
        } else {
            geschrieben?;
        }
        posten.hinterlegt = Some(stand);
        Ok(())
    }

    /// Ein anderes Gerät ist dran: Sagt ihm ein letztes Mal, was offen blieb.
    /// Gelingt es nicht, gilt dort der Stand von vor der letzten Übergabe.
    async fn abgeben(&self, konto: &Kanalkonto, posten: &mut Merkposten) {
        // Wer selbst noch nichts nachgeholt hat, hat auch nichts zu sagen: Es
        // gilt, was das Gerät davor hinterließ.
        let (Some(marke), None) = (&konto.marke, &konto.erbt) else {
            return;
        };
        self.wache
            .schritt("den Stand für das nächste Gerät hinterlegen");
        let stelle = match posten.stelle.take() {
            Some((einschaltung, stelle)) if einschaltung == konto.einschaltung => Some(stelle),
            _ => self.ablage.stelle(&self.konto_id).ok().flatten(),
        };
        let stand = stelle.and_then(|stelle| {
            Uebergabestand::aus_stelle(&stelle, |kennung| posten.ist_unklar(kennung))
        });
        posten.hinterlegt = None;
        if let Err(fehler) = self
            .postfach
            .stand_abgeben(&self.konto_id, marke, stand.as_ref())
            .await
        {
            tracing::warn!(konto = konto.name, %fehler, "der letzte Stand ist nicht hinterlegt");
        }
    }

    /// Das vorige Gerät ist sicher fertig: nachholen, was es offen ließ.
    async fn erben(
        &self,
        konto: &Kanalkonto,
        vorgaenger: &[String],
        posten: &mut Merkposten,
    ) -> Result<(), Stoerung> {
        self.wache
            .schritt("nachsehen, was das vorige Gerät offen ließ");
        let mut stelle = self.ablage.stelle(&self.konto_id)?.unwrap_or_default();
        let erbe = self
            .postfach
            .erben(&self.konto_id, vorgaenger, &mut stelle)
            .await?;
        let geraet = konto.vorgeraet.as_deref().unwrap_or("unbekannt");
        let (unklare, hinweis) = match erbe {
            Erbe::Stand { offen, unklare } => {
                let hinweis = format!(
                    "Von „{geraet}“ übernommen. Offene Mails, die der Dienst nachholt: {offen}. \
                     Beiseitegelegt, weil unklar: {}.",
                    unklare.len()
                );
                (unklare, hinweis)
            }
            Erbe::KeinStand => (
                Vec::new(),
                format!(
                    "Von „{geraet}“ übernommen. Was es schon weitergab, ist nicht bekannt. Was \
                     beim Übernehmen im Eingang lag, gilt als erledigt; „status“ auf „{geraet}“ \
                     zeigt, was dort offen blieb."
                ),
            ),
        };
        let grund = format!(
            "„{geraet}“ war beim Übernehmen gerade dabei. Ob nanohive dort sie hat, ist nicht \
             bekannt."
        );
        tracing::warn!(konto = konto.name, hinweis, "übernommen");
        if !self.ablage.erbe_antreten(
            &self.konto_id,
            konto.einschaltung,
            &stelle,
            &unklare,
            &grund,
            &hinweis,
        )? {
            return Ok(());
        }
        // Erst der eigene Stand, dann der alte weg: Dazwischen darf wieder ein
        // anderes Gerät übernehmen.
        self.hinterlegen(konto, &stelle, posten, None).await?;
        for alte in vorgaenger {
            if let Err(fehler) = self.postfach.stand_loeschen(&self.konto_id, alte).await {
                tracing::warn!(konto = konto.name, %fehler, "ein alter Stand blieb beim Server");
            }
        }
        Ok(())
    }

    async fn eine(
        &self,
        konto: &Kanalkonto,
        stelle: &mut Eingangsstelle,
        mail: &Eingangsmail,
        posten: &mut Merkposten,
    ) -> Result<Weiter, Stoerung> {
        self.wache.schritt("die nächste Mail beginnen");
        if !self.ablage.gilt(&self.konto_id, konto.einschaltung)? {
            return Ok(Weiter::Ende);
        }
        let abschluss = match self.holen(konto, stelle, mail).await {
            Ok(Geholt::Post(post)) => {
                match self.uebergeben(konto, stelle, mail, &post, posten).await? {
                    Uebergeben::Fertig(abschluss) => abschluss,
                    Uebergeben::Nicht(weiter) => return Ok(weiter),
                }
            }
            Ok(Geholt::Fertig(abschluss)) => abschluss,
            Ok(Geholt::NeuNummeriert) => return Ok(Weiter::Ende),
            Err(Stoerung::Postfach(Postfachfehler::GehtNicht(grund))) => {
                let versuche = posten.versuche.entry(mail.kennung.clone()).or_default();
                *versuche += 1;
                if *versuche < LESEVERSUCHE {
                    tracing::warn!(konto = konto.name, grund, "eine Mail ist nicht lesbar");
                    return Ok(Weiter::Naechste);
                }
                Abschluss::Beiseite {
                    id: None,
                    betreff: None,
                    grund: format!("Der Mailserver gibt sie nicht heraus: {grund}"),
                }
            }
            Err(fehler) => return Err(fehler),
        };
        posten.versuche.remove(&mail.kennung);
        posten.unklar_setzen(&mail.kennung, false);
        if let Abschluss::Beiseite { id, grund, .. } = &abschluss {
            tracing::error!(
                konto = konto.name,
                mail = id.as_deref(),
                grund,
                "eine Mail geht nicht an nanohive; sie bleibt im Eingang"
            );
        }
        let gemerkt =
            self.ablage
                .abschliessen(&self.konto_id, konto.einschaltung, mail, &abschluss)?;
        if abschluss == Abschluss::Weg {
            stelle.weg(mail);
        } else {
            stelle.erledigt(mail);
        }
        Ok(if gemerkt {
            Weiter::Naechste
        } else {
            Weiter::Ende
        })
    }

    async fn holen(
        &self,
        konto: &Kanalkonto,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Result<Geholt, Stoerung> {
        let zu_gross = |bytes: usize| {
            Geholt::Fertig(Abschluss::Beiseite {
                id: None,
                betreff: None,
                grund: format!(
                    "Sie hat {} MiB, mehr als {} nimmt der Dienst nicht.",
                    bytes.div_ceil(1024 * 1024),
                    MAIL_HOECHSTENS / 1024 / 1024
                ),
            })
        };
        self.wache.schritt("nach der Größe einer Mail fragen");
        let angekuendigt = self
            .postfach
            .groesse(&self.konto_id, stelle, mail)
            .await?
            .map_or(0, |bytes| bytes as usize);
        if angekuendigt > MAIL_HOECHSTENS {
            return Ok(zu_gross(angekuendigt));
        }

        self.wache
            .schritt("warten, bis ein anderes Konto gelesen hat");
        let _allein = self.lesesperre.acquire().await;
        self.wache.schritt("eine Mail lesen");
        let post = match self.postfach.lesen(&self.konto_id, stelle, mail).await? {
            Eingangslesung::Post(post) => post,
            Eingangslesung::Weg => return Ok(Geholt::Fertig(Abschluss::Weg)),
            Eingangslesung::NeuNummeriert => return Ok(Geholt::NeuNummeriert),
        };
        if post.roh.len() > MAIL_HOECHSTENS {
            return Ok(zu_gross(post.roh.len()));
        }
        if self.ablage.ist_uebergeben(&self.konto_id, &post.id)? {
            return Ok(Geholt::Fertig(Abschluss::Uebergeben(post.id)));
        }
        self.wache.schritt("eine Mail zerlegen");
        let (id, max_text) = (post.id, self.max_text);
        let konto = konto.clone();
        // Auf einem eigenen Faden: 64 MiB zu zerlegen hielte die anderen auf,
        // und eine Panik über einer kranken Mail träfe das ganze Konto.
        let gelesen =
            tokio::task::spawn_blocking(move || Post::lesen(&post.roh, max_text, konto.zeuge()));
        Ok(match gelesen.await {
            Ok(post) => Geholt::Post(Box::new(post)),
            Err(_) => Geholt::Fertig(Abschluss::Beiseite {
                id: Some(id),
                betreff: None,
                grund: "Sie lässt sich nicht zerlegen.".into(),
            }),
        })
    }

    /// Übergibt die Mail, so lange es dauert, oder bis das Konto aus ist.
    async fn uebergeben(
        &self,
        konto: &Kanalkonto,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
        post: &Post,
        posten: &mut Merkposten,
    ) -> Result<Uebergeben, Stoerung> {
        let id = &post.zettel.id;
        let gespraech = self.ablage.merken(&self.konto_id, &post.zettel)?;
        let mut nachricht: Value = post.nachricht(&gespraech);
        let mut gekuerzt = false;
        let mut unklar = posten.ist_unklar(&mail.kennung);
        // Einmal für alle Versuche: Auch wer nur noch wiederholt, hängt.
        self.wache.schritt("eine Mail an nanohive übergeben");
        self.ablage
            .unterwegs_merken(&self.konto_id, &mail.kennung)?;
        loop {
            if !self.ablage.gilt(&self.konto_id, konto.einschaltung)? {
                return Ok(Uebergeben::Nicht(Weiter::Ende));
            }
            self.hinterlegen(konto, stelle, posten, Some(&mail.kennung))
                .await?;
            // Danach kommt nur noch die Übergabe selbst.
            if !self.darf_hinaus(konto).await? {
                return Ok(Uebergeben::Nicht(Weiter::Abgeloest));
            }
            posten.unklar_setzen(&mail.kennung, true);
            let grund = match self.nanohive.uebergeben(&konto.name, id, &nachricht).await {
                Uebergabe::Genommen => {
                    // Nur die Prüfsumme: Was in der Mail steht, gehört nicht
                    // ins Journal.
                    tracing::info!(
                        konto = konto.name,
                        mail = id,
                        "eine Mail ist an nanohive übergeben"
                    );
                    return Ok(Uebergeben::Fertig(Abschluss::Uebergeben(id.clone())));
                }
                Uebergabe::Spaeter {
                    pause,
                    vielleicht_da,
                } => {
                    unklar |= vielleicht_da;
                    posten.unklar_setzen(&mail.kennung, unklar);
                    self.wache.pause(pause);
                    tokio::time::sleep(pause).await;
                    continue;
                }
                Uebergabe::ZuGross if !gekuerzt => {
                    tracing::warn!(konto = konto.name, mail = id, "gekürzt, sie war zu groß");
                    posten.unklar_setzen(&mail.kennung, unklar);
                    nachricht = post.kurz(&gespraech);
                    gekuerzt = true;
                    continue;
                }
                Uebergabe::ZuGross => "nanohive ist sie auch gekürzt zu groß.".to_owned(),
                Uebergabe::Abgelehnt(grund) => grund,
            };
            return Ok(Uebergeben::Fertig(Abschluss::Beiseite {
                id: Some(id.clone()),
                betreff: Some(post.zettel.antwort.betreff.clone()),
                grund,
            }));
        }
    }
}

enum Uebergeben {
    Fertig(Abschluss),
    /// Die Mail bleibt offen.
    Nicht(Weiter),
}

enum Geholt {
    Post(Box<Post>),
    Fertig(Abschluss),
    NeuNummeriert,
}
