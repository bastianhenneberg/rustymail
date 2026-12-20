use std::sync::{Arc, Mutex};

use mail_proto::{Flagge, Kennungsliste, Ordner, Protokollfehler, Seite};

use super::*;
use crate::ereignis::{Ereignis, EreignisHoerer};
use crate::kern::Einrichtung;
use crate::tresor::Tresor;

struct Ohne;

impl Tresor for Ohne {
    fn lies(&self, _: String) -> Ergebnis<Option<String>> {
        Ok(None)
    }
    fn schreib(&self, _: String, _: String) -> Ergebnis<()> {
        Ok(())
    }
    fn loesche(&self, _: String) -> Ergebnis<()> {
        Ok(())
    }
}

impl EreignisHoerer for Ohne {
    fn hoere(&self, _: Ereignis) {}
}

/// Ein Eingang, die älteste Mail zuerst: Kennung und Nummer der Mail.
#[derive(Default)]
struct Innen {
    mails: Vec<(String, u32)>,
    uidvalidity: Option<u32>,
    /// Wie JMAP mit `cannotCalculateChanges`: Die Marke hilft nie.
    ohne_abkuerzung: bool,
    kopfzeilen_abgelehnt: bool,
    /// So oft wurde der ganze Ordner aufgezählt.
    aufgezaehlt: usize,
}

struct Server(Mutex<Innen>);

impl Server {
    fn aendern(&self, wie: impl FnOnce(&mut Innen)) {
        wie(&mut self.0.lock().unwrap());
    }
}

#[async_trait::async_trait]
impl Kontobackend for Server {
    async fn ordner(&self) -> mail_proto::Ergebnis<Vec<Ordner>> {
        Ok(vec![Ordner {
            pfad: "m1".into(),
            name: "Eingang".into(),
            trenner: '/',
            gesamt: 0,
            ungelesen: 0,
            rolle: Some("inbox".into()),
            uidvalidity: None,
            highestmodseq: None,
        }])
    }
    async fn kennungen(&self, _: &str) -> mail_proto::Ergebnis<Kennungsliste> {
        let mut innen = self.0.lock().unwrap();
        innen.aufgezaehlt += 1;
        Ok(Kennungsliste {
            kennungen: innen.mails.iter().map(|(k, _)| k.clone()).collect(),
            uidvalidity: innen.uidvalidity,
            marke: Some(innen.mails.len().to_string()),
        })
    }
    async fn neue_kennungen(
        &self,
        _: &str,
        uidvalidity: Option<u32>,
        marke: &str,
    ) -> mail_proto::Ergebnis<Option<Kennungsliste>> {
        let innen = self.0.lock().unwrap();
        if innen.ohne_abkuerzung || innen.uidvalidity != uidvalidity {
            return Ok(None);
        }
        let ab: usize = marke.parse().unwrap();
        Ok(Some(Kennungsliste {
            kennungen: innen.mails[ab..].iter().map(|(k, _)| k.clone()).collect(),
            uidvalidity,
            marke: Some(innen.mails.len().to_string()),
        }))
    }
    async fn kopfzeilen_von(
        &self,
        _: &str,
        _: Option<u32>,
        kennungen: &[String],
    ) -> mail_proto::Ergebnis<Option<Vec<Kopfzeilen>>> {
        assert!(kennungen.len() <= KOPFZEILEN_JE_ANFRAGE);
        let innen = self.0.lock().unwrap();
        if innen.kopfzeilen_abgelehnt {
            return Err(Protokollfehler::Unerwartet("Test".into()));
        }
        let gefragt = innen.mails.iter().filter(|(k, _)| kennungen.contains(k));
        Ok(Some(gefragt.map(|(k, n)| kopf(k, *n)).collect()))
    }
    async fn rohfassung_von(&self, _: &str, fundort: &Fundort) -> mail_proto::Ergebnis<Rohfund> {
        let innen = self.0.lock().unwrap();
        if innen.uidvalidity != fundort.uidvalidity {
            return Ok(Rohfund::AndererBestand);
        }
        let mail = innen.mails.iter().find(|(k, _)| *k == fundort.kennung);
        Ok(mail.map_or(Rohfund::Weg, |(_, n)| {
            Rohfund::Da(format!("Mail {n}").into_bytes())
        }))
    }

    async fn kopfzeilen(&self, _: &str, _: Option<&str>, _: u32) -> mail_proto::Ergebnis<Seite> {
        Err(Protokollfehler::NochNichtGebaut("Test"))
    }
    async fn rohfassung(&self, _: &str, _: &str) -> mail_proto::Ergebnis<Vec<u8>> {
        Err(Protokollfehler::NochNichtGebaut("Test"))
    }
    async fn flaggen_setzen(
        &self,
        _: &str,
        _: &str,
        _: &[Flagge],
        _: &[Flagge],
    ) -> mail_proto::Ergebnis<()> {
        Ok(())
    }
    async fn verschieben(&self, _: &str, _: &str, _: &str) -> mail_proto::Ergebnis<()> {
        Ok(())
    }
    async fn anhaengen(&self, _: &str, _: &[u8], _: i64, _: &[Flagge]) -> mail_proto::Ergebnis<()> {
        Ok(())
    }
    async fn nach_message_id(&self, _: &str, _: &str) -> mail_proto::Ergebnis<Vec<Fundort>> {
        Ok(Vec::new())
    }
    async fn endgueltig_loeschen(&self, _: &str, _: &Fundort) -> mail_proto::Ergebnis<bool> {
        Ok(true)
    }
    async fn entwuerfe_ordner_anlegen(&self) -> mail_proto::Ergebnis<String> {
        Err(Protokollfehler::NochNichtGebaut("Test"))
    }
    async fn senden(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Ergebnis<()> {
        Ok(())
    }
}

fn kopf(kennung: &str, nummer: u32) -> Kopfzeilen {
    Kopfzeilen {
        kennung: kennung.to_owned(),
        message_id: Some(format!("m{nummer}@x")),
        in_reply_to: None,
        references: Vec::new(),
        betreff: format!("Mail {nummer}"),
        von_name: None,
        von: "eva@x.de".into(),
        an: Vec::new(),
        kopie: Vec::new(),
        gesendet_am: i64::from(nummer),
        groesse: 1,
        flaggen: Vec::new(),
    }
}

struct Aufbau {
    kern: Arc<Kern>,
    server: Arc<Server>,
    _ordner: tempfile::TempDir,
}

impl Aufbau {
    fn neu(protokoll: &str, innen: Innen) -> Self {
        let ordner = tempfile::tempdir().expect("Verzeichnis");
        let kern = Kern::neu(
            Einrichtung {
                datenverzeichnis: ordner.path().to_string_lossy().into_owned(),
            },
            Arc::new(Ohne),
            Arc::new(Ohne),
        )
        .expect("Kern");
        kern.speicher()
            .expect("Speicher")
            .konto_schreiben(&mail_store::KontoZeile {
                id: "k1".into(),
                beschriftung: "Ich".into(),
                adresse: "ich@x.de".into(),
                protokoll: protokoll.into(),
                zugang_json: None,
                tresor_kennung: None,
                zuletzt_geprueft_am: None,
                gesundheit: None,
                absendername: None,
            })
            .expect("Konto");
        let server = Arc::new(Server(Mutex::new(innen)));
        kern.gemerkte_backends()
            .expect("Verbindungen")
            .insert("k1".into(), server.clone());
        Self {
            kern,
            server,
            _ordner: ordner,
        }
    }

    fn imap(mails: impl Iterator<Item = u32>) -> Self {
        Self::neu(
            "imap",
            Innen {
                mails: mails.map(|n| (n.to_string(), n)).collect(),
                uidvalidity: Some(1),
                ..Innen::default()
            },
        )
    }

    async fn vormerken(&self) -> Eingangsstelle {
        self.kern.eingang_vormerken("k1").await.expect("vormerken")
    }

    async fn runde(&self, stelle: &mut Eingangsstelle) -> Eingangsrunde {
        self.kern.eingang_neue("k1", stelle).await.expect("Runde")
    }

    /// Eine Runde, und alles Offene weiterreichen.
    async fn abholen(&self, stelle: &mut Eingangsstelle) -> Vec<String> {
        self.runde(stelle).await;
        let mut texte = Vec::new();
        for mail in stelle.offen.clone() {
            match self.kern.eingang_lesen("k1", stelle, &mail).await {
                Ok(Eingangslesung::Post(post)) => {
                    assert_eq!(post.id, pruefsumme(&post.roh));
                    texte.push(String::from_utf8(post.roh).unwrap());
                    stelle.erledigt(&mail);
                }
                anderes => panic!("{anderes:?}"),
            }
        }
        texte
    }
}

fn texte(nummern: impl Iterator<Item = u32>) -> Vec<String> {
    nummern.map(|n| format!("Mail {n}")).collect()
}

#[tokio::test]
async fn nach_einer_pause_kommt_jede_mail_genau_einmal() {
    let aufbau = Aufbau::imap(1..=30);
    let mut stelle = aufbau.vormerken().await;
    assert!(aufbau.abholen(&mut stelle).await.is_empty(), "alles alt");

    aufbau
        .server
        .aendern(|i| i.mails.extend((31..=480).map(|n| (n.to_string(), n))));
    assert_eq!(aufbau.abholen(&mut stelle).await, texte(31..=480));
    assert!(aufbau.abholen(&mut stelle).await.is_empty());
    let aufgezaehlt = aufbau.server.0.lock().unwrap().aufgezaehlt;
    assert_eq!(aufgezaehlt, 1, "nur beim Einschalten alles aufzählen");
}

/// Die Marke steht schon hinter beiden, erledigt ist nur die jüngere.
#[tokio::test]
async fn eine_liegengebliebene_mail_geht_nicht_unter() {
    let aufbau = Aufbau::imap(1..=3);
    let mut stelle = aufbau.vormerken().await;
    aufbau
        .server
        .aendern(|i| i.mails.extend([("4".into(), 4), ("5".into(), 5)]));
    assert_eq!(aufbau.runde(&mut stelle).await.neue, 2);
    let juengere = stelle.offen[1].clone();
    stelle.erledigt(&juengere);

    assert_eq!(aufbau.runde(&mut stelle).await.neue, 0);
    assert_eq!(aufbau.abholen(&mut stelle).await, texte(4..=4));
}

/// Vorhanden 1..=5, dazu 6 abgeholt und 7 gefunden, aber nicht abgeholt. Dann
/// nummeriert der Server neu, und 8 kommt dazu.
#[tokio::test]
async fn neue_uidvalidity_bringt_nichts_doppelt_und_verliert_nichts() {
    let aufbau = Aufbau::imap(1..=5);
    let mut stelle = aufbau.vormerken().await;
    aufbau.server.aendern(|i| i.mails.push(("6".into(), 6)));
    assert_eq!(aufbau.abholen(&mut stelle).await, texte(6..=6));
    aufbau.server.aendern(|i| i.mails.push(("7".into(), 7)));
    aufbau.runde(&mut stelle).await;
    let sieben = stelle.offen[0].clone();

    aufbau.server.aendern(|i| {
        i.uidvalidity = Some(2);
        // UID 7 ist jetzt eine andere Mail.
        i.mails = (1..=8).map(|n| ((n + 1).to_string(), n)).collect();
    });
    let gelesen = aufbau.kern.eingang_lesen("k1", &stelle, &sieben).await;
    assert_eq!(gelesen.expect("lesen"), Eingangslesung::NeuNummeriert);

    let mut kopie = stelle.clone();
    assert!(aufbau.runde(&mut kopie).await.neu_nummeriert);
    assert_eq!(aufbau.abholen(&mut stelle).await, texte(7..=8));
    assert_eq!(stelle.bestand, Some(2));
    assert!(aufbau.abholen(&mut stelle).await.is_empty());
}

#[tokio::test]
async fn von_zwei_gleichen_mails_ist_die_zweite_neu() {
    let aufbau = Aufbau::imap(1..=1);
    let mut stelle = aufbau.vormerken().await;
    aufbau.server.aendern(|i| {
        i.uidvalidity = Some(2);
        i.mails = vec![("10".into(), 1), ("11".into(), 1)];
    });
    aufbau.runde(&mut stelle).await;
    let offen: Vec<_> = stelle.offen.iter().map(|m| m.kennung.as_str()).collect();
    assert_eq!(offen, ["11"]);
}

/// JMAP: Kennungen ohne Ordnung, und der Server kann keine Änderungen nennen.
#[tokio::test]
async fn kennungen_als_text_und_ohne_abkuerzung() {
    let innen = Innen {
        mails: vec![("zz".into(), 1), ("b".into(), 2)],
        ohne_abkuerzung: true,
        ..Innen::default()
    };
    let aufbau = Aufbau::neu("jmap", innen);
    let mut stelle = aufbau.vormerken().await;
    assert_eq!(stelle.pfad, "m1");
    // Mit altem Datum hineinverschoben: steht vor allen anderen.
    aufbau.server.aendern(|i| {
        i.mails.insert(0, ("mm".into(), 3));
        i.mails.push(("a".into(), 4));
    });
    assert_eq!(aufbau.abholen(&mut stelle).await, texte(3..=4));
    assert!(aufbau.abholen(&mut stelle).await.is_empty());

    // Serverumzug: alle Kennungen neu.
    aufbau.server.aendern(|i| {
        i.mails = (1..=5).map(|n| (format!("neu{n}"), n)).collect();
    });
    assert_eq!(aufbau.abholen(&mut stelle).await, texte(5..=5));
}

/// Ohne Kopfzeilen wäre nach einer neuen Nummerierung alles Alte neu und
/// ginge hinaus.
#[tokio::test]
async fn eine_ablehnung_ist_ein_fehler_und_laesst_die_stelle_stehen() {
    let aufbau = Aufbau::imap(1..=3);
    let mut stelle = aufbau.vormerken().await;
    let vorher = stelle.clone();
    aufbau.server.aendern(|i| {
        i.mails.push(("4".into(), 4));
        i.kopfzeilen_abgelehnt = true;
    });
    assert!(aufbau.kern.eingang_vormerken("k1").await.is_err());
    assert!(aufbau.kern.eingang_neue("k1", &mut stelle).await.is_err());
    assert_eq!(stelle, vorher);

    aufbau.server.aendern(|i| i.kopfzeilen_abgelehnt = false);
    assert_eq!(aufbau.abholen(&mut stelle).await, texte(4..=4));
}

#[tokio::test]
async fn was_weg_ist_bleibt_nicht_offen() {
    let aufbau = Aufbau::imap(1..=1);
    let mut stelle = aufbau.vormerken().await;
    aufbau.server.aendern(|i| i.mails.push(("2".into(), 2)));
    aufbau.runde(&mut stelle).await;
    let mail = stelle.offen[0].clone();
    aufbau.server.aendern(|i| i.mails.truncate(1));
    let gelesen = aufbau.kern.eingang_lesen("k1", &stelle, &mail).await;
    assert_eq!(gelesen.expect("lesen"), Eingangslesung::Weg);
    stelle.weg(&mail);
    assert!(stelle.offen.is_empty() && !stelle.bekannte.contains_key("2"));
}
