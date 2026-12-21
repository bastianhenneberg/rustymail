//! Was ein Gerät schon weitergereicht hat, hinterlegt beim Server (#11714).
//!
//! Übernimmt ein anderes Gerät das Abholen, holt es damit genau das nach, was
//! das vorige nicht mehr schaffte: nichts doppelt, nichts verloren.
//!
//! **Ein eigener Eintrag je Marke** (`stand-<Kennung>`), nicht ein Feld in ihr.
//! Es gibt kein „nur schreiben, wenn unverändert“: Schriebe das alte Gerät
//! seinen Stand in die Marke, könnte es damit die des neuen überschreiben. So
//! schreibt jedes nur, was keinem anderen gehört.
//!
//! **Vor der Übergabe geschrieben, nicht danach.** Verstummt das Gerät
//! mittendrin, steht die Mail unter `unklar`. Ob nanohive sie hat, weiß dann
//! niemand, und ein Mensch sieht nach.

use std::collections::HashSet;

use mail_proto::{Kontobackend, Kontonotiz};

use crate::eingang::{Eingangsmail, Eingangsstelle};
use crate::fehler::{Ergebnis, Fehler};
use crate::kern::Kern;
use crate::marke::{Markenstand, kennung_taugt, stand as markenstand};

/// Nur für IMAP: JMAP hat keine Marke, also übernimmt dort auch niemand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uebergabestand {
    /// Die UIDVALIDITY, zu der die UIDs gehören.
    pub bestand: u32,
    /// Ab dieser UID ist nichts gesehen, also auch nichts weitergereicht.
    pub bis: u32,
    /// Darunter noch nicht weitergereicht, als Bereiche von-bis.
    pub offen: Vec<(u32, u32)>,
    /// Vielleicht weitergereicht.
    pub unklar: Vec<u32>,
}

/// Was ein Gerät vom vorigen übernimmt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Erbe {
    /// So viele Mails sind wieder offen. Die unklaren bleiben erledigt.
    Stand { offen: usize, unklare: Vec<Unklare> },
    /// Das vorige hinterließ nichts Brauchbares. Die Stelle ist unverändert.
    KeinStand,
}

/// Eine Mail, von der niemand weiß, ob nanohive sie hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unklare {
    pub mail: Eingangsmail,
    pub betreff: Option<String>,
}

impl Uebergabestand {
    /// `None`: Es gibt noch keine Stelle, oder ihre Kennungen sind keine UIDs.
    pub fn aus_stelle(stelle: &Eingangsstelle, unklar: impl Fn(&str) -> bool) -> Option<Self> {
        let bestand = stelle.bestand?;
        let bis = stelle.marke.as_deref()?.parse().ok()?;
        let (mut unklare, mut offene) = (Vec::new(), Vec::new());
        for mail in &stelle.offen {
            let uid: u32 = mail.kennung.parse().ok()?;
            if unklar(&mail.kennung) {
                unklare.push(uid);
            } else {
                offene.push(uid);
            }
        }
        unklare.sort_unstable();
        offene.sort_unstable();
        Some(Self {
            bestand,
            bis,
            offen: bereiche(&offene, stelle),
            unklar: unklare,
        })
    }

    fn als_wert(&self) -> String {
        let offen: Vec<String> = self
            .offen
            .iter()
            .map(|(von, bis)| format!("{von}:{bis}"))
            .collect();
        let unklar: Vec<String> = self.unklar.iter().map(u32::to_string).collect();
        format!(
            "bestand={} bis={} offen={} unklar={}",
            self.bestand,
            self.bis,
            offen.join(","),
            unklar.join(",")
        )
    }

    /// Streng: Ein halb verstandener Stand gäbe Mails doppelt weiter.
    fn aus_wert(wert: &str) -> Option<Self> {
        let feld = |name: &str| {
            wert.split(' ')
                .filter_map(|teil| teil.split_once('='))
                .find(|(feld, _)| *feld == name)
                .map(|(_, wert)| wert)
        };
        let liste = |name: &str| Some(feld(name)?.split(',').filter(|teil| !teil.is_empty()));
        Some(Self {
            bestand: feld("bestand")?.parse().ok()?,
            bis: feld("bis")?.parse().ok()?,
            offen: liste("offen")?
                .map(|teil| {
                    let (von, bis) = teil.split_once(':')?;
                    Some((von.parse().ok()?, bis.parse().ok()?))
                })
                .collect::<Option<_>>()?,
            unklar: liste("unklar")?
                .map(|teil| teil.parse().ok())
                .collect::<Option<_>>()?,
        })
    }

    fn ist_offen(&self, uid: u32) -> bool {
        uid >= self.bis
            || self
                .offen
                .iter()
                .any(|(von, bis)| (*von..=*bis).contains(&uid))
    }
}

/// Fasst zusammen, zwischen denen keine erledigte Mail liegt: Nach einem
/// langen Ausfall sind Tausende offen, und der Eintrag soll klein bleiben.
fn bereiche(offene: &[u32], stelle: &Eingangsstelle) -> Vec<(u32, u32)> {
    let Some(erste) = offene.first() else {
        return Vec::new();
    };
    let mut erledigte: Vec<u32> = stelle
        .bekannte
        .keys()
        .filter_map(|kennung| kennung.parse().ok())
        .filter(|uid| uid > erste)
        .collect();
    erledigte.sort_unstable();
    let mut bereiche: Vec<(u32, u32)> = Vec::new();
    for &uid in offene {
        match bereiche.last_mut() {
            Some((_, ende))
                if erledigte.partition_point(|e| *e < *ende)
                    == erledigte.partition_point(|e| *e < uid) =>
            {
                *ende = uid;
            }
            _ => bereiche.push((uid, uid)),
        }
    }
    bereiche
}

/// Macht in `stelle` wieder offen, was das vorige Gerät nicht weitergab, und
/// nennt die unklaren. `None`: Der Stand gehört zu anderen UIDs.
pub fn anwenden(stand: &Uebergabestand, stelle: &mut Eingangsstelle) -> Option<Vec<Eingangsmail>> {
    if stelle.bestand != Some(stand.bestand) {
        return None;
    }
    let unklar: HashSet<u32> = stand.unklar.iter().copied().collect();
    let (mut offen, mut unklare) = (Vec::new(), Vec::new());
    for (kennung, merkmal) in &stelle.bekannte {
        let uid: u32 = kennung.parse().ok()?;
        let mail = Eingangsmail {
            kennung: kennung.clone(),
            merkmal: merkmal.clone(),
        };
        if unklar.contains(&uid) {
            unklare.push((uid, mail));
        } else if stand.ist_offen(uid) {
            offen.push((uid, mail));
        }
    }
    // Die älteste zuerst, und vor allem, was seither kam.
    offen.sort_by_key(|(uid, _)| *uid);
    unklare.sort_by_key(|(uid, _)| *uid);
    for (_, mail) in &offen {
        stelle.bekannte.remove(&mail.kennung);
    }
    let mut alle: Vec<Eingangsmail> = offen.into_iter().map(|(_, mail)| mail).collect();
    alle.append(&mut stelle.offen);
    stelle.offen = alle;
    Some(unklare.into_iter().map(|(_, mail)| mail).collect())
}

impl Kern {
    /// Hinterlegt den Stand unter der eigenen Marke `kennung`.
    pub async fn stand_hinterlegen(
        &self,
        konto_id: &str,
        kennung: &str,
        stand: &Uebergabestand,
    ) -> Ergebnis<()> {
        hinterlegen(self.backend(konto_id)?.as_ref(), kennung, stand).await
    }

    /// Das letzte Wort, wenn die eigene Marke nicht mehr gilt: Hat ein anderes
    /// Gerät übernommen, braucht es den Stand. Ist nur abgeschaltet, kommt er
    /// weg.
    pub async fn stand_abgeben(
        &self,
        konto_id: &str,
        kennung: &str,
        stand: Option<&Uebergabestand>,
    ) -> Ergebnis<()> {
        abgeben(self.backend(konto_id)?.as_ref(), kennung, stand).await
    }

    pub async fn stand_loeschen(&self, konto_id: &str, kennung: &str) -> Ergebnis<()> {
        loeschen(self.backend(konto_id)?.as_ref(), kennung).await
    }

    /// Übernimmt den Stand des ersten in `vorgaenger`, der einen hinterließ.
    /// `stelle` ist die aus [`Kern::eingang_vormerken`], gebildet NACH dem
    /// Setzen der Marke. Erst zu rufen, wenn das vorige Gerät sicher fertig
    /// ist. Bei einem Fehler bleibt die Stelle, wie sie war.
    pub async fn eingang_erben(
        &self,
        konto_id: &str,
        vorgaenger: &[String],
        stelle: &mut Eingangsstelle,
    ) -> Ergebnis<Erbe> {
        erben(self.backend(konto_id)?.as_ref(), vorgaenger, stelle).await
    }
}

/// Die Kennung kann aus einer fremden Marke stammen und wird Teil eines
/// Befehls.
fn schluessel(kennung: &str) -> Ergebnis<String> {
    if !kennung_taugt(kennung) {
        return Err(Fehler::Unerwartet {
            grund: "Die Kennung einer Marke ist unbrauchbar.".into(),
        });
    }
    Ok(format!("stand-{kennung}"))
}

async fn hinterlegen(
    backend: &dyn Kontobackend,
    kennung: &str,
    stand: &Uebergabestand,
) -> Ergebnis<()> {
    let geschrieben = backend
        .kontonotiz_setzen(&schluessel(kennung)?, Some(&stand.als_wert()))
        .await?;
    if geschrieben {
        Ok(())
    } else {
        Err(Fehler::Unerwartet {
            grund: "Der Mailserver nimmt keinen Übergabestand mehr an.".into(),
        })
    }
}

async fn abgeben(
    backend: &dyn Kontobackend,
    kennung: &str,
    stand: Option<&Uebergabestand>,
) -> Ergebnis<()> {
    match (markenstand(backend).await?, stand) {
        (Markenstand::Unbekannt, _) | (Markenstand::An(_), None) => Ok(()),
        (Markenstand::Aus, _) => loeschen(backend, kennung).await,
        (Markenstand::An(_), Some(stand)) => hinterlegen(backend, kennung, stand).await,
    }
}

async fn loeschen(backend: &dyn Kontobackend, kennung: &str) -> Ergebnis<()> {
    backend
        .kontonotiz_setzen(&schluessel(kennung)?, None)
        .await?;
    Ok(())
}

async fn erben(
    backend: &dyn Kontobackend,
    vorgaenger: &[String],
    stelle: &mut Eingangsstelle,
) -> Ergebnis<Erbe> {
    let mut wert = None;
    for kennung in vorgaenger {
        // Hinterließ der letzte nichts, gab er auch nichts weiter: Der Stand
        // steht immer vor der ersten Übergabe da. Dann gilt der davor.
        if let Kontonotiz::Wert(da) = backend.kontonotiz(&schluessel(kennung)?).await? {
            wert = Some(da);
            break;
        }
    }
    let Some(stand) = wert.as_deref().and_then(Uebergabestand::aus_wert) else {
        return Ok(Erbe::KeinStand);
    };
    let mut neue = stelle.clone();
    let Some(unklare) = anwenden(&stand, &mut neue) else {
        return Ok(Erbe::KeinStand);
    };
    let kennungen: Vec<String> = unklare.iter().map(|mail| mail.kennung.clone()).collect();
    let mut kopfzeilen = Vec::new();
    if !kennungen.is_empty() {
        kopfzeilen = backend
            .kopfzeilen_von(&stelle.pfad, stelle.bestand, &kennungen)
            .await?
            .unwrap_or_default();
    }
    let erbe = Erbe::Stand {
        offen: neue.offen.len() - stelle.offen.len(),
        unklare: unklare
            .into_iter()
            .map(|mail| Unklare {
                betreff: kopfzeilen
                    .iter()
                    .find(|kopf| kopf.kennung == mail.kennung)
                    .map(|kopf| kopf.betreff.clone()),
                mail,
            })
            .collect(),
    };
    *stelle = neue;
    Ok(erbe)
}

#[cfg(test)]
#[path = "uebergabestand_tests.rs"]
mod tests;
