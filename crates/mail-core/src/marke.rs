//! Die Marke: Welches Gerät reicht dieses Konto an nanohive weiter?
//!
//! Sie liegt beim Server, damit jedes Gerät dasselbe sieht und jedes
//! abschalten kann — aber **nichts davon erscheint im Postfach** (Bastian,
//! 20.12.2026): kein Ordner, keine Nachricht. Sie ist eine private Notiz am
//! Konto (IMAP METADATA, `Kontobackend::kontonotiz`).
//!
//! **Server, die das nicht können, haben keine Marke.** Dann ist der Stand
//! `Unbekannt`: Dass nur ein Gerät abholt, muss dort der Mensch sicherstellen,
//! und wer einschaltet, lässt es sich ausdrücklich bestätigen. Das gilt auch
//! für JMAP-Konten.
//!
//! **Schalten zwei Geräte gleichzeitig ein**, gilt, wer zuletzt schrieb: Es
//! gibt nur einen Platz, also steht am Ende genau eine Marke da. Das andere
//! erfährt es beim Nachlesen oder spätestens, wenn es vor seiner nächsten
//! Übergabe `marke_gilt` fragt. Fragen muss es deshalb vor **jeder** Übergabe.
//!
//! **Wer übernimmt, wartet** [`UEBERNAHME_WARTET`], bis das vorige Gerät sicher
//! aufgehört hat, und holt dann nach, was es offen ließ (`uebergabestand.rs`).
//!
//! Eine Marke wird nach dem Setzen nie noch einmal geschrieben: Es könnte
//! inzwischen die eines anderen Geräts dastehen.

use mail_proto::{Kontobackend, Kontonotiz};

use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{Kern, jetzt_ms};

const SCHLUESSEL: &str = "abholer";

const NAME_HOECHSTENS: usize = 64;

/// So lange holt ein Gerät nach dem Übernehmen nicht ab. Das vorige fragt vor
/// jeder Übergabe nach der Marke, aber die Antwort und die Übergabe selbst
/// brauchen Zeit. Der Dienst prüft beim Bauen, dass beides zusammen kürzer ist.
pub const UEBERNAHME_WARTET: std::time::Duration = std::time::Duration::from_secs(180);

/// So viele Vorgänger nennt eine Marke. Mehr als einer zählt nur, wenn mehrmals
/// übernommen wird, bevor jemand abholt.
const VORGAENGER_HOECHSTENS: usize = 4;

/// Eine Marke, wie sie beim Server liegt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marke {
    /// Einmalig je Einschalten. Darüber erkennt ein Gerät seine Marke, nicht
    /// über den Namen: Zwei Geräte können gleich heißen.
    pub kennung: String,
    pub geraet: String,
    pub kanal: String,
    /// Unix-Millisekunden nach der Uhr des Geräts.
    pub seit: i64,
    /// Die Kennungen der Marken, die diese ersetzt hat, die letzte zuerst.
    /// Leer in Marken aus der Zeit davor.
    pub vorgaenger: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Markenstand {
    /// Der Server kann keine Marke aufbewahren.
    Unbekannt,
    /// Kein Gerät holt ab.
    Aus,
    An(Marke),
}

/// Was beim Einschalten herauskam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Einschaltung {
    /// Die eigene Marke steht da.
    An(Marke),
    /// Ein anderes Gerät holt ab; die eigene Marke steht nicht da.
    Belegt(Marke),
    /// Der Server kann keine Marke aufbewahren. Abholen geht, aber niemand
    /// merkt, wenn ein zweites Gerät es auch tut.
    OhneMarke,
}

impl Kern {
    /// Wer dieses Konto abholt. Ändert nichts.
    pub async fn marke(&self, konto_id: String) -> Ergebnis<Markenstand> {
        stand(self.backend(&konto_id)?.as_ref()).await
    }

    /// Schaltet das Abholen auf `geraet` ein. Steht schon eine Marke da, ist
    /// die Antwort `Belegt` — auch wenn sie denselben Gerätenamen trägt.
    /// `uebernehmen` ersetzt sie.
    ///
    /// Ein Fehler heißt: nicht eingeschaltet.
    pub async fn marke_setzen(
        &self,
        konto_id: String,
        geraet: String,
        kanal: String,
        uebernehmen: bool,
    ) -> Ergebnis<Einschaltung> {
        let neue = Marke {
            kennung: uuid::Uuid::new_v4().simple().to_string(),
            geraet: name_pruefen("Gerät", &geraet)?,
            kanal: name_pruefen("Kanal", &kanal)?,
            seit: jetzt_ms(),
            vorgaenger: Vec::new(),
        };
        setzen(self.backend(&konto_id)?.as_ref(), neue, uebernehmen).await
    }

    /// Darf dieses Gerät weiter abholen? Vor jeder Übergabe zu fragen. Bei
    /// `false` und bei jedem Fehler wird nichts weitergereicht, und die Marke
    /// wird nicht neu geschrieben: So schaltet jedes Gerät ab.
    ///
    /// `kennung` ist die der eigenen Marke, `None` nach `OhneMarke`. Kann der
    /// Server keine Marke, ist die Antwort ohne Kennung ja. Mit Kennung ist es
    /// ein Fehler: Er konnte es beim Einschalten noch.
    pub async fn marke_gilt(&self, konto_id: String, kennung: Option<String>) -> Ergebnis<bool> {
        gilt(self.backend(&konto_id)?.as_ref(), kennung.as_deref()).await
    }

    /// Schaltet das Abholen ab, gleich auf welchem Gerät es läuft. `false`:
    /// Der Server kann keine Marke; abschalten geht nur auf dem Gerät selbst.
    pub async fn marke_entfernen(&self, konto_id: String) -> Ergebnis<bool> {
        Ok(self
            .backend(&konto_id)?
            .kontonotiz_setzen(SCHLUESSEL, None)
            .await?)
    }
}

pub(crate) async fn stand(backend: &dyn Kontobackend) -> Ergebnis<Markenstand> {
    Ok(match backend.kontonotiz(SCHLUESSEL).await? {
        Kontonotiz::KannNicht => Markenstand::Unbekannt,
        Kontonotiz::Leer => Markenstand::Aus,
        Kontonotiz::Wert(wert) => Markenstand::An(aus_wert(&wert)),
    })
}

async fn setzen(
    backend: &dyn Kontobackend,
    mut neue: Marke,
    uebernehmen: bool,
) -> Ergebnis<Einschaltung> {
    match stand(backend).await? {
        Markenstand::Unbekannt => return Ok(Einschaltung::OhneMarke),
        Markenstand::An(fremde) if !uebernehmen => return Ok(Einschaltung::Belegt(fremde)),
        Markenstand::An(vorige) => {
            neue.vorgaenger = std::iter::once(vorige.kennung)
                .chain(vorige.vorgaenger)
                .filter(|kennung| kennung_taugt(kennung))
                .take(VORGAENGER_HOECHSTENS)
                .collect();
        }
        Markenstand::Aus => {}
    }
    let nachgelesen = match backend
        .kontonotiz_setzen(SCHLUESSEL, Some(&als_wert(&neue)))
        .await
    {
        Ok(false) => return Ok(Einschaltung::OhneMarke),
        Ok(true) => stand(backend).await,
        Err(fehler) => Err(fehler.into()),
    };
    match nachgelesen {
        Ok(Markenstand::An(marke)) if marke.kennung == neue.kennung => Ok(Einschaltung::An(marke)),
        // Ein anderes Gerät schrieb nach diesem. Seine Marke bleibt stehen.
        Ok(Markenstand::An(fremde)) => Ok(Einschaltung::Belegt(fremde)),
        Ok(Markenstand::Aus | Markenstand::Unbekannt) => Err(Fehler::Unerwartet {
            grund: "Die Marke steht nach dem Schreiben nicht beim Server.".into(),
        }),
        Err(fehler) => {
            // Vielleicht steht sie trotzdem da und behauptet dann, dieses
            // Gerät hole ab. Gelingt das Aufräumen nicht, schaltet jedes
            // Gerät sie ab wie jede andere. Ersetzt sie eine andere, bleibt
            // sie: Nur sie weiß noch, wessen Mails nachzuholen sind.
            if neue.vorgaenger.is_empty()
                && let Err(rest) = zuruecknehmen(backend, &neue.kennung).await
            {
                tracing::warn!(%rest, "angefangene Marke nicht zurückgenommen");
            }
            Err(fehler)
        }
    }
}

async fn zuruecknehmen(backend: &dyn Kontobackend, kennung: &str) -> Ergebnis<()> {
    if let Markenstand::An(marke) = stand(backend).await?
        && marke.kennung == kennung
    {
        backend.kontonotiz_setzen(SCHLUESSEL, None).await?;
    }
    Ok(())
}

async fn gilt(backend: &dyn Kontobackend, kennung: Option<&str>) -> Ergebnis<bool> {
    Ok(match stand(backend).await? {
        Markenstand::Unbekannt if kennung.is_none() => true,
        Markenstand::Unbekannt => {
            return Err(Fehler::Unerwartet {
                grund: "Der Mailserver kennt keine Marke mehr, beim Einschalten kannte er sie. \
                        Ob ein anderes Gerät abholt, ist nicht zu sehen."
                    .into(),
            });
        }
        // Wer beim Einschalten keine bekam, dem fehlt auch keine.
        Markenstand::Aus => kennung.is_none(),
        Markenstand::An(marke) => kennung == Some(marke.kennung.as_str()),
    })
}

/// Eine Kennung aus einer fremden Marke, die in Befehle darf.
pub(crate) fn kennung_taugt(kennung: &str) -> bool {
    (1..=64).contains(&kennung.len())
        && kennung
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// `kennung=… geraet=… kanal=… seit=…`, Sonderzeichen als `%XX`. So braucht
/// der Wert auf keinem Weg eine Maskierung. `vorgaenger=…,…` steht nur da, wenn
/// es welche gibt.
fn als_wert(marke: &Marke) -> String {
    let mut wert = format!(
        "kennung={} geraet={} kanal={} seit={}",
        verpacken(&marke.kennung),
        verpacken(&marke.geraet),
        verpacken(&marke.kanal),
        marke.seit
    );
    if !marke.vorgaenger.is_empty() {
        wert.push_str(" vorgaenger=");
        wert.push_str(&marke.vorgaenger.join(","));
    }
    wert
}

/// Was fehlt oder nicht lesbar ist, bleibt leer. Eine Marke ist es trotzdem:
/// Vielleicht hat eine neuere Fassung sie geschrieben, und „aus" wäre falsch.
fn aus_wert(wert: &str) -> Marke {
    let feld = |name: &str| {
        wert.split(' ')
            .filter_map(|teil| teil.split_once('='))
            .find(|(feld, _)| *feld == name)
            .map(|(_, wert)| auspacken(wert))
            .unwrap_or_default()
    };
    Marke {
        kennung: feld("kennung"),
        geraet: feld("geraet"),
        kanal: feld("kanal"),
        seit: feld("seit").parse().unwrap_or(0),
        vorgaenger: feld("vorgaenger")
            .split(',')
            .filter(|kennung| kennung_taugt(kennung))
            .map(str::to_owned)
            .collect(),
    }
}

fn verpacken(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => char::from(b).into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn auspacken(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&erstes, weiter)) = rest.split_first() {
        let zeichen = weiter
            .get(..2)
            .filter(|_| erstes == b'%')
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(zeichen.unwrap_or(erstes));
        rest = if zeichen.is_some() {
            &weiter[2..]
        } else {
            weiter
        };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn name_pruefen(was: &str, name: &str) -> Ergebnis<String> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > NAME_HOECHSTENS
        || name.chars().any(char::is_control)
    {
        return Err(Fehler::Eingabe {
            grund: format!(
                "{was}: ein Name mit höchstens {NAME_HOECHSTENS} Zeichen, ohne Zeilenumbruch."
            ),
        });
    }
    Ok(name.to_owned())
}

#[cfg(test)]
#[path = "marke_tests.rs"]
mod tests;
