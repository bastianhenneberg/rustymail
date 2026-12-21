//! Ein Konto: neue Mails finden und weiterreichen.
//!
//! Eine Runde fragt zuerst nach der Marke, dann nach neuen Mails, und geht die
//! offenen durch, die älteste zuerst. Abgehakt ist eine Mail erst nach der
//! Zusage von nanohive. Bleibt eine liegen, kommen die späteren trotzdem
//! durch; sie steht weiter unter den offenen.
//!
//! **Ob eine Mail hinaus darf, entscheidet `mail_abholer::regeln`**: die Frage
//! nach der Marke, der Übergabestand beim Server und das Übernehmen. Hier steht,
//! was nanohive und `kanal.sqlite3` angeht.
//!
//! **Eine Runde darf jederzeit abbrechen.** Kommt sie nicht voran, verwirft
//! [`Wache`] sie, und die nächste liest die Stelle aus der Datenbank. Was nicht
//! abgehakt ist, kommt mit derselben Id noch einmal.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use mail_abholer::eingang::{Eingangslesung, Eingangsmail, Eingangsrunde, Eingangsstelle};
use mail_abholer::regeln::{
    self, Abholkonto, Abschluss, Beginn, Gedaechtnis, Regeln, Runde, Speicher, UEBERGABE_HOECHSTENS,
};
use mail_abholer::uebergabestand::Erbe;
use serde_json::Value;
use thiserror::Error;
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::ablage::{Ablage, Kanalkonto};
use crate::nanohive::{ANTWORT_FRIST, Kontostand, Nanohive, Uebergabe};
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

// Darauf verlässt sich, wer übernimmt.
const _: () = assert!(ANTWORT_FRIST.as_secs() < UEBERGABE_HOECHSTENS.as_secs());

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

impl From<regeln::Stoerung<rusqlite::Error>> for Stoerung {
    fn from(stoerung: regeln::Stoerung<rusqlite::Error>) -> Self {
        match stoerung {
            regeln::Stoerung::Postfach(fehler) => Self::Postfach(fehler),
            regeln::Stoerung::Speicher(fehler) => Self::Ablage(fehler),
        }
    }
}

/// Was zwischen zwei Runden im Speicher bleibt, neben dem [`Gedaechtnis`] der
/// Regeln.
#[derive(Default)]
struct Merkposten {
    versuche: HashMap<String, u32>,
    gemeldet: Option<Kontostand>,
}

/// `kanal.sqlite3`, wie die Regeln es sehen: ein Konto unter der Einschaltung,
/// mit der die Runde begann.
struct Kontospeicher<'a> {
    ablage: &'a Ablage,
    konto: &'a Kanalkonto,
}

impl Speicher for Kontospeicher<'_> {
    type Fehler = rusqlite::Error;

    fn gilt(&self) -> rusqlite::Result<bool> {
        self.ablage
            .gilt(&self.konto.konto_id, self.konto.einschaltung)
    }

    fn stelle(&self) -> rusqlite::Result<Option<Eingangsstelle>> {
        self.ablage.stelle(&self.konto.konto_id)
    }

    fn runde_merken(
        &self,
        stelle: &Eingangsstelle,
        runde: Eingangsrunde,
    ) -> rusqlite::Result<bool> {
        self.ablage
            .runde_merken(&self.konto.konto_id, self.konto.einschaltung, stelle, runde)
    }

    fn unterwegs_merken(&self, kennung: &str) -> rusqlite::Result<()> {
        self.ablage.unterwegs_merken(&self.konto.konto_id, kennung)
    }

    fn unterwegs(&self) -> rusqlite::Result<HashSet<String>> {
        self.ablage.unterwegs(&self.konto.konto_id)
    }

    fn abschliessen(&self, mail: &Eingangsmail, wie: &Abschluss) -> rusqlite::Result<bool> {
        self.ablage
            .abschliessen(&self.konto.konto_id, self.konto.einschaltung, mail, wie)
    }

    fn erbe_antreten(&self, stelle: &Eingangsstelle, erbe: &Erbe) -> rusqlite::Result<bool> {
        let geraet = self.konto.vorgeraet.as_deref().unwrap_or("unbekannt");
        let (unklare, hinweis) = match erbe {
            Erbe::Stand { offen, unklare } => {
                let hinweis = format!(
                    "Von „{geraet}“ übernommen. Offene Mails, die der Dienst nachholt: {offen}. \
                     Beiseitegelegt, weil unklar: {}.",
                    unklare.len()
                );
                (unklare.as_slice(), hinweis)
            }
            Erbe::KeinStand => (
                [].as_slice(),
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
        tracing::warn!(konto = self.konto.name, hinweis, "übernommen");
        self.ablage.erbe_antreten(
            &self.konto.konto_id,
            self.konto.einschaltung,
            stelle,
            unklare,
            &grund,
            &hinweis,
        )
    }

    fn abgeloest(&self) -> rusqlite::Result<()> {
        self.ablage.ausschalten(
            &self.konto.konto_id,
            Some(self.konto.einschaltung),
            "Auf einem anderen Gerät abgeschaltet oder übernommen.",
        )?;
        self.ablage.marke_vergessen(&self.konto.konto_id)
    }
}

type Kontoregeln<'a> = Regeln<'a, Kontospeicher<'a>>;

impl Abholer {
    /// Läuft, bis es das Konto nicht mehr gibt.
    pub async fn laufen(self) {
        let mut posten = Merkposten::default();
        let mut gedaechtnis = Gedaechtnis::default();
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
                gedaechtnis.stelle_verwerfen();
                if angesehen.is_some_and(|wann| wann.elapsed() < AUSGESCHALTETE) {
                    tokio::time::sleep(self.takt).await;
                    continue;
                }
                angesehen = Some(Instant::now());
            }
            let beginn = Instant::now();
            let durchgang = self.durchgang(&konto, &mut posten, &mut gedaechtnis);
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
    async fn durchgang(
        &self,
        konto: &Kanalkonto,
        posten: &mut Merkposten,
        gedaechtnis: &mut Gedaechtnis,
    ) -> Duration {
        let ergebnis = if konto.an {
            self.runde(konto, posten, gedaechtnis).await
        } else {
            self.ansehen(konto, posten).await
        };
        match ergebnis {
            Ok(pause) => pause,
            Err(stoerung) => {
                if matches!(stoerung, Stoerung::Ablage(_)) {
                    gedaechtnis.stelle_verwerfen();
                }
                self.gestoert(konto, &stoerung, posten).await
            }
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
        gedaechtnis: &mut Gedaechtnis,
    ) -> Result<Duration, Stoerung> {
        let speicher = Kontospeicher {
            ablage: &self.ablage,
            konto,
        };
        let schritt = |schritt| self.wache.schritt(schritt);
        let mut regeln = Regeln {
            postfach: &*self.postfach,
            speicher: &speicher,
            konto: Abholkonto {
                id: &self.konto_id,
                name: &konto.name,
                einschaltung: konto.einschaltung,
                marke: konto.marke.as_deref(),
                ab: konto.ab,
                erbt: konto.erbt.as_deref(),
            },
            gedaechtnis,
            schritt: &schritt,
        };
        let mut runde = match regeln.beginnen().await? {
            Beginn::Runde(runde) => runde,
            Beginn::Aus => return Ok(self.takt),
            Beginn::Wartet(noch) => {
                self.melden(konto, Kontostand::Gut, None, posten).await;
                return Ok(self.takt.min(noch));
            }
            Beginn::Geerbt => return Ok(Duration::ZERO),
        };
        self.melden(konto, Kontostand::Gut, None, posten).await;

        for mail in runde.offene() {
            if !self
                .eine(konto, &mut regeln, &mut runde, &mail, posten)
                .await?
            {
                return Ok(self.takt);
            }
        }
        regeln.beenden(runde).await?;
        Ok(self.takt)
    }

    /// `false`: Die Runde ist zu Ende. Das Konto ist aus, oder der Server
    /// nummeriert neu.
    async fn eine(
        &self,
        konto: &Kanalkonto,
        regeln: &mut Kontoregeln<'_>,
        runde: &mut Runde,
        mail: &Eingangsmail,
        posten: &mut Merkposten,
    ) -> Result<bool, Stoerung> {
        self.wache.schritt("die nächste Mail beginnen");
        if !regeln.gilt()? {
            return Ok(false);
        }
        let abschluss = match self.holen(konto, runde.stelle(), mail).await {
            Ok(Geholt::Post(post)) => {
                match self.uebergeben(konto, regeln, runde, mail, &post).await? {
                    Some(abschluss) => abschluss,
                    None => return Ok(false),
                }
            }
            Ok(Geholt::Fertig(abschluss)) => abschluss,
            Ok(Geholt::NeuNummeriert) => return Ok(false),
            Err(Stoerung::Postfach(Postfachfehler::GehtNicht(grund))) => {
                let versuche = posten.versuche.entry(mail.kennung.clone()).or_default();
                *versuche += 1;
                if *versuche < LESEVERSUCHE {
                    tracing::warn!(konto = konto.name, grund, "eine Mail ist nicht lesbar");
                    return Ok(true);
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
                konto = konto.name,
                mail = id.as_deref(),
                grund,
                "eine Mail geht nicht an nanohive; sie bleibt im Eingang"
            );
        }
        Ok(regeln.abschliessen(runde, mail, &abschluss)?)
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

    /// Übergibt die Mail, so lange es dauert, oder bis das Konto aus ist: Dann
    /// bleibt sie offen, und es gibt keinen Abschluss.
    async fn uebergeben(
        &self,
        konto: &Kanalkonto,
        regeln: &mut Kontoregeln<'_>,
        runde: &mut Runde,
        mail: &Eingangsmail,
        post: &Post,
    ) -> Result<Option<Abschluss>, Stoerung> {
        let id = &post.zettel.id;
        let gespraech = self.ablage.merken(&self.konto_id, &post.zettel)?;
        let mut nachricht: Value = post.nachricht(&gespraech);
        let mut gekuerzt = false;
        // Einmal für alle Versuche: Auch wer nur noch wiederholt, hängt.
        self.wache.schritt("eine Mail an nanohive übergeben");
        // Nach dem Ja kommt nur noch die Übergabe selbst.
        while let Some(freigabe) = regeln.darf_hinaus(runde, mail).await? {
            let grund = match self.nanohive.uebergeben(&konto.name, id, &nachricht).await {
                Uebergabe::Genommen => {
                    // Nur die Prüfsumme: Was in der Mail steht, gehört nicht
                    // ins Journal.
                    tracing::info!(
                        konto = konto.name,
                        mail = id,
                        "eine Mail ist an nanohive übergeben"
                    );
                    return Ok(Some(Abschluss::Uebergeben(id.clone())));
                }
                Uebergabe::Spaeter {
                    pause,
                    vielleicht_da,
                } => {
                    regeln.nicht_angekommen(freigabe, vielleicht_da);
                    self.wache.pause(pause);
                    tokio::time::sleep(pause).await;
                    continue;
                }
                Uebergabe::ZuGross if !gekuerzt => {
                    tracing::warn!(konto = konto.name, mail = id, "gekürzt, sie war zu groß");
                    regeln.nicht_angekommen(freigabe, false);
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
        Ok(None)
    }
}

enum Geholt {
    Post(Box<Post>),
    Fertig(Abschluss),
    NeuNummeriert,
}
