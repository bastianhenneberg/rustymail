//! Das Abholen ein- und ausschalten: alles, was dabei am Mailkonto geschieht.
//!
//! Die Marke steht, bevor der Dienst etwas speichert, und kommt wieder weg,
//! wenn das misslingt. Nur nach einem Übernehmen bleibt sie stehen: Sie nennt
//! die Vorgänger, und ohne sie wüsste niemand mehr, was nachzuholen ist.
//!
//! Hier steht kein Text für Menschen. Den schreibt der Dienst.

use std::fmt::Display;

use mail_proto::AccountBackend;

use crate::eingang::{self, Eingangsstelle};
use crate::fehler::{Ergebnis, Fehler};
use crate::jetzt_ms;
use crate::marke::{self, Einschaltung, Marke, Markenstand, UEBERNAHME_WARTET};
use crate::postfach::Anschluss;
use crate::uebergabestand::{self, Uebergabestand};

#[derive(Debug, Clone, Copy)]
pub struct Wunsch<'a> {
    pub geraet: &'a str,
    pub kanal: &'a str,
    /// Die Kennung der eigenen Marke, falls dieses Gerät schon einmal an war.
    /// Sie kann von einem Abschalten ohne Netz noch dastehen.
    pub eigene: Option<&'a str>,
    /// Eine fremde Marke ersetzen.
    pub uebernehmen: bool,
    /// Ein Mensch hat bestätigt, dass kein anderes Gerät abholt. Nur dann
    /// geht es an einem Server, der keine Marke kann.
    pub ohne_marke: bool,
    /// Auch weiterreichen, was schon im Eingang liegt. Nach dem Übernehmen
    /// auch, was das andere Gerät schon weitergab.
    pub vorhandene: bool,
}

/// Was der Dienst speichern muss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eingeschaltet {
    /// Die Kennung der eigenen Marke. `None`: ohne Marke eingeschaltet.
    pub marke: Option<String>,
    pub stelle: Eingangsstelle,
    /// Nur, wenn bis eben ein anderes Gerät abholte.
    pub uebernahme: Option<Uebernahme>,
}

/// Ein anderes Gerät holte bis eben ab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uebernahme {
    /// Vorher holt dieses Gerät nicht ab (Unix-Millisekunden).
    pub ab: i64,
    /// Sein Name, druckbar gemacht.
    pub geraet: String,
    /// Die Marken, deren Reste nachzuholen sind. `None`: nichts nachholen,
    /// weil ohnehin alles noch einmal hinausgeht.
    pub erbt: Option<Vec<String>>,
}

/// Warum nicht eingeschaltet ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fehlschlag {
    /// Ein anderes Gerät holt ab. Nichts geändert.
    Belegt(Marke),
    /// Der Server kann keine Marke, und niemand hat das bestätigt. Nichts
    /// geändert.
    OhneMarke,
    /// Die Marke ließ sich nicht lesen oder nicht setzen.
    Marke(Fehler),
    /// Mitten im Übernehmen. Die fremde Marke ist vielleicht schon ersetzt,
    /// dann hört das andere Gerät auf. Noch einmal übernehmen; dann wird auch
    /// nachgeholt, was es offen ließ.
    Angefangen { grund: String },
    /// Die Marke stand schon und ist wieder weg, außer `rest` nennt, warum
    /// nicht.
    Zurueckgenommen { grund: String, rest: Option<Fehler> },
}

/// Schaltet das Abholen ein. `speichern` legt es beim Dienst ab und kommt erst
/// dran, wenn beim Server alles steht.
pub async fn einschalten<F: Display>(
    anschluss: &Anschluss,
    wunsch: Wunsch<'_>,
    speichern: impl FnOnce(&Eingeschaltet) -> Result<(), F>,
) -> Result<Eingeschaltet, Fehlschlag> {
    let backend = anschluss.backend.as_ref();
    let (eigene, vorgeraet) = match marke::stand(backend).await.map_err(Fehlschlag::Marke)? {
        Markenstand::An(marke) if Some(marke.kennung.as_str()) == wunsch.eigene => (true, None),
        Markenstand::An(marke) => (false, Some(druckbar(&marke.geraet))),
        Markenstand::Aus | Markenstand::Unbekannt => (false, None),
    };
    let gesetzt = marke::einschalten(
        backend,
        wunsch.geraet,
        wunsch.kanal,
        wunsch.uebernehmen || eigene,
    )
    .await
    .map_err(|fehler| {
        if vorgeraet.is_some() && wunsch.uebernehmen {
            Fehlschlag::Angefangen {
                grund: fehler.to_string(),
            }
        } else {
            Fehlschlag::Marke(fehler)
        }
    })?;
    let marke = match gesetzt {
        Einschaltung::An(marke) => Some(marke),
        Einschaltung::OhneMarke if wunsch.ohne_marke => None,
        Einschaltung::OhneMarke => return Err(Fehlschlag::OhneMarke),
        Einschaltung::Belegt(fremde) => return Err(Fehlschlag::Belegt(fremde)),
    };

    // Wer eine fremde Marke ersetzt, wartet und holt nach. Auch, wenn sie
    // erst nach dem Nachsehen oben dazukam.
    let uebernahme = marke
        .as_ref()
        .filter(|marke| !eigene && (vorgeraet.is_some() || !marke.vorgaenger.is_empty()))
        .map(|marke| Uebernahme {
            ab: jetzt_ms() + UEBERNAHME_WARTET.as_millis() as i64,
            geraet: vorgeraet.unwrap_or_else(|| "unbekannt".into()),
            erbt: (!wunsch.vorhandene).then(|| marke.vorgaenger.clone()),
        });
    let marke = marke.map(|marke| marke.kennung);
    let uebernommen = uebernahme.is_some();

    let grund =
        match stelle_beginnen(anschluss, marke.as_deref(), uebernommen, wunsch.vorhandene).await {
            Ok(stelle) => {
                let eingeschaltet = Eingeschaltet {
                    marke: marke.clone(),
                    stelle,
                    uebernahme,
                };
                match speichern(&eingeschaltet) {
                    Ok(()) => return Ok(eingeschaltet),
                    Err(fehler) => fehler.to_string(),
                }
            }
            Err(fehler) => fehler.to_string(),
        };
    if uebernommen {
        return Err(Fehlschlag::Angefangen { grund });
    }
    // Sonst behauptete die Marke, dieses Gerät hole ab.
    let rest = match marke {
        Some(_) => marke::entfernen(backend).await.err(),
        None => None,
    };
    Err(Fehlschlag::Zurueckgenommen { grund, rest })
}

/// Nimmt die eigene Marke samt Übergabestand vom Konto. Vorher muss der Dienst
/// bei sich abgeschaltet haben: Dann geht auch ohne Netz nichts mehr hinaus.
/// Nach einem Fehler steht die Marke vielleicht noch; dann noch einmal rufen.
///
/// Hat inzwischen ein anderes Gerät übernommen, bleibt seine stehen.
pub async fn ausschalten(backend: &dyn AccountBackend, eigene: &str) -> Ergebnis<()> {
    if let Markenstand::An(marke) = marke::stand(backend).await?
        && marke.kennung == eigene
    {
        marke::entfernen(backend).await?;
        // Bliebe er liegen, schadete er nicht: Gelesen wird nur der Stand zu
        // einer Marke.
        if let Err(rest) = uebergabestand::loeschen(backend, eigene).await {
            tracing::warn!(%rest, "der Übergabestand blieb beim Server");
        }
    }
    Ok(())
}

/// Was in einer Marke steht, kann jeder geschrieben haben, der ans Postfach
/// kommt. So darf es auf einen Bildschirm.
pub fn druckbar(text: &str) -> String {
    text.chars()
        .map(|z| if z.is_control() { ' ' } else { z })
        .take(200)
        .collect()
}

/// Was ab jetzt als gesehen gilt. Bei einem frischen Einschalten liegt es
/// gleich auch beim Server: Übernimmt jemand, bevor der Dienst läuft, zählte
/// dort sonst alles, was hier als erledigt gilt.
async fn stelle_beginnen(
    anschluss: &Anschluss,
    marke: Option<&str>,
    uebernommen: bool,
    vorhandene: bool,
) -> Ergebnis<Eingangsstelle> {
    if vorhandene {
        // Eine leere Stelle kennt keine Mail, also sind alle neu.
        return Ok(Eingangsstelle::default());
    }
    let stelle = eingang::vormerken(anschluss).await?;
    if let (Some(marke), false) = (marke, uebernommen)
        && let Some(stand) = Uebergabestand::aus_stelle(&stelle, |_| false)
    {
        uebergabestand::hinterlegen(anschluss.backend.as_ref(), marke, &stand).await?;
    }
    Ok(stelle)
}

#[cfg(test)]
#[path = "schalten_tests.rs"]
mod tests;
