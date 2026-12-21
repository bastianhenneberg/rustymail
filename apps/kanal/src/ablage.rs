//! Was der Dienst nach einem Absturz noch wissen muss (`kanal.sqlite3`).
//!
//! `synchronous = FULL`: Was als weitergereicht gilt, muss auch einen
//! Stromausfall überstehen. Die Datenbank der App steht auf `NORMAL`, deshalb
//! ist das hier eine eigene.
//!
//! **Dienst und Befehle schreiben gleichzeitig.** Während eine Runde läuft,
//! kann jemand das Konto ab- und wieder einschalten. Jedes Einschalten hat
//! deshalb eine Nummer, und wer den Eingang fortschreibt, nennt sie. Passt
//! sie nicht mehr, ändert sich nichts, und die Antwort ist `false`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mail_beweis::Schreiber;
use mail_core::eingang::{Eingangsmail, Eingangsrunde, Eingangsstelle};
use mail_core::uebergabestand::Unklare;
use mail_proto::pruefsumme;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

/// So lange kennt nanohive eine Mail, und so lange kann eine Antwort
/// freigegeben werden.
const ANTWORT_BLEIBT_MS: i64 = 90 * 24 * 60 * 60 * 1000;

/// Die Wanderungen in ihrer Reihenfolge. Eine bestehende nie ändern.
const WANDERUNGEN: [&str; 3] = [
    include_str!("schema/001_anfang.sql"),
    include_str!("schema/002_schreiber.sql"),
    include_str!("schema/003_uebernahme.sql"),
];

pub type Ergebnis<T> = rusqlite::Result<T>;

pub struct Ablage(Mutex<Connection>);

/// Ein Konto, wie der Dienst es führt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kanalkonto {
    pub konto_id: String,
    /// Wie es bei nanohive heißt.
    pub name: String,
    pub adresse: String,
    pub an: bool,
    pub einschaltung: i64,
    pub seit: Option<i64>,
    pub aus_grund: Option<String>,
    pub marke: Option<String>,
    pub empfangsserver: Option<String>,
    /// Wessen Zeilen der Empfangsserver schreibt. Fehlt in einem Bestand aus
    /// der Zeit davor.
    pub schreiber: Option<String>,
    pub stand: Option<String>,
    pub stand_grund: Option<String>,
    pub stand_am: Option<i64>,
    /// Vorher holt dieses Gerät nicht ab (Unix-Millisekunden).
    pub ab: Option<i64>,
    /// Die Marken, deren Reste noch nachzuholen sind.
    pub erbt: Option<Vec<String>>,
    /// Von welchem Gerät übernommen.
    pub vorgeraet: Option<String>,
    pub hinweis: Option<String>,
}

/// Was beim Übernehmen von einem anderen Gerät dazukommt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uebernahme {
    pub ab: i64,
    pub geraet: String,
    /// `None`: Es ist nichts nachzuholen.
    pub erbt: Option<Vec<String>>,
}

impl Kanalkonto {
    /// Wessen Zeilen einen Absender beweisen. `None`, wenn Server oder
    /// Schreiber fehlt oder diese Fassung den Schreiber nicht kennt: Dann gilt
    /// kein Absender als bewiesen.
    pub fn zeuge(&self) -> Option<(Schreiber, &str)> {
        let schreiber = Schreiber::aus_name(self.schreiber.as_deref()?)?;
        Some((schreiber, self.empfangsserver.as_deref()?))
    }
}

/// Wohin eine Antwort geht und worauf sie sich bezieht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Antwortziel {
    /// Leer: Die Mail nennt keine Adresse, die taugt.
    pub an: String,
    pub betreff: String,
    pub message_id: Option<String>,
    pub kette: Vec<String>,
}

/// Was von einer Mail vor der Übergabe aufgeschrieben wird.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merkzettel {
    pub id: String,
    /// Der Absender, wenn ihn der eigene Server bewiesen hat.
    pub absender: Option<String>,
    pub antwort: Antwortziel,
}

/// Warum eine Mail nicht mehr offen ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Abschluss {
    /// nanohive hat sie, unter dieser Id.
    Uebergeben(String),
    /// Sie liegt nicht mehr im Eingang.
    Weg,
    /// nanohive bekommt sie nie. Ein Mensch findet sie in `status`.
    Beiseite {
        id: Option<String>,
        betreff: Option<String>,
        grund: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Beiseitegelegte {
    pub id: Option<String>,
    pub am: i64,
    pub betreff: Option<String>,
    pub grund: String,
}

impl Ablage {
    pub fn oeffnen(pfad: &Path) -> Ergebnis<Self> {
        let mut verbindung = Connection::open(pfad)?;
        verbindung.busy_timeout(Duration::from_secs(10))?;
        verbindung.pragma_update(None, "journal_mode", "WAL")?;
        verbindung.pragma_update(None, "synchronous", "FULL")?;
        let schritt = verbindung.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let fassung: i64 = schritt.query_row("PRAGMA user_version", [], |zeile| zeile.get(0))?;
        let Some(fehlende) = usize::try_from(fassung)
            .ok()
            .and_then(|fassung| WANDERUNGEN.get(fassung..))
        else {
            // Eine neuere Fassung hat womöglich Regeln, die diese nicht kennt.
            return Err(rusqlite::Error::ToSqlConversionFailure(
                format!("{} stammt von einer neueren Fassung", pfad.display()).into(),
            ));
        };
        for wanderung in fehlende {
            schritt.execute_batch(wanderung)?;
        }
        if !fehlende.is_empty() {
            schritt.pragma_update(None, "user_version", WANDERUNGEN.len() as i64)?;
        }
        schritt.commit()?;
        Ok(Self(Mutex::new(verbindung)))
    }

    /// Eine vergiftete Sperre stört nicht: Eine abgebrochene Transaktion
    /// nimmt SQLite zurück.
    fn verbindung(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn schreiben<T>(&self, aendern: impl FnOnce(&Transaction<'_>) -> Ergebnis<T>) -> Ergebnis<T> {
        let mut verbindung = self.verbindung();
        let schritt = verbindung.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ergebnis = aendern(&schritt)?;
        schritt.commit()?;
        Ok(ergebnis)
    }

    /// Nimmt ein Konto auf, ausgeschaltet. Kennt der Dienst es schon, bleibt
    /// alles, wie es ist.
    pub fn konto_aufnehmen(&self, konto_id: &str, adresse: &str) -> Ergebnis<()> {
        if self.konto(konto_id)?.is_some() {
            return Ok(());
        }
        self.schreiben(|schritt| {
            schritt.execute(
                "INSERT INTO konten (konto_id, name, adresse) VALUES (?1, ?2, ?3)
                 ON CONFLICT (konto_id) DO NOTHING",
                params![konto_id, kontoname(adresse), adresse],
            )?;
            Ok(())
        })
    }

    pub fn konto(&self, konto_id: &str) -> Ergebnis<Option<Kanalkonto>> {
        self.verbindung()
            .prepare_cached(&format!("{KONTO_LESEN} WHERE konto_id = ?1"))?
            .query_row([konto_id], als_konto)
            .optional()
    }

    pub fn konten(&self) -> Ergebnis<Vec<Kanalkonto>> {
        self.verbindung()
            .prepare_cached(&format!("{KONTO_LESEN} ORDER BY adresse"))?
            .query_map([], als_konto)?
            .collect()
    }

    /// Das Konto gibt es nicht mehr.
    pub fn konto_vergessen(&self, konto_id: &str) -> Ergebnis<()> {
        self.schreiben(|schritt| {
            for tabelle in ["konten", "mails", "beiseite"] {
                schritt.execute(
                    &format!("DELETE FROM {tabelle} WHERE konto_id = ?1"),
                    [konto_id],
                )?;
            }
            stelle_leeren(schritt, konto_id)
        })
    }

    /// Schaltet ein, ab `stelle`. `zeuge` sind Empfangsserver und Schreiber;
    /// ohne ihn bleibt, was dasteht.
    pub fn einschalten(
        &self,
        konto_id: &str,
        marke: Option<&str>,
        zeuge: Option<(&str, &str)>,
        stelle: &Eingangsstelle,
    ) -> Ergebnis<()> {
        self.uebernehmen(konto_id, marke, zeuge, stelle, None)
    }

    /// Wie [`Ablage::einschalten`], aber ein anderes Gerät holte bis eben ab.
    pub fn uebernehmen(
        &self,
        konto_id: &str,
        marke: Option<&str>,
        zeuge: Option<(&str, &str)>,
        stelle: &Eingangsstelle,
        uebernahme: Option<&Uebernahme>,
    ) -> Ergebnis<()> {
        self.schreiben(|schritt| {
            schritt.execute(
                "UPDATE konten SET an = 1, einschaltung = einschaltung + 1, seit = ?2,
                     aus_grund = NULL, marke = ?3,
                     empfangsserver = coalesce(?4, empfangsserver),
                     schreiber = coalesce(?5, schreiber),
                     ab = ?6, erbt = ?7, vorgeraet = ?8, hinweis = NULL
                 WHERE konto_id = ?1",
                params![
                    konto_id,
                    jetzt_ms(),
                    marke,
                    zeuge.map(|z| z.0),
                    zeuge.map(|z| z.1),
                    uebernahme.map(|u| u.ab),
                    uebernahme.and_then(|u| Some(u.erbt.as_ref()?.join(","))),
                    uebernahme.map(|u| &u.geraet),
                ],
            )?;
            stelle_schreiben(schritt, konto_id, stelle)
        })
    }

    /// Schaltet aus. Mit `einschaltung` nur, wenn es noch diese ist.
    pub fn ausschalten(
        &self,
        konto_id: &str,
        einschaltung: Option<i64>,
        grund: &str,
    ) -> Ergebnis<bool> {
        self.schreiben(|schritt| {
            Ok(schritt.execute(
                "UPDATE konten SET an = 0, seit = ?2, aus_grund = ?3
                 WHERE konto_id = ?1 AND an = 1 AND einschaltung = coalesce(?4, einschaltung)",
                params![konto_id, jetzt_ms(), grund, einschaltung],
            )? == 1)
        })
    }

    /// Die eigene Marke ist beim Server weg.
    pub fn marke_vergessen(&self, konto_id: &str) -> Ergebnis<()> {
        self.schreiben(|schritt| {
            schritt.execute(
                "UPDATE konten SET marke = NULL WHERE konto_id = ?1",
                [konto_id],
            )?;
            Ok(())
        })
    }

    /// Empfangsserver und Schreiber, immer beide.
    pub fn zeuge_setzen(&self, konto_id: &str, (server, schreiber): (&str, &str)) -> Ergebnis<()> {
        self.schreiben(|schritt| {
            schritt.execute(
                "UPDATE konten SET empfangsserver = ?2, schreiber = ?3 WHERE konto_id = ?1",
                [konto_id, server, schreiber],
            )?;
            Ok(())
        })
    }

    /// Läuft das Konto noch unter dieser Einschaltung?
    pub fn gilt(&self, konto_id: &str, einschaltung: i64) -> Ergebnis<bool> {
        gilt(&self.verbindung(), konto_id, einschaltung)
    }

    pub fn stand_merken(&self, konto_id: &str, stand: &str, grund: Option<&str>) -> Ergebnis<()> {
        self.schreiben(|schritt| {
            schritt.execute(
                "UPDATE konten SET stand = ?2, stand_grund = ?3, stand_am = ?4
                 WHERE konto_id = ?1",
                params![konto_id, stand, grund, jetzt_ms()],
            )?;
            Ok(())
        })
    }

    pub fn stelle(&self, konto_id: &str) -> Ergebnis<Option<Eingangsstelle>> {
        let verbindung = self.verbindung();
        let Some((pfad, bestand, marke)) = verbindung
            .query_row(
                "SELECT pfad, bestand, marke FROM stellen WHERE konto_id = ?1",
                [konto_id],
                |zeile| Ok((zeile.get(0)?, zeile.get(1)?, zeile.get(2)?)),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let offen = verbindung
            .prepare("SELECT kennung, merkmal FROM offene WHERE konto_id = ?1 ORDER BY nr")?
            .query_map([konto_id], |zeile| {
                Ok(Eingangsmail {
                    kennung: zeile.get(0)?,
                    merkmal: zeile.get(1)?,
                })
            })?
            .collect::<Ergebnis<_>>()?;
        let bekannte = verbindung
            .prepare("SELECT kennung, merkmal FROM bekannte WHERE konto_id = ?1")?
            .query_map([konto_id], |zeile| Ok((zeile.get(0)?, zeile.get(1)?)))?
            .collect::<Ergebnis<HashMap<_, _>>>()?;
        Ok(Some(Eingangsstelle {
            pfad,
            bestand,
            marke,
            offen,
            bekannte,
        }))
    }

    /// Schreibt auf, was `runde` an `stelle` geändert hat. Marke und neue
    /// Offene in EINEM Schritt: Eine neue Marke ohne sie verlöre Mails.
    pub fn runde_merken(
        &self,
        konto_id: &str,
        einschaltung: i64,
        stelle: &Eingangsstelle,
        runde: Eingangsrunde,
    ) -> Ergebnis<bool> {
        self.schreiben(|schritt| {
            if !gilt(schritt, konto_id, einschaltung)? {
                return Ok(false);
            }
            if runde.neu_nummeriert {
                stelle_schreiben(schritt, konto_id, stelle)?;
            } else {
                kopf_schreiben(schritt, konto_id, stelle)?;
                let alte = stelle.offen.len().saturating_sub(runde.neue);
                offene_schreiben(schritt, konto_id, &stelle.offen[alte..])?;
            }
            Ok(true)
        })
    }

    /// Das Nachholen ist geklärt: Offen ist, was in `stelle` steht, und die
    /// unklaren liegen beiseite.
    pub fn erbe_antreten(
        &self,
        konto_id: &str,
        einschaltung: i64,
        stelle: &Eingangsstelle,
        unklare: &[Unklare],
        grund: &str,
        hinweis: &str,
    ) -> Ergebnis<bool> {
        self.schreiben(|schritt| {
            if !gilt(schritt, konto_id, einschaltung)? {
                return Ok(false);
            }
            stelle_schreiben(schritt, konto_id, stelle)?;
            for unklare in unklare {
                schritt.execute(
                    "INSERT INTO beiseite (konto_id, am, betreff, grund) VALUES (?1, ?2, ?3, ?4)",
                    params![konto_id, jetzt_ms(), unklare.betreff, grund],
                )?;
            }
            schritt.execute(
                "UPDATE konten SET erbt = NULL, hinweis = ?2 WHERE konto_id = ?1",
                [konto_id, hinweis],
            )?;
            Ok(true)
        })
    }

    /// Gleich geht eine Anfrage mit dieser Mail hinaus.
    pub fn unterwegs_merken(&self, konto_id: &str, kennung: &str) -> Ergebnis<()> {
        self.schreiben(|schritt| {
            schritt.execute(
                "UPDATE offene SET unterwegs = 1 WHERE konto_id = ?1 AND kennung = ?2",
                [konto_id, kennung],
            )?;
            Ok(())
        })
    }

    /// Die offenen, die nanohive vielleicht schon hat.
    pub fn unterwegs(&self, konto_id: &str) -> Ergebnis<HashSet<String>> {
        self.verbindung()
            .prepare("SELECT kennung FROM offene WHERE konto_id = ?1 AND unterwegs")?
            .query_map([konto_id], |zeile| zeile.get(0))?
            .collect()
    }

    /// Diese Mail ist nicht mehr offen.
    pub fn abschliessen(
        &self,
        konto_id: &str,
        einschaltung: i64,
        mail: &Eingangsmail,
        wie: &Abschluss,
    ) -> Ergebnis<bool> {
        self.schreiben(|schritt| {
            // Dass nanohive die Mail hat, stimmt auch nach dem Abschalten.
            if let Abschluss::Uebergeben(id) = wie {
                schritt.execute(
                    "UPDATE mails SET uebergeben = 1 WHERE konto_id = ?1 AND id = ?2",
                    [konto_id, id],
                )?;
            }
            if !gilt(schritt, konto_id, einschaltung)? {
                return Ok(false);
            }
            schritt.execute(
                "DELETE FROM offene WHERE konto_id = ?1 AND kennung = ?2",
                [konto_id, &mail.kennung],
            )?;
            if *wie != Abschluss::Weg {
                schritt.execute(
                    "INSERT OR REPLACE INTO bekannte VALUES (?1, ?2, ?3)",
                    [konto_id, &mail.kennung, &mail.merkmal],
                )?;
            }
            if let Abschluss::Beiseite { id, betreff, grund } = wie {
                schritt.execute(
                    "INSERT INTO beiseite (konto_id, id, am, betreff, grund)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![konto_id, id, jetzt_ms(), betreff, grund],
                )?;
            }
            Ok(true)
        })
    }

    pub fn ist_uebergeben(&self, konto_id: &str, id: &str) -> Ergebnis<bool> {
        self.verbindung()
            .prepare_cached("SELECT 1 FROM mails WHERE konto_id = ?1 AND id = ?2 AND uebergeben")?
            .exists([konto_id, id])
    }

    /// Schreibt auf, wie die Mail zu beantworten ist, und sagt, zu welchem
    /// Gespräch sie gehört. VOR der Übergabe zu rufen: Stirbt der Dienst
    /// gleich danach, kann trotzdem eine Aktion für sie kommen. Noch einmal
    /// gerufen, ist die Antwort dieselbe, denn dieselbe Mail muss bei
    /// nanohive auch gleich ankommen.
    pub fn merken(&self, konto_id: &str, zettel: &Merkzettel) -> Ergebnis<String> {
        let antwort = serde_json::to_string(&zettel.antwort)
            .map_err(|fehler| rusqlite::Error::ToSqlConversionFailure(fehler.into()))?;
        let jetzt = jetzt_ms();
        self.schreiben(|schritt| {
            schritt.execute(
                "UPDATE mails SET antwort = NULL, message_id = NULL, absender = NULL
                 WHERE antwort IS NOT NULL AND am < ?1",
                [jetzt - ANTWORT_BLEIBT_MS],
            )?;
            schritt.execute(
                "DELETE FROM beiseite WHERE am < ?1",
                [jetzt - ANTWORT_BLEIBT_MS],
            )?;
            let gespraech = gespraech(schritt, konto_id, zettel)?;
            schritt.execute(
                "INSERT INTO mails (konto_id, id, am, gespraech, message_id, absender, antwort)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT DO NOTHING",
                params![
                    konto_id,
                    zettel.id,
                    jetzt,
                    gespraech,
                    zettel.antwort.message_id,
                    zettel.absender,
                    antwort
                ],
            )?;
            schritt.query_row(
                "SELECT gespraech FROM mails WHERE konto_id = ?1 AND id = ?2",
                [konto_id, &zettel.id],
                |zeile| zeile.get(0),
            )
        })
    }

    /// Wohin eine Antwort auf diese Mail geht, wenn das noch bekannt ist.
    pub fn antwortziel(&self, konto_id: &str, id: &str) -> Ergebnis<Option<Antwortziel>> {
        let antwort: Option<Option<String>> = self
            .verbindung()
            .query_row(
                "SELECT antwort FROM mails WHERE konto_id = ?1 AND id = ?2",
                [konto_id, id],
                |zeile| zeile.get(0),
            )
            .optional()?;
        Ok(antwort
            .flatten()
            .and_then(|antwort| serde_json::from_str(&antwort).ok()))
    }

    pub fn offen(&self, konto_id: &str) -> Ergebnis<u32> {
        self.verbindung().query_row(
            "SELECT count(*) FROM offene WHERE konto_id = ?1",
            [konto_id],
            |zeile| zeile.get(0),
        )
    }

    /// Wie viele Mails nanohive hat und wann die letzte aufgenommen wurde.
    pub fn uebergebene(&self, konto_id: &str) -> Ergebnis<(u32, Option<i64>)> {
        self.verbindung().query_row(
            "SELECT count(*), max(am) FROM mails WHERE konto_id = ?1 AND uebergeben",
            [konto_id],
            |zeile| Ok((zeile.get(0)?, zeile.get(1)?)),
        )
    }

    /// Die neueste zuerst.
    pub fn beiseite(&self, konto_id: &str) -> Ergebnis<Vec<Beiseitegelegte>> {
        self.verbindung()
            .prepare(
                "SELECT id, am, betreff, grund FROM beiseite WHERE konto_id = ?1 ORDER BY nr DESC",
            )?
            .query_map([konto_id], |zeile| {
                Ok(Beiseitegelegte {
                    id: zeile.get(0)?,
                    am: zeile.get(1)?,
                    betreff: zeile.get(2)?,
                    grund: zeile.get(3)?,
                })
            })?
            .collect()
    }

    pub fn dienst_merken(&self, schluessel: &str, wert: &str) -> Ergebnis<()> {
        self.schreiben(|schritt| {
            schritt.execute(
                "INSERT OR REPLACE INTO dienst VALUES (?1, ?2)",
                [schluessel, wert],
            )?;
            Ok(())
        })
    }

    pub fn dienst(&self, schluessel: &str) -> Ergebnis<Option<String>> {
        self.verbindung()
            .query_row(
                "SELECT wert FROM dienst WHERE schluessel = ?1",
                [schluessel],
                |zeile| zeile.get(0),
            )
            .optional()
    }
}

const KONTO_LESEN: &str = "SELECT konto_id, name, adresse, an, einschaltung, seit, aus_grund, \
                           marke, empfangsserver, schreiber, stand, stand_grund, stand_am, \
                           ab, erbt, vorgeraet, hinweis \
                           FROM konten";

fn als_konto(zeile: &rusqlite::Row<'_>) -> Ergebnis<Kanalkonto> {
    Ok(Kanalkonto {
        konto_id: zeile.get(0)?,
        name: zeile.get(1)?,
        adresse: zeile.get(2)?,
        an: zeile.get(3)?,
        einschaltung: zeile.get(4)?,
        seit: zeile.get(5)?,
        aus_grund: zeile.get(6)?,
        marke: zeile.get(7)?,
        empfangsserver: zeile.get(8)?,
        schreiber: zeile.get(9)?,
        stand: zeile.get(10)?,
        stand_grund: zeile.get(11)?,
        stand_am: zeile.get(12)?,
        ab: zeile.get(13)?,
        erbt: zeile.get::<_, Option<String>>(14)?.map(|erbt| {
            erbt.split(',')
                .filter(|kennung| !kennung.is_empty())
                .map(str::to_owned)
                .collect()
        }),
        vorgeraet: zeile.get(15)?,
        hinweis: zeile.get(16)?,
    })
}

fn gilt(verbindung: &Connection, konto_id: &str, einschaltung: i64) -> Ergebnis<bool> {
    verbindung
        .prepare_cached("SELECT 1 FROM konten WHERE konto_id = ?1 AND an AND einschaltung = ?2")?
        .exists(params![konto_id, einschaltung])
}

fn stelle_leeren(schritt: &Transaction<'_>, konto_id: &str) -> Ergebnis<()> {
    for tabelle in ["stellen", "offene", "bekannte"] {
        schritt.execute(
            &format!("DELETE FROM {tabelle} WHERE konto_id = ?1"),
            [konto_id],
        )?;
    }
    Ok(())
}

fn stelle_schreiben(
    schritt: &Transaction<'_>,
    konto_id: &str,
    stelle: &Eingangsstelle,
) -> Ergebnis<()> {
    stelle_leeren(schritt, konto_id)?;
    kopf_schreiben(schritt, konto_id, stelle)?;
    offene_schreiben(schritt, konto_id, &stelle.offen)?;
    let mut einfuegen = schritt.prepare("INSERT INTO bekannte VALUES (?1, ?2, ?3)")?;
    for (kennung, merkmal) in &stelle.bekannte {
        einfuegen.execute([konto_id, kennung, merkmal])?;
    }
    Ok(())
}

fn kopf_schreiben(
    schritt: &Transaction<'_>,
    konto_id: &str,
    stelle: &Eingangsstelle,
) -> Ergebnis<()> {
    schritt.execute(
        "INSERT OR REPLACE INTO stellen VALUES (?1, ?2, ?3, ?4)",
        params![konto_id, stelle.pfad, stelle.bestand, stelle.marke],
    )?;
    Ok(())
}

fn offene_schreiben(
    schritt: &Transaction<'_>,
    konto_id: &str,
    mails: &[Eingangsmail],
) -> Ergebnis<()> {
    let mut einfuegen = schritt
        .prepare_cached("INSERT INTO offene (konto_id, kennung, merkmal) VALUES (?1, ?2, ?3)")?;
    for mail in mails {
        einfuegen.execute([konto_id, &mail.kennung, &mail.merkmal])?;
    }
    Ok(())
}

/// Das Gespräch, zu dem die Mail gehört: das einer Mail, auf die sie sich
/// bezieht, wenn ihr Absender bewiesen ist und schon früher bewiesen an genau
/// diesem Gespräch teilnahm. Eine frühere Mail nennen kann jeder, und der
/// Agent eines Gesprächs sagt weiter, was darin stand. Alle anderen beginnen
/// ein neues.
fn gespraech(schritt: &Transaction<'_>, konto_id: &str, zettel: &Merkzettel) -> Ergebnis<String> {
    if let Some(absender) = &zettel.absender {
        let mut suchen = schritt.prepare_cached(
            "SELECT genannte.gespraech FROM mails AS genannte
             JOIN mails AS eigene USING (konto_id, gespraech)
             WHERE konto_id = ?1 AND genannte.message_id = ?2 AND eigene.absender = ?3
             ORDER BY genannte.am DESC LIMIT 1",
        )?;
        for genannte in zettel.antwort.kette.iter().rev() {
            let gefunden = suchen
                .query_row([konto_id, genannte, absender], |zeile| zeile.get(0))
                .optional()?;
            if let Some(gespraech) = gefunden {
                return Ok(gespraech);
            }
        }
    }
    Ok(zettel.id.clone())
}

/// Wie das Konto bei nanohive heißt, etwa `info_example.org-3fa1c2d0`. Aus
/// der Adresse, nicht aus der Id im Kern: Die ist bei jeder Neueinrichtung
/// neu, und nanohive hielte es für ein anderes Konto.
pub fn kontoname(adresse: &str) -> String {
    let adresse = adresse.trim().to_lowercase();
    let lesbar: String = adresse
        .chars()
        .map(|z| {
            if z.is_ascii_alphanumeric() || matches!(z, '.' | '-' | '_') {
                z
            } else {
                '_'
            }
        })
        .take(55)
        .collect();
    format!("{lesbar}-{}", &pruefsumme(adresse.as_bytes())[..8])
}

pub fn jetzt_ms() -> i64 {
    let seit = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(seit.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
#[path = "ablage_tests.rs"]
mod tests;
