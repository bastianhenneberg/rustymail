//! Ein Postfach im Speicher für Unit-Tests, das an genau der Stelle stört,
//! die ein echter Server nur durch Zufall trifft: mitten im Ablegen, oder
//! zwischen Schreiben und Nachlesen.

use std::collections::HashMap;
use std::sync::Mutex;

use mail_proto::{
    Ergebnis, Flagge, Fundlage, Fundort, Kennungsliste, Kontobackend, Kontonotiz, Kopfzeilen,
    Ordner, Protokollfehler, Seite,
};

/// Was beim nächsten Schreiben schiefgeht.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stoerung {
    /// Die Verbindung reißt, nichts kam an.
    ReisstVorher,
    /// Die Verbindung reißt, das Geschriebene liegt aber da.
    ReisstNachher,
    /// Wie `ReisstVorher`, und danach antwortet der Server gar nicht mehr.
    BleibtWeg,
    Anmeldung,
}

#[derive(Default)]
struct Zustand {
    /// Message-Ids der abgelegten Nachrichten.
    mails: Vec<String>,
    notizen: HashMap<String, String>,
    notiz_danach: Option<String>,
    stoerung: Option<Stoerung>,
    weg: bool,
}

pub(crate) struct Testpostfach {
    zustand: Mutex<Zustand>,
    /// Die Suche nach der Message-Id findet nichts (Verzeichnis hinkt nach).
    pub suche_blind: bool,
    pub kann_notizen: bool,
    /// Was [`Kontobackend::ordner`] meldet. Ohne Angabe ein Fehler.
    pub ordner: Option<Vec<Ordner>>,
}

impl Testpostfach {
    pub fn neu() -> Self {
        Self {
            zustand: Mutex::default(),
            suche_blind: false,
            kann_notizen: true,
            ordner: None,
        }
    }

    /// Ein anderes Gerät überschreibt die Notiz gleich nach diesem.
    pub fn notiz_danach(&self, wert: String) {
        self.zustand.lock().unwrap().notiz_danach = Some(wert);
    }

    pub fn stoeren(&self, stoerung: Stoerung) {
        self.zustand.lock().unwrap().stoerung = Some(stoerung);
    }

    /// Wie viele Nachrichten wirklich beim Server liegen.
    pub fn abgelegt(&self) -> usize {
        self.zustand.lock().unwrap().mails.len()
    }
}

impl Zustand {
    fn erreichbar(&self) -> Ergebnis<()> {
        if self.weg {
            return Err(Protokollfehler::NichtErreichbar("weg".into()));
        }
        Ok(())
    }

    /// Schreibt, falls die Störung es zulässt, und meldet sie danach.
    fn schreiben(&mut self, was: impl FnOnce(&mut Self)) -> Ergebnis<()> {
        self.erreichbar()?;
        let stoerung = self.stoerung.take();
        if matches!(stoerung, None | Some(Stoerung::ReisstNachher)) {
            was(self);
        }
        match stoerung {
            None => Ok(()),
            Some(Stoerung::Anmeldung) => Err(Protokollfehler::AnmeldungAbgelehnt("nein".into())),
            Some(stoerung) => {
                self.weg = stoerung == Stoerung::BleibtWeg;
                Err(Protokollfehler::NichtErreichbar("gerissen".into()))
            }
        }
    }
}

#[async_trait::async_trait]
impl Kontobackend for Testpostfach {
    async fn kopfzeilen(&self, _: &str, _: Option<&str>, anzahl: u32) -> Ergebnis<Seite> {
        let zustand = self.zustand.lock().unwrap();
        zustand.erreichbar()?;
        Ok(Seite {
            kopfzeilen: zustand
                .mails
                .iter()
                .enumerate()
                .rev()
                .take(anzahl as usize)
                .map(|(stelle, message_id)| Kopfzeilen {
                    kennung: (stelle + 1).to_string(),
                    message_id: Some(message_id.clone()),
                    in_reply_to: None,
                    references: Vec::new(),
                    betreff: String::new(),
                    von_name: None,
                    von: String::new(),
                    an: Vec::new(),
                    kopie: Vec::new(),
                    gesendet_am: 0,
                    groesse: 0,
                    flaggen: Vec::new(),
                })
                .collect(),
            // Wie ein Server: Eine Marke heisst, es kommt noch mehr.
            weiter_ab: (zustand.mails.len() > anzahl as usize).then(|| "weiter".to_owned()),
            uidvalidity: Some(1),
            stand: None,
        })
    }

    async fn anhaengen(&self, _: &str, roh: &[u8], _: i64, _: &[Flagge]) -> Ergebnis<()> {
        let message_id = mail_parser::MessageParser::default()
            .parse(roh)
            .and_then(|mail| mail.message_id().map(|id| id.to_string()))
            .expect("Message-Id");
        self.zustand
            .lock()
            .unwrap()
            .schreiben(|zustand| zustand.mails.push(message_id))
    }

    async fn nach_message_id(&self, _: &str, gesucht: &str) -> Ergebnis<Fundlage> {
        let zustand = self.zustand.lock().unwrap();
        zustand.erreichbar()?;
        // Wie Stalwart: Die Suche sagt nichts, also ist nichts sicher.
        if self.suche_blind {
            return Ok(Fundlage::Unklar);
        }
        Ok(Fundlage::aus(
            zustand
                .mails
                .iter()
                .enumerate()
                .filter(|(_, message_id)| *message_id == gesucht)
                .map(|(stelle, _)| Fundort {
                    kennung: (stelle + 1).to_string(),
                    uidvalidity: Some(1),
                })
                .collect(),
        ))
    }

    async fn kontonotiz(&self, schluessel: &str) -> Ergebnis<Kontonotiz> {
        let zustand = self.zustand.lock().unwrap();
        zustand.erreichbar()?;
        Ok(match (self.kann_notizen, zustand.notizen.get(schluessel)) {
            (false, _) => Kontonotiz::KannNicht,
            (true, None) => Kontonotiz::Leer,
            (true, Some(wert)) => Kontonotiz::Wert(wert.clone()),
        })
    }

    async fn kontonotiz_setzen(&self, schluessel: &str, wert: Option<&str>) -> Ergebnis<bool> {
        if !self.kann_notizen {
            return Ok(false);
        }
        self.zustand.lock().unwrap().schreiben(|zustand| {
            let wert = zustand
                .notiz_danach
                .take()
                .or_else(|| wert.map(str::to_owned));
            match wert {
                Some(wert) => zustand.notizen.insert(schluessel.to_owned(), wert),
                None => zustand.notizen.remove(schluessel),
            };
        })?;
        Ok(true)
    }

    async fn kennungen(&self, _: &str) -> Ergebnis<Kennungsliste> {
        self.zustand.lock().unwrap().erreichbar()?;
        Ok(Kennungsliste {
            kennungen: Vec::new(),
            uidvalidity: Some(1),
            marke: Some("1".into()),
        })
    }

    async fn ordner(&self) -> Ergebnis<Vec<Ordner>> {
        self.ordner
            .clone()
            .ok_or(Protokollfehler::NochNichtGebaut("Test"))
    }
    async fn rohfassung(&self, _: &str, _: &str) -> Ergebnis<Vec<u8>> {
        Err(Protokollfehler::NochNichtGebaut("Test"))
    }
    async fn flaggen_setzen(&self, _: &str, _: &str, _: &[Flagge], _: &[Flagge]) -> Ergebnis<()> {
        Err(Protokollfehler::NochNichtGebaut("Test"))
    }
    async fn verschieben(&self, _: &str, _: &str, _: &str) -> Ergebnis<()> {
        Err(Protokollfehler::NochNichtGebaut("Test"))
    }
    async fn endgueltig_loeschen(&self, _: &str, _: &Fundort) -> Ergebnis<bool> {
        Err(Protokollfehler::NochNichtGebaut("Test"))
    }
    async fn entwuerfe_ordner_anlegen(&self) -> Ergebnis<String> {
        Err(Protokollfehler::NochNichtGebaut("Test"))
    }
    async fn senden(&self, _: &[u8], _: &str, _: &[String]) -> Ergebnis<()> {
        panic!("hier wird nie gesendet")
    }
}
