//! Vorschläge aus nanohive: ansehen und ablehnen.
//!
//! Ein Agent in nanohive schlägt vor, etwa eine Antwort zu entwerfen; ein
//! Mensch entscheidet. Der Kern zeigt dafür **alles**, was zur Entscheidung
//! gehört, und nimmt ein Nein entgegen. Freigeben kann er noch nicht.
//!
//! - **Nur im Arbeitsspeicher.** Vorschläge gehören nanohive. Hier liegt der
//!   letzte gelesene Stand, nichts davon in der Datenbank und nichts im
//!   Protokoll.
//! - **Entschieden wird über das, was auf dem Bildschirm steht.** Der Kern
//!   rechnet die Prüfsumme (`digest`) aus den gezeigten Angaben nach. Passt
//!   sie nicht, oder hat sich der Vorschlag seit dem Anzeigen geändert, geht
//!   keine Entscheidung hinaus.
//! - **Nichts wird vorgemerkt.** Ohne Verbindung keine Entscheidung.
//! - **Bekannte Aktionen stehen deutsch da** ([`nanohive_zugang::deutsch`]),
//!   aber nur in der Anzeige. Die Prüfsumme rechnet über das, was nanohive
//!   schickte.
//! - **Alle Texte sind reiner Text**, unsichtbare Zeichen ausgeschrieben
//!   (`<U+200B>`). Eine Oberfläche zeigt sie nie als HTML und macht keine
//!   Verweise daraus. Der Wert eines Feldes gehört in einen eigenen Rahmen,
//!   sonst kann sein Text wie ein weiteres Feld aussehen.
//!
//! Den Zugangsschlüssel gibt die Plattform bei jedem Start mit
//! ([`Kern::nanohive_verbinden`]); der Kern legt ihn nirgends ab. Auf dem
//! Desktop liegt er im Schlüsselbund.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mail_proto::zeitpunkt::aus_rfc3339;
use nanohive_zugang::anzeige::{auf_einer_zeile, ausgeschrieben};
use nanohive_zugang::deutsch;
use nanohive_zugang::{OhneAntwort, Ort, Schluessel, Vorschlag, Zugang, Zugangsfehler};
use thiserror::Error;

use crate::ereignis::Ereignis;
use crate::kern::{Kern, jetzt_ms, speicherfehler};
use crate::konto::kontoname;

/// Unentschieden verfällt ein Vorschlag bei nanohive nach 24 Stunden.
const VERFAELLT_NACH_MS: i64 = 24 * 60 * 60 * 1000;

/// Steht an jedem Vorschlag, bis der Kern freigeben kann.
const FREIGEBEN_NUR_MIT_HIVE: &str = "Freigeben zurzeit nur mit hive";

/// Wo nanohive auf diesem Rechner hört.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Nanohiveort {
    /// Ein Unix-Socket.
    Socket { pfad: String },
    /// Ein Port auf `127.0.0.1`. Eine andere Adresse gibt es nicht: Die
    /// Verbindung ist nicht verschlüsselt.
    Lokal { port: u16 },
}

#[derive(Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Nanohivezugang {
    pub ort: Nanohiveort,
    pub schluessel: String,
}

impl fmt::Debug for Nanohivezugang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Nanohivezugang")
            .field("ort", &self.ort)
            .finish_non_exhaustive()
    }
}

/// Der Bereich „Vorschläge“, fertig zum Anzeigen.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Vorschlagsliste {
    /// Ob ein nanohive eingerichtet ist. Sonst gibt es den Bereich nicht.
    pub eingerichtet: bool,
    /// Was beim letzten Lesen schiefging, als deutscher Satz. Die Liste zeigt
    /// dann den letzten Stand, und entschieden wird erst, wenn nanohive wieder
    /// da ist.
    pub stoerung: Option<String>,
    /// Was die Technik dazu sagt, oft englisch. Gehört unter „Details“, nicht
    /// in den Satz.
    pub stoerung_technik: Option<String>,
    /// Wann zuletzt gelesen wurde, in Millisekunden.
    pub gelesen_am: Option<i64>,
    /// Was auf eine Entscheidung wartet, das älteste zuerst.
    pub wartende: Vec<Vorschlagszeile>,
    /// Mails, die kein Agent beantwortet hat. Um sie kümmert sich ein Mensch.
    pub unbeantwortet: Vec<Unbeantwortet>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Vorschlagszeile {
    pub id: String,
    /// Wen die Antwort erreicht. Steht zuerst und wird nie gekürzt; darin darf
    /// sich niemand irren.
    pub antwort_an: String,
    /// Die Adresse des Kontos, wenn es hier eingerichtet ist, sonst der Name,
    /// den nanohive ihm gibt.
    pub konto: String,
    /// `None`: auf diesem Gerät nicht eingerichtet. Gezeigt wird der Vorschlag
    /// trotzdem, sonst verfiele er unbemerkt.
    pub konto_id: Option<String>,
    /// Der Absender in den Worten der Mail. Bewiesen ist er nicht.
    pub von: String,
    pub betreff: String,
    /// Deutsch, wenn wir die Aktion kennen, sonst ihr Name bei nanohive.
    pub aktion: String,
    pub wirkung: Vorschlagswirkung,
    /// In Millisekunden, `None`, wenn nanohive keinen lesbaren Zeitpunkt nennt.
    pub vorgeschlagen_am: Option<i64>,
    pub verfaellt_am: Option<i64>,
}

/// Was die Aktion bewirkt.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Vorschlagswirkung {
    BleibtImHaus,
    GehtNachAussen,
    Unwiderruflich,
    /// Kennt diese Fassung nicht. Zu zeigen wie die strengste.
    Unbekannt {
        wort: String,
    },
}

/// Ein Vorschlag, ganz.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Vorschlagsansicht {
    pub zeile: Vorschlagszeile,
    /// Der Stand, den diese Ansicht zeigt. Gehört unverändert zu
    /// [`Kern::vorschlag_ablehnen`].
    pub digest: String,
    /// Was die Aktion tut, in den Worten dessen, der den Kanal gebaut hat;
    /// deutsch, wenn sie wörtlich die bekannte ist.
    pub beschreibung: String,
    pub felder: Vec<Vorschlagsfeld>,
    /// `None`: Ablehnen geht. Sonst, warum nicht.
    pub ablehnen_gesperrt: Option<String>,
    /// Steht, wo später „Freigeben“ steht.
    pub freigeben_gesperrt: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Vorschlagsfeld {
    pub beschriftung: String,
    /// Ungekürzt, mit Zeilenumbrüchen.
    pub wert: String,
}

/// Eine Mail ohne Antwort eines Agenten.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Unbeantwortet {
    pub konto: String,
    pub konto_id: Option<String>,
    /// `None`, wenn nanohive nicht einmal das lesen konnte.
    pub von: Option<String>,
    pub betreff: Option<String>,
    /// Wie es steht, als Satzteil, etwa „gescheitert nach 3 Versuchen“.
    pub stand: String,
    pub grund: Option<String>,
    pub empfangen_am: Option<i64>,
}

/// Was beim Lesen und Entscheiden schiefgehen kann. Ein eigener Typ neben
/// `Fehler`: Der spricht vom Postfach.
///
/// Der Text (`Display`) ist ein deutscher Satz für den Menschen. Was die
/// Technik dazu sagt, oft englisch, steht in `grund` und kommt über
/// [`Vorschlagsfehler::technik`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum Vorschlagsfehler {
    #[error("Es ist kein nanohive eingerichtet.")]
    NichtEingerichtet,
    #[error("Der Zugang zu nanohive ist nicht brauchbar.")]
    Zugang { grund: String },
    /// Es ist sicher nichts geschehen. Wiederholbar.
    #[error("nanohive ist nicht erreichbar. Läuft es auf diesem Rechner?")]
    NichtErreichbar { grund: String },
    /// Die Antwort blieb aus. Neu lesen zeigt, ob die Ablehnung ankam.
    #[error("nanohive hat nicht geantwortet. Ob die Ablehnung ankam, ist offen.")]
    Unklar { grund: String },
    #[error("nanohive kennt den Schlüssel dieser App nicht (mehr).")]
    SchluesselAbgelehnt,
    #[error("Der Schlüssel dieser App darf das nicht.")]
    KeinRecht { grund: String },
    /// Der Text ist nicht mehr der gezeigte. Entschieden ist nichts.
    #[error("Der Vorschlag hat sich geändert, seit er angezeigt wurde. Bitte neu ansehen.")]
    Geaendert,
    #[error("Über den Vorschlag ist schon entschieden: {stand}.")]
    SchonEntschieden { stand: String },
    #[error("Diesen Vorschlag gibt es nicht mehr.")]
    NichtGefunden,
    #[error(
        "Die Prüfsumme passt nicht zu dem, was hier steht. Über diesen Vorschlag lässt sich \
         hier nicht entscheiden."
    )]
    PruefsummeFalsch,
    #[error("nanohive hat unerwartet geantwortet.")]
    Unerwartet { grund: String },
    #[error("Der lokale Speicher dieser App ist nicht lesbar.")]
    Speicher { grund: String },
}

impl Vorschlagsfehler {
    /// Was die Technik dazu sagt, für „Details“. `None`, wenn der Satz alles
    /// sagt.
    pub fn technik(&self) -> Option<&str> {
        match self {
            Self::Zugang { grund }
            | Self::NichtErreichbar { grund }
            | Self::Unklar { grund }
            | Self::KeinRecht { grund }
            | Self::Unerwartet { grund }
            | Self::Speicher { grund } => Some(grund).filter(|grund| !grund.is_empty()),
            Self::NichtEingerichtet
            | Self::SchluesselAbgelehnt
            | Self::Geaendert
            | Self::SchonEntschieden { .. }
            | Self::NichtGefunden
            | Self::PruefsummeFalsch => None,
        }
        .map(String::as_str)
    }
}

impl From<Zugangsfehler> for Vorschlagsfehler {
    fn from(fehler: Zugangsfehler) -> Self {
        match fehler {
            Zugangsfehler::Schluessel => Self::Zugang {
                grund: fehler.to_string(),
            },
            // Beim Lesen ist auch eine verlorene Antwort nur „nicht erreichbar“;
            // `vorschlag_ablehnen` unterscheidet.
            Zugangsfehler::NichtDa(grund) | Zugangsfehler::Verloren(grund) => {
                Self::NichtErreichbar { grund }
            }
            Zugangsfehler::Abgewiesen { status: 401, .. } => Self::SchluesselAbgelehnt,
            Zugangsfehler::Abgewiesen { status: 403, grund } => Self::KeinRecht { grund },
            Zugangsfehler::Abgewiesen { status, grund } => Self::Unerwartet {
                grund: format!("{status} {grund}"),
            },
            Zugangsfehler::Unverstaendlich(grund) => Self::Unerwartet { grund },
        }
    }
}

/// Was nanohive zuletzt sagte.
#[derive(Debug, Clone, Default, PartialEq)]
struct Bestand {
    wartende: Vec<Vorschlag>,
    ohne_antwort: Vec<OhneAntwort>,
    darf_ablehnen: bool,
}

#[derive(Default)]
struct Stand {
    zugang: Option<Arc<Zugang>>,
    bestand: Bestand,
    stoerung: Option<Vorschlagsfehler>,
    gelesen_am: Option<i64>,
}

#[derive(Default)]
pub(crate) struct Vorschlagsbuch {
    stand: Mutex<Stand>,
    /// Lesen und Entscheiden nacheinander: Eine Liste, die vor einer Ablehnung
    /// geholt wurde, brächte den Vorschlag sonst danach zurück.
    gang: tokio::sync::Mutex<()>,
}

impl Vorschlagsbuch {
    fn stand(&self) -> MutexGuard<'_, Stand> {
        // Der Stand wird immer als Ganzes gesetzt; halb ist er nie.
        self.stand.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Sagt dem Kern, wo nanohive hört und womit die App sich ausweist. Gilt
    /// bis zum Ende des Prozesses und stellt noch keine Verbindung her.
    pub async fn nanohive_verbinden(&self, zugang: Nanohivezugang) -> Result<(), Vorschlagsfehler> {
        let ort = match zugang.ort {
            Nanohiveort::Socket { pfad } => Ort::Socket(pfad.into()),
            Nanohiveort::Lokal { port } => Ort::Lokal(port),
        };
        let neuer = Zugang::neu(&ort, Schluessel::neu(&zugang.schluessel)?)?;
        *self.vorschlagsbuch.stand() = Stand {
            zugang: Some(Arc::new(neuer)),
            ..Stand::default()
        };
        self.hoerer.hoere(Ereignis::VorschlaegeGeaendert);
        Ok(())
    }

    /// Vergisst nanohive samt Schlüssel und allen Vorschlägen.
    pub async fn nanohive_trennen(&self) {
        *self.vorschlagsbuch.stand() = Stand::default();
        self.hoerer.hoere(Ereignis::VorschlaegeGeaendert);
    }

    /// Liest neu, was nanohive hat, und meldet `VorschlaegeGeaendert`, wenn
    /// sich etwas getan hat. nanohive kann das noch nicht von selbst sagen;
    /// die Oberfläche ruft es im Takt und beim Öffnen des Bereichs.
    pub async fn vorschlaege_abgleichen(&self) -> Result<(), Vorschlagsfehler> {
        let _gang = self.vorschlagsbuch.gang.lock().await;
        self.vorschlaege_lesen().await
    }

    /// Der letzte gelesene Stand, ohne nachzufragen.
    pub async fn vorschlaege(&self) -> Result<Vorschlagsliste, Vorschlagsfehler> {
        let konten = self.konten_bei_nanohive()?;
        let stand = self.vorschlagsbuch.stand();
        Ok(Vorschlagsliste {
            eingerichtet: stand.zugang.is_some(),
            stoerung: stand.stoerung.as_ref().map(ToString::to_string),
            stoerung_technik: stand
                .stoerung
                .as_ref()
                .and_then(Vorschlagsfehler::technik)
                .map(str::to_owned),
            gelesen_am: stand.gelesen_am,
            wartende: stand
                .bestand
                .wartende
                .iter()
                .map(|vorschlag| als_zeile(vorschlag, &konten))
                .collect(),
            unbeantwortet: stand
                .bestand
                .ohne_antwort
                .iter()
                .map(|mail| als_unbeantwortet(mail, &konten))
                .collect(),
        })
    }

    /// Ein Vorschlag mit allem, was zur Entscheidung gehört, aus dem letzten
    /// gelesenen Stand.
    pub async fn vorschlag(&self, id: String) -> Result<Vorschlagsansicht, Vorschlagsfehler> {
        let konten = self.konten_bei_nanohive()?;
        let stand = self.vorschlagsbuch.stand();
        let vorschlag = stand
            .bestand
            .finden(&id)
            .ok_or(Vorschlagsfehler::NichtGefunden)?;
        Ok(Vorschlagsansicht {
            zeile: als_zeile(vorschlag, &konten),
            digest: vorschlag.digest.clone(),
            // Nur hier, in der Anzeige, wird übersetzt. `vorschlag` selbst,
            // woraus die Prüfsumme entsteht, bleibt, wie nanohive ihn schickte.
            beschreibung: auf_einer_zeile(deutsch::beschreibung(
                &vorschlag.channel,
                &vorschlag.action,
                &vorschlag.description,
            )),
            felder: vorschlag
                .fields
                .iter()
                .map(|feld| Vorschlagsfeld {
                    beschriftung: auf_einer_zeile(deutsch::beschriftung(
                        &vorschlag.channel,
                        &vorschlag.action,
                        &feld.name,
                        &feld.label,
                    )),
                    wert: ausgeschrieben(&feld.als_text()),
                })
                .collect(),
            ablehnen_gesperrt: stand
                .bestand
                .entscheidbar(vorschlag)
                .err()
                .map(|fehler| fehler.to_string()),
            freigeben_gesperrt: FREIGEBEN_NUR_MIT_HIVE.to_owned(),
        })
    }

    /// Lehnt einen Vorschlag ab. `digest` ist der aus der [`Vorschlagsansicht`],
    /// die der Mensch vor sich hatte: Hat sich der Vorschlag seitdem geändert,
    /// geschieht nichts, und der Fehler sagt es.
    pub async fn vorschlag_ablehnen(
        &self,
        id: String,
        digest: String,
    ) -> Result<(), Vorschlagsfehler> {
        let _gang = self.vorschlagsbuch.gang.lock().await;
        let (zugang, vorschlag) = {
            let stand = self.vorschlagsbuch.stand();
            let zugang = stand
                .zugang
                .clone()
                .ok_or(Vorschlagsfehler::NichtEingerichtet)?;
            let vorschlag = stand
                .bestand
                .finden(&id)
                .ok_or(Vorschlagsfehler::NichtGefunden)?;
            if vorschlag.digest != digest {
                return Err(Vorschlagsfehler::Geaendert);
            }
            stand.bestand.entscheidbar(vorschlag)?;
            (zugang, vorschlag.clone())
        };

        match zugang.ablehnen(&vorschlag).await {
            Ok(danach) if danach.id == id && danach.state == "refused" => {
                self.vorschlaege_setzen(&zugang, |stand| {
                    stand.bestand.wartende.retain(|einer| einer.id != id);
                });
                Ok(())
            }
            Ok(danach) => Err(Vorschlagsfehler::Unerwartet {
                grund: format!(
                    "Der Vorschlag steht danach auf „{}“",
                    stand_wort(&danach.state)
                ),
            }),
            Err(Zugangsfehler::Verloren(grund)) => Err(Vorschlagsfehler::Unklar { grund }),
            Err(Zugangsfehler::Abgewiesen {
                status: 404 | 409,
                grund,
            }) => {
                // Der Grund steht nur als englischer Satz da. Was los ist, sagt
                // der Vorschlag selbst, und die Liste stimmt danach wieder.
                self.vorschlaege_lesen().await?;
                let jetzt = zugang
                    .alle()
                    .await?
                    .into_iter()
                    .find(|einer| einer.id == id);
                Err(match jetzt {
                    None => Vorschlagsfehler::NichtGefunden,
                    Some(jetzt) if jetzt.state != "waiting" => Vorschlagsfehler::SchonEntschieden {
                        stand: stand_wort(&jetzt.state),
                    },
                    Some(jetzt) if jetzt.digest != digest => Vorschlagsfehler::Geaendert,
                    Some(_) => Vorschlagsfehler::Unerwartet { grund },
                })
            }
            Err(fehler) => Err(fehler.into()),
        }
    }
}

impl Kern {
    /// Nur unter `gang` rufen.
    async fn vorschlaege_lesen(&self) -> Result<(), Vorschlagsfehler> {
        let zugang = self
            .vorschlagsbuch
            .stand()
            .zugang
            .clone()
            .ok_or(Vorschlagsfehler::NichtEingerichtet)?;
        let gelesen = bestand_holen(&zugang).await.map_err(Vorschlagsfehler::from);
        let ergebnis = gelesen.as_ref().map(|_| ()).map_err(Clone::clone);
        self.vorschlaege_setzen(&zugang, |stand| match gelesen {
            Ok(bestand) => {
                stand.bestand = bestand;
                stand.stoerung = None;
                stand.gelesen_am = Some(jetzt_ms());
            }
            Err(fehler) => {
                // Wer nicht mehr lesen darf, sieht auch den alten Stand nicht.
                if matches!(
                    fehler,
                    Vorschlagsfehler::SchluesselAbgelehnt | Vorschlagsfehler::KeinRecht { .. }
                ) {
                    stand.bestand = Bestand::default();
                }
                stand.stoerung = Some(fehler);
            }
        });
        ergebnis
    }

    /// Ändert den Stand und meldet es, wenn etwas anders zu zeigen ist. Tut
    /// nichts, wenn die App inzwischen einen anderen Zugang hat.
    fn vorschlaege_setzen(&self, zugang: &Arc<Zugang>, aendern: impl FnOnce(&mut Stand)) {
        let geaendert = {
            let mut stand = self.vorschlagsbuch.stand();
            if !stand
                .zugang
                .as_ref()
                .is_some_and(|jetziger| Arc::ptr_eq(jetziger, zugang))
            {
                return;
            }
            let vorher = (stand.bestand.clone(), stand.stoerung.clone());
            aendern(&mut stand);
            vorher != (stand.bestand.clone(), stand.stoerung.clone())
        };
        // Erst ohne die Sperre: Der Hörer darf gleich wieder lesen.
        if geaendert {
            self.hoerer.hoere(Ereignis::VorschlaegeGeaendert);
        }
    }

    fn konten_bei_nanohive(&self) -> Result<Vec<Eigenes>, Vorschlagsfehler> {
        let zeilen = self
            .speicher()
            .and_then(|speicher| speicher.konten().map_err(speicherfehler))
            .map_err(|fehler| Vorschlagsfehler::Speicher {
                grund: fehler.to_string(),
            })?;
        Ok(zeilen
            .into_iter()
            .map(|zeile| Eigenes {
                name: kontoname(&zeile.adresse),
                id: zeile.id,
                adresse: zeile.adresse,
            })
            .collect())
    }
}

/// Ein Konto dieses Geräts und wie nanohive es nennt.
struct Eigenes {
    name: String,
    id: String,
    adresse: String,
}

impl Bestand {
    fn finden(&self, id: &str) -> Option<&Vorschlag> {
        self.wartende.iter().find(|einer| einer.id == id)
    }

    fn entscheidbar(&self, vorschlag: &Vorschlag) -> Result<(), Vorschlagsfehler> {
        if !vorschlag.pruefsumme_stimmt() {
            return Err(Vorschlagsfehler::PruefsummeFalsch);
        }
        if !self.darf_ablehnen {
            return Err(Vorschlagsfehler::KeinRecht {
                grund: "Ihm fehlt das Recht, abzulehnen.".to_owned(),
            });
        }
        Ok(())
    }
}

async fn bestand_holen(zugang: &Zugang) -> Result<Bestand, Zugangsfehler> {
    Ok(Bestand {
        darf_ablehnen: zugang.ich().await?.darf("refuse"),
        wartende: zugang.wartende().await?,
        ohne_antwort: zugang.ohne_antwort().await?,
    })
}

/// Anzeigename und Kennung des Kontos.
fn konto(kanal: &str, name: &str, konten: &[Eigenes]) -> (String, Option<String>) {
    match konten.iter().find(|eigenes| eigenes.name == name) {
        Some(eigenes) => (auf_einer_zeile(&eigenes.adresse), Some(eigenes.id.clone())),
        None => (auf_einer_zeile(&format!("{kanal}/{name}")), None),
    }
}

fn als_zeile(vorschlag: &Vorschlag, konten: &[Eigenes]) -> Vorschlagszeile {
    let (konto, konto_id) = konto(&vorschlag.channel, &vorschlag.account, konten);
    let vorgeschlagen_am = aus_rfc3339(&vorschlag.created_at);
    Vorschlagszeile {
        id: vorschlag.id.clone(),
        antwort_an: vorschlag
            .about
            .reply_to
            .as_deref()
            .map_or_else(|| "(nicht bekannt)".to_owned(), auf_einer_zeile),
        konto,
        konto_id,
        von: auf_einer_zeile(&vorschlag.about.from),
        betreff: auf_einer_zeile(&vorschlag.about.subject),
        aktion: auf_einer_zeile(deutsch::aktion(
            &vorschlag.channel,
            &vorschlag.action,
            &vorschlag.description,
        )),
        wirkung: match vorschlag.effect.as_str() {
            "inward" => Vorschlagswirkung::BleibtImHaus,
            "outward" => Vorschlagswirkung::GehtNachAussen,
            "destructive" => Vorschlagswirkung::Unwiderruflich,
            wort => Vorschlagswirkung::Unbekannt {
                wort: auf_einer_zeile(wort),
            },
        },
        vorgeschlagen_am,
        verfaellt_am: vorgeschlagen_am.map(|am| am + VERFAELLT_NACH_MS),
    }
}

fn als_unbeantwortet(mail: &OhneAntwort, konten: &[Eigenes]) -> Unbeantwortet {
    let (konto, konto_id) = konto(&mail.channel, &mail.account, konten);
    let versuche = match mail.tries {
        1 => "1 Versuch".to_owned(),
        viele => format!("{viele} Versuchen"),
    };
    let bezug = mail.about.as_ref();
    Unbeantwortet {
        konto,
        konto_id,
        von: bezug.map(|bezug| auf_einer_zeile(&bezug.from)),
        betreff: bezug.map(|bezug| auf_einer_zeile(&bezug.subject)),
        stand: match (mail.state.as_str(), mail.tries) {
            ("waiting", _) => format!("wird nach {versuche} erneut versucht"),
            ("refused", _) => "nicht angenommen".to_owned(),
            (_, 0) => "gescheitert".to_owned(),
            _ => format!("gescheitert nach {versuche}"),
        },
        grund: mail.reason.as_deref().map(auf_einer_zeile),
        empfangen_am: aus_rfc3339(&mail.received_at),
    }
}

/// Dieselben Wörter wie in `hive`.
fn stand_wort(stand: &str) -> String {
    match stand {
        "waiting" => "wartet",
        "approved" => "freigegeben",
        "started" => "wird ausgeführt",
        "done" => "erledigt",
        "failed" => "gescheitert",
        "unknown" => "unklar, bitte nachsehen",
        "refused" => "abgelehnt",
        "expired" => "abgelaufen",
        "withdrawn" => "zurückgezogen",
        anderer => return auf_einer_zeile(anderer),
    }
    .to_owned()
}

#[cfg(test)]
#[path = "vorschlaege_tests.rs"]
mod tests;
