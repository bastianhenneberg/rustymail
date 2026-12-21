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
//! wartet auch, was schon geholt ist.
//!
//! **Eine Runde darf jederzeit abbrechen.** Kommt sie nicht voran, verwirft
//! [`Wache`] sie, und die nächste liest die Stelle aus der Datenbank. Was nicht
//! abgehakt ist, kommt mit derselben Id noch einmal.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use mail_core::eingang::{Eingangslesung, Eingangsmail, Eingangsrunde, Eingangsstelle};
use serde_json::Value;
use thiserror::Error;
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::ablage::{Ablage, Abschluss, Kanalkonto};
use crate::nanohive::{Kontostand, Nanohive, Uebergabe};
use crate::post::Post;
use crate::postfach::{Postfach, Postfachfehler};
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
/// So alt darf die Antwort auf „gilt die Marke?“ werden, während eine Runde
/// auf nanohive wartet.
const MARKE_FRISCH: Duration = Duration::from_secs(60);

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
}

/// Was zwischen zwei Runden im Speicher bleibt.
#[derive(Default)]
struct Merkposten {
    /// Die Stelle und die Einschaltung, zu der sie gehört. Leer nach jedem
    /// Fehler beim Schreiben: Dann gilt, was in der Datenbank steht.
    stelle: Option<(i64, Eingangsstelle)>,
    versuche: HashMap<String, u32>,
    gemeldet: Option<Kontostand>,
}

/// Eine laufende Runde.
struct Runde<'a> {
    konto: &'a Kanalkonto,
    marke_gefragt: Instant,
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
            Ok(()) => self.takt,
            Err(stoerung) => self.gestoert(konto, &stoerung, posten).await,
        }
    }

    /// Ein ausgeschaltetes Konto: nur der Zustand.
    async fn ansehen(&self, konto: &Kanalkonto, posten: &mut Merkposten) -> Result<(), Stoerung> {
        self.wache.schritt("beim Mailserver anmelden");
        self.postfach.pruefen(&self.konto_id).await?;
        self.melden(konto, Kontostand::Gut, None, posten).await;
        Ok(())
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

    async fn runde(&self, konto: &Kanalkonto, posten: &mut Merkposten) -> Result<(), Stoerung> {
        self.wache.schritt("nach der Marke fragen");
        if !self.marke_steht(konto).await? {
            return Ok(());
        }
        let mut runde = Runde {
            konto,
            marke_gefragt: Instant::now(),
        };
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
            return Ok(());
        }
        self.melden(konto, Kontostand::Gut, None, posten).await;

        for mail in stelle.offen.clone() {
            match self.eine(&mut runde, &mut stelle, &mail, posten).await {
                Ok(Weiter::Naechste) => {}
                Ok(Weiter::Ende) => return Ok(()),
                Err(fehler) => return Err(fehler),
            }
        }
        posten.stelle = Some((konto.einschaltung, stelle));
        Ok(())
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

    /// Darf gerade etwas hinaus? Der eigene Schalter ist sofort zu sehen, die
    /// Marke wird nach einer Minute neu gefragt.
    async fn noch_an(&self, runde: &mut Runde<'_>) -> Result<bool, Stoerung> {
        if !self.ablage.gilt(&self.konto_id, runde.konto.einschaltung)? {
            return Ok(false);
        }
        if runde.marke_gefragt.elapsed() < MARKE_FRISCH {
            return Ok(true);
        }
        let steht = self.marke_steht(runde.konto).await?;
        runde.marke_gefragt = Instant::now();
        Ok(steht)
    }

    async fn eine(
        &self,
        runde: &mut Runde<'_>,
        stelle: &mut Eingangsstelle,
        mail: &Eingangsmail,
        posten: &mut Merkposten,
    ) -> Result<Weiter, Stoerung> {
        self.wache.schritt("nach der Marke fragen");
        if !self.noch_an(runde).await? {
            return Ok(Weiter::Ende);
        }
        let abschluss = match self.holen(runde.konto, stelle, mail).await {
            Ok(Geholt::Post(post)) => match self.uebergeben(runde, &post).await? {
                Some(abschluss) => abschluss,
                None => return Ok(Weiter::Ende),
            },
            Ok(Geholt::Fertig(abschluss)) => abschluss,
            Ok(Geholt::NeuNummeriert) => return Ok(Weiter::Ende),
            Err(Stoerung::Postfach(Postfachfehler::GehtNicht(grund))) => {
                let versuche = posten.versuche.entry(mail.kennung.clone()).or_default();
                *versuche += 1;
                if *versuche < LESEVERSUCHE {
                    tracing::warn!(
                        konto = runde.konto.name,
                        grund,
                        "eine Mail ist nicht lesbar"
                    );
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
        if let Abschluss::Beiseite { id, grund, .. } = &abschluss {
            tracing::error!(
                konto = runde.konto.name,
                mail = id.as_deref(),
                grund,
                "eine Mail geht nicht an nanohive; sie bleibt im Eingang"
            );
        }
        let gemerkt =
            self.ablage
                .abschliessen(&self.konto_id, runde.konto.einschaltung, mail, &abschluss)?;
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
        let empfangsserver = konto.empfangsserver.clone();
        // Auf einem eigenen Faden: 64 MiB zu zerlegen hielte die anderen auf,
        // und eine Panik über einer kranken Mail träfe das ganze Konto.
        let gelesen = tokio::task::spawn_blocking(move || {
            Post::lesen(&post.roh, max_text, empfangsserver.as_deref())
        });
        Ok(match gelesen.await {
            Ok(post) => Geholt::Post(Box::new(post)),
            Err(_) => Geholt::Fertig(Abschluss::Beiseite {
                id: Some(id),
                betreff: None,
                grund: "Sie lässt sich nicht zerlegen.".into(),
            }),
        })
    }

    /// Übergibt die Mail, so lange es dauert. `None`: Das Konto ist
    /// inzwischen aus, die Mail bleibt offen.
    async fn uebergeben(
        &self,
        runde: &mut Runde<'_>,
        post: &Post,
    ) -> Result<Option<Abschluss>, Stoerung> {
        let id = &post.zettel.id;
        let gespraech = self.ablage.merken(&self.konto_id, &post.zettel)?;
        let mut nachricht: Value = post.nachricht(&gespraech);
        let mut gekuerzt = false;
        // Einmal für alle Versuche: Auch wer nur noch wiederholt, hängt.
        self.wache.schritt("eine Mail an nanohive übergeben");
        loop {
            let grund = match self
                .nanohive
                .uebergeben(&runde.konto.name, id, &nachricht)
                .await
            {
                Uebergabe::Genommen => {
                    // Nur die Prüfsumme: Was in der Mail steht, gehört nicht
                    // ins Journal.
                    tracing::info!(
                        konto = runde.konto.name,
                        mail = id,
                        "eine Mail ist an nanohive übergeben"
                    );
                    return Ok(Some(Abschluss::Uebergeben(id.clone())));
                }
                Uebergabe::Spaeter(pause) => {
                    self.wache.pause(pause);
                    tokio::time::sleep(pause).await;
                    if self.noch_an(runde).await? {
                        continue;
                    }
                    return Ok(None);
                }
                Uebergabe::ZuGross if !gekuerzt => {
                    tracing::warn!(
                        konto = runde.konto.name,
                        mail = id,
                        "gekürzt, sie war zu groß"
                    );
                    nachricht = post.kurz(&gespraech);
                    gekuerzt = true;
                    continue;
                }
                Uebergabe::ZuGross => "nanohive ist sie auch gekürzt zu groß.".to_owned(),
                Uebergabe::Abgelehnt(grund) => grund,
            };
            return Ok(Some(Abschluss::Beiseite {
                id: Some(id.clone()),
                betreff: Some(post.zettel.antwort.betreff.clone()),
                grund,
            }));
        }
    }
}

enum Geholt {
    Post(Box<Post>),
    Fertig(Abschluss),
    NeuNummeriert,
}
