use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use mail_proto::{Aenderungen, Flagge, Fundort, Kontobackend, Kopfzeilen, Nachschub, Seite, Stand};

use super::*;
use crate::ereignis::{Ereignis, EreignisHoerer};
use crate::kern::Einrichtung;
use crate::tresor::Tresor;
use crate::{Listenfilter, Sortierung};

struct Ohne;

impl Tresor for Ohne {
    fn lies(&self, _kennung: String) -> Ergebnis<Option<String>> {
        Ok(None)
    }
    fn schreib(&self, _kennung: String, _geheimnis: String) -> Ergebnis<()> {
        Ok(())
    }
    fn loesche(&self, _kennung: String) -> Ergebnis<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Merker(Mutex<Vec<String>>);

impl EreignisHoerer for Merker {
    fn hoere(&self, ereignis: Ereignis) {
        if let Ereignis::NeuePost { nachrichten, .. } = ereignis {
            let betreffe = nachrichten.into_iter().map(|mail| mail.betreff);
            self.0.lock().unwrap().extend(betreffe);
        }
    }
}

/// Ein Ordner mit Nachrichten, aufsteigend nach UID. Rechnet wie der echte
/// Server: erste Seite, Änderungen seit einem Stand, was fehlt.
struct Ordnerserver {
    mails: Mutex<Vec<Kopfzeilen>>,
    uidvalidity: Mutex<u32>,
    /// Wie JMAP: ein `state`, aber weder Anzahl noch UIDVALIDITY.
    ohne_anzahl: bool,
    umzug_scheitert: bool,
    geholt: Mutex<usize>,
    /// Nach wie vielen Mails je Anfrage gefragt wurde (`mit_anhang`).
    /// Mail 7 kennt der Server nicht, jede zehnte hat einen Anhang.
    strukturen: Mutex<Vec<usize>>,
    strukturen_scheitern: Mutex<bool>,
}

impl Ordnerserver {
    fn stand(&self) -> Stand {
        let mails = self.mails.lock().unwrap();
        let uidnext = mails.iter().map(uid).max().unwrap_or(0) + 1;
        if self.ohne_anzahl {
            return Stand {
                zustand: Some(uidnext.to_string()),
                ..Stand::default()
            };
        }
        Stand {
            uidvalidity: Some(*self.uidvalidity.lock().unwrap()),
            uidnext: Some(uidnext),
            anzahl: Some(mails.len() as u32),
            ..Stand::default()
        }
    }

    fn absteigend(&self) -> Vec<Kopfzeilen> {
        let mut mails = self.mails.lock().unwrap().clone();
        mails.sort_by_key(|mail| std::cmp::Reverse(uid(mail)));
        mails
    }
}

fn uid(mail: &Kopfzeilen) -> u32 {
    mail.kennung.parse().unwrap()
}

#[async_trait::async_trait]
impl Kontobackend for Ordnerserver {
    async fn ordner(&self) -> mail_proto::Ergebnis<Vec<mail_proto::Ordner>> {
        Ok(Vec::new())
    }
    async fn kopfzeilen(
        &self,
        _pfad: &str,
        _marke: Option<&str>,
        anzahl: u32,
    ) -> mail_proto::Ergebnis<Seite> {
        let alle = self.absteigend();
        let stand = self.stand();
        Ok(Seite {
            weiter_ab: (alle.len() > anzahl as usize).then(|| "weiter".to_owned()),
            kopfzeilen: alle.into_iter().take(anzahl as usize).collect(),
            uidvalidity: stand.uidvalidity,
            stand: Some(stand),
        })
    }
    async fn aenderungen(
        &self,
        _pfad: &str,
        stand: &Stand,
        bekannte: &[String],
    ) -> mail_proto::Ergebnis<Option<Aenderungen>> {
        let jetzt = self.stand();
        let seit = match &stand.zustand {
            Some(zustand) => zustand.parse().unwrap(),
            None => stand.uidnext.unwrap(),
        };
        let mails = self.absteigend();
        let kopfzeilen: Vec<_> = mails.iter().filter(|m| uid(m) >= seit).cloned().collect();
        if jetzt.uidvalidity != stand.uidvalidity || kopfzeilen.len() > 200 {
            return Ok(None);
        }
        let da: HashSet<&str> = mails.iter().map(|mail| mail.kennung.as_str()).collect();
        Ok(Some(Aenderungen {
            kopfzeilen,
            flaggen: mails
                .iter()
                .filter(|mail| bekannte.contains(&mail.kennung))
                .map(|mail| (mail.kennung.clone(), mail.flaggen.clone()))
                .collect(),
            entfernt: bekannte
                .iter()
                .filter(|kennung| !da.contains(kennung.as_str()))
                .cloned()
                .collect(),
            stand: jetzt,
        }))
    }
    async fn fehlende(
        &self,
        _pfad: &str,
        bekannte: &HashSet<String>,
        nochmal: &HashSet<String>,
        anzahl: u32,
    ) -> mail_proto::Ergebnis<Nachschub> {
        let mails = self.absteigend();
        let (fehlt, vollstaendig) = mail_proto::was_fehlt(
            mails.iter().map(|mail| mail.kennung.clone()),
            bekannte,
            nochmal,
            anzahl,
        );
        *self.geholt.lock().unwrap() += fehlt.len();
        Ok(Nachschub {
            kopfzeilen: mails
                .into_iter()
                .filter(|mail| fehlt.contains(&mail.kennung))
                .collect(),
            vollstaendig,
            uidvalidity: self.stand().uidvalidity,
        })
    }
    async fn mit_anhang(
        &self,
        _: &str,
        kennungen: &[String],
    ) -> mail_proto::Ergebnis<Vec<(String, bool)>> {
        self.strukturen.lock().unwrap().push(kennungen.len());
        if *self.strukturen_scheitern.lock().unwrap() {
            return Err(mail_proto::Protokollfehler::Unerwartet("Test".into()));
        }
        let bekannt = kennungen.iter().filter(|uid| *uid != "7");
        Ok(bekannt
            .map(|uid| (uid.clone(), uid.ends_with('0')))
            .collect())
    }
    async fn rohfassung(&self, _: &str, _: &str) -> mail_proto::Ergebnis<Vec<u8>> {
        Err(mail_proto::Protokollfehler::NochNichtGebaut("Test"))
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
    async fn verschieben(&self, _: &str, kennung: &str, _: &str) -> mail_proto::Ergebnis<()> {
        if self.umzug_scheitert {
            return Err(mail_proto::Protokollfehler::NichtErreichbar("Test".into()));
        }
        self.mails.lock().unwrap().retain(|m| m.kennung != kennung);
        Ok(())
    }
    async fn anhaengen(&self, _: &str, _: &[u8], _: i64, _: &[Flagge]) -> mail_proto::Ergebnis<()> {
        Ok(())
    }
    async fn nach_message_id(
        &self,
        _: &str,
        _: &str,
    ) -> mail_proto::Ergebnis<mail_proto::Fundlage> {
        Ok(mail_proto::Fundlage::NichtDa)
    }
    async fn endgueltig_loeschen(&self, _: &str, _: &Fundort) -> mail_proto::Ergebnis<bool> {
        Ok(true)
    }
    async fn entwuerfe_ordner_anlegen(&self) -> mail_proto::Ergebnis<String> {
        Err(mail_proto::Protokollfehler::NochNichtGebaut("Test"))
    }
    async fn senden(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Ergebnis<()> {
        Ok(())
    }
}

const TAG_MS: i64 = 24 * 60 * 60 * 1000;
const EINGANG: &str = "k1/INBOX";

/// Mail Nummer `n` ist `n` Tage nach dem Anfang gekommen und gelesen.
fn mail(n: u32) -> Kopfzeilen {
    Kopfzeilen {
        kennung: n.to_string(),
        message_id: Some(format!("<m{n}@x>")),
        in_reply_to: None,
        references: Vec::new(),
        betreff: format!("Mail {n}"),
        von_name: None,
        von: "eva@x.de".into(),
        an: Vec::new(),
        kopie: Vec::new(),
        gesendet_am: i64::from(n) * TAG_MS,
        groesse: 1,
        flaggen: vec![Flagge::Gelesen],
    }
}

struct Aufbau {
    kern: Arc<Kern>,
    server: Arc<Ordnerserver>,
    merker: Arc<Merker>,
    _ordner: tempfile::TempDir,
}

impl Aufbau {
    fn neu(mails: Vec<Kopfzeilen>) -> Self {
        Self::mit(mails, |_| {})
    }

    fn mit(mails: Vec<Kopfzeilen>, anpassen: impl FnOnce(&mut Ordnerserver)) -> Self {
        let ordner = tempfile::tempdir().expect("Verzeichnis");
        let merker = Arc::new(Merker::default());
        let kern = Kern::neu(
            Einrichtung {
                datenverzeichnis: ordner.path().to_string_lossy().into_owned(),
            },
            Arc::new(Ohne),
            merker.clone(),
        )
        .expect("Kern");
        kern.speicher()
            .expect("Speicher")
            .konto_schreiben(&mail_store::KontoZeile {
                id: "k1".into(),
                beschriftung: "Ich".into(),
                adresse: "ich@x.de".into(),
                protokoll: "imap".into(),
                zugang_json: None,
                tresor_kennung: None,
                zuletzt_geprueft_am: None,
                gesundheit: None,
                absendername: None,
            })
            .expect("Konto");
        let mut server = Ordnerserver {
            mails: Mutex::new(mails),
            uidvalidity: Mutex::new(1),
            ohne_anzahl: false,
            umzug_scheitert: false,
            geholt: Mutex::new(0),
            strukturen: Mutex::default(),
            strukturen_scheitern: Mutex::default(),
        };
        anpassen(&mut server);
        let server = Arc::new(server);
        kern.gemerkte_backends()
            .expect("Verbindungen")
            .insert("k1".into(), server.clone());
        Self {
            kern,
            server,
            merker,
            _ordner: ordner,
        }
    }

    async fn abgleichen(&self) {
        self.kern
            .abgleichen(EINGANG.into())
            .await
            .expect("Abgleich");
    }

    async fn nachholen(&self) -> Nachgeholt {
        self.kern
            .aeltere_nachholen(EINGANG.into())
            .await
            .expect("Nachholen")
    }

    /// Holt nach, bis nichts mehr kommt, und zählt die Aufrufe.
    async fn bis_zum_ende(&self) -> Vec<u32> {
        let mut geholt = Vec::new();
        loop {
            let schub = self.nachholen().await;
            geholt.push(schub.neue);
            assert!(geholt.len() < 50, "hört nicht auf: {geholt:?}");
            if !schub.weitere_beim_server {
                return geholt;
            }
        }
    }

    /// Die UIDs auf dem Gerät, aufsteigend.
    fn hier(&self) -> Vec<u32> {
        let speicher = self.kern.speicher().expect("Speicher");
        let mut uids: Vec<u32> = speicher
            .server_kennungen(EINGANG)
            .expect("Kennungen")
            .iter()
            .map(|kennung| kennung.parse().unwrap())
            .collect();
        uids.sort_unstable();
        uids
    }

    async fn liste(&self) -> crate::ThreadSeite {
        self.kern
            .gespraechsliste(EINGANG.into(), Listenfilter::Alle, None, 5_000, None)
            .await
            .expect("Liste")
    }

    fn sql(&self, befehl: &str) {
        self.kern
            .speicher()
            .expect("Speicher")
            .verbindung()
            .execute_batch(befehl)
            .expect("SQL");
    }
}

fn viele(bereich: std::ops::RangeInclusive<u32>) -> Vec<Kopfzeilen> {
    bereich.map(mail).collect()
}

#[tokio::test]
async fn bis_zur_aeltesten_lueckenlos_und_ohne_doppelte() {
    let aufbau = Aufbau::neu(viele(1..=650));
    aufbau.abgleichen().await;
    assert_eq!(aufbau.hier(), (451..=650).collect::<Vec<_>>());
    assert!(aufbau.liste().await.aeltere_beim_server);

    assert_eq!(aufbau.nachholen().await.neue, 200);
    // Immer die nächstälteren, nicht irgendwelche.
    assert_eq!(aufbau.hier(), (251..=650).collect::<Vec<_>>());
    assert_eq!(aufbau.bis_zum_ende().await, [200, 50]);

    assert_eq!(aufbau.hier(), (1..=650).collect::<Vec<_>>());
    let liste = aufbau.liste().await;
    assert_eq!(liste.zeilen.len(), 650);
    assert_eq!(liste.zeilen.last().unwrap().betreff, "Mail 1");
    assert!(!liste.aeltere_beim_server);
    assert_eq!(*aufbau.server.geholt.lock().unwrap(), 450);
}

/// JMAP nennt keine Anzahl. Ohne Merker stünde der Hinweis dort für immer.
#[tokio::test]
async fn ohne_anzahl_vom_server_endet_der_hinweis_trotzdem() {
    let aufbau = Aufbau::mit(viele(1..=350), |server| server.ohne_anzahl = true);
    aufbau.abgleichen().await;
    assert!(aufbau.liste().await.aeltere_beim_server);
    assert_eq!(aufbau.bis_zum_ende().await, [150]);
    aufbau.abgleichen().await;
    assert!(!aufbau.liste().await.aeltere_beim_server);

    // Genau 200: Die erste Seite war schon alles.
    let voll = Aufbau::mit(viele(1..=200), |server| server.ohne_anzahl = true);
    voll.abgleichen().await;
    assert!(!voll.liste().await.aeltere_beim_server);
}

/// Die Serversuche legt einzelne alte Mails ab, und nach langer Abwesenheit
/// holt der volle Abgleich nur die neuesten 200. Beides hinterlässt Lücken.
#[tokio::test]
async fn luecken_werden_geschlossen() {
    let aufbau = Aufbau::neu(viele(1..=300));
    aufbau.abgleichen().await;
    abgleich::einordnen(
        &mut aufbau.kern.speicher().expect("Speicher"),
        "k1",
        EINGANG,
        vec![mail(36)],
        0,
    )
    .expect("Fund");
    assert_eq!(aufbau.bis_zum_ende().await, [99]);
    assert_eq!(aufbau.hier(), (1..=300).collect::<Vec<_>>());

    aufbau.server.mails.lock().unwrap().extend(viele(301..=750));
    aufbau.abgleichen().await;
    assert_eq!(aufbau.hier().len(), 500);
    assert!(
        aufbau.liste().await.aeltere_beim_server,
        "die Lücke bleibt verschwiegen"
    );
    assert_eq!(aufbau.bis_zum_ende().await, [200, 50]);
    assert_eq!(aufbau.hier(), (1..=750).collect::<Vec<_>>());
}

/// Nach dem Nachholen laufen alte Mails im gewöhnlichen Abgleich mit.
#[tokio::test]
async fn flaggen_und_loeschungen_alter_mails_kommen_an() {
    let aufbau = Aufbau::neu(viele(1..=450));
    aufbau.abgleichen().await;
    aufbau.bis_zum_ende().await;
    {
        let mut mails = aufbau.server.mails.lock().unwrap();
        mails[4].flaggen = vec![Flagge::Markiert];
        mails.remove(9);
    }
    aufbau.abgleichen().await;
    let zeilen = aufbau.liste().await.zeilen;
    let alte = zeilen.iter().find(|z| z.betreff == "Mail 5").unwrap();
    assert!(alte.markiert && alte.ungelesen);
    assert!(!zeilen.iter().any(|z| z.betreff == "Mail 10"));
    // Und die gelöschte kommt nicht zurück.
    assert_eq!(aufbau.nachholen().await.neue, 0);
    assert_eq!(aufbau.hier().len(), 449);
}

/// Die Antwort ist da, ihre Ausgangsmail kommt erst mit dem Nachholen.
fn gespraech_ueber_die_grenze() -> Vec<Kopfzeilen> {
    let mut mails = viele(1..=300);
    mails[279].betreff = "Re: Dachziegel".into();
    mails[279].references = vec!["<m50@x>".into()];
    mails[49].betreff = "Dachziegel".into();
    mails
}

#[tokio::test]
async fn die_ausgangsmail_findet_zu_ihrer_antwort() {
    let aufbau = Aufbau::neu(gespraech_ueber_die_grenze());
    aufbau.abgleichen().await;
    let vorher = aufbau.liste().await.zeilen;
    let antwort = vorher
        .iter()
        .find(|z| z.betreff == "Re: Dachziegel")
        .unwrap();
    assert_eq!(antwort.anzahl, 1);

    aufbau.bis_zum_ende().await;
    let zeilen = aufbau.liste().await.zeilen;
    assert_eq!(zeilen.len(), 299, "das Gespräch steht zweimal da");
    // Unter demselben Schlüssel: Es kann gerade offen sein.
    let nachher = zeilen
        .iter()
        .find(|z| z.thread_id == antwort.thread_id)
        .unwrap();
    assert_eq!(nachher.anzahl, 2);
}

/// Ein Gerät, das schon vor dieser Fassung abgeglichen hat, kennt die Bezüge
/// seiner Mails nicht. Ein Aufruf bringt trotzdem gleich etwas Älteres.
#[tokio::test]
async fn ein_bestehendes_geraet_traegt_die_bezuege_nach() {
    let aufbau = Aufbau::neu(gespraech_ueber_die_grenze());
    aufbau.abgleichen().await;
    aufbau.sql(
        "DELETE FROM bezuege; UPDATE nachrichten SET bezuege_bekannt = 0;
         UPDATE ordner SET vollstaendig = NULL;",
    );
    assert_eq!(aufbau.bis_zum_ende().await, [100]);
    assert_eq!(aufbau.liste().await.zeilen.len(), 299);
    // Einmal nachgetragen, nie wieder geholt.
    let geholt = *aufbau.server.geholt.lock().unwrap();
    assert_eq!(geholt, 300);
    aufbau.nachholen().await;
    assert_eq!(*aufbau.server.geholt.lock().unwrap(), geholt);
}

/// „Re: Angebot" von vor zwei Jahren gehört nicht zum „Angebot" von gestern.
#[tokio::test]
async fn ein_alter_betreff_haengt_sich_nicht_an_ein_neues_gespraech() {
    let heute = (jetzt_ms() / TAG_MS) as u32;
    let mut mails = viele(heute - 700..=heute - 400);
    mails[0].betreff = "Re: Angebot".into();
    let mut neu = mail(heute);
    neu.betreff = "Angebot".into();
    mails.push(neu);
    let aufbau = Aufbau::neu(mails);
    aufbau.abgleichen().await;
    aufbau.bis_zum_ende().await;
    let zeilen = aufbau.liste().await.zeilen;
    assert_eq!(zeilen.len(), 302);
    assert!(zeilen.iter().all(|zeile| zeile.anzahl == 1));
}

#[tokio::test]
async fn weggeraeumtes_kommt_nicht_zurueck() {
    let aufbau = Aufbau::mit(viele(1..=250), |server| server.umzug_scheitert = true);
    aufbau.abgleichen().await;
    let auftrag = mail_sync::AusstehendeOperation::Verschieben {
        nachricht_id: format!("{EINGANG}/200"),
        nach_ordner_id: "k1/Archive".into(),
    };
    {
        let speicher = aufbau.kern.speicher().expect("Speicher");
        speicher
            .auftrag_anlegen(
                "k1",
                "verschieben",
                &serde_json::to_string(&auftrag).unwrap(),
            )
            .expect("Auftrag");
        speicher
            .nachricht_vergessen(&format!("{EINGANG}/200"))
            .expect("weg");
    }
    assert_eq!(aufbau.nachholen().await.neue, 50);
    let hier = aufbau.hier();
    assert_eq!(hier.len(), 249);
    assert!(!hier.contains(&200));
}

/// Was seit dem letzten Abgleich ankam, gehört dem Abgleich: Holte es das
/// Nachholen, wäre es danach bekannt und klingelte nie.
#[tokio::test]
async fn neue_post_bleibt_dem_abgleich() {
    let aufbau = Aufbau::neu(viele(1..=250));
    aufbau.abgleichen().await;
    let mut neu = mail(251);
    neu.flaggen.clear();
    aufbau.server.mails.lock().unwrap().push(neu);

    assert_eq!(aufbau.nachholen().await.neue, 50);
    assert!(!aufbau.hier().contains(&251));
    assert!(aufbau.merker.0.lock().unwrap().is_empty());
    aufbau.abgleichen().await;
    assert_eq!(*aufbau.merker.0.lock().unwrap(), ["Mail 251"]);
}

/// Ungelesene alte Mails sind keine neue Post.
#[tokio::test]
async fn nachgeholtes_klingelt_nicht() {
    let mut mails = viele(1..=250);
    mails.iter_mut().for_each(|mail| mail.flaggen.clear());
    let aufbau = Aufbau::neu(mails);
    aufbau.abgleichen().await;
    aufbau.bis_zum_ende().await;
    aufbau.abgleichen().await;
    assert!(aufbau.merker.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn neue_uidvalidity_verwirft_den_alten_bestand() {
    let aufbau = Aufbau::neu(viele(1..=450));
    aufbau.abgleichen().await;
    aufbau.nachholen().await;
    // Dieselben UIDs, andere Mails.
    *aufbau.server.uidvalidity.lock().unwrap() = 2;
    for mail in aufbau.server.mails.lock().unwrap().iter_mut() {
        mail.betreff = format!("Anders {}", mail.kennung);
    }
    aufbau.nachholen().await;
    assert_eq!(aufbau.hier(), (251..=450).collect::<Vec<_>>());
    aufbau.bis_zum_ende().await;
    let zeilen = aufbau.liste().await.zeilen;
    assert_eq!(zeilen.len(), 450);
    assert!(zeilen.iter().all(|z| z.betreff.starts_with("Anders")));
}

#[tokio::test]
async fn ein_nie_abgeglichener_ordner_wird_erst_abgeglichen() {
    let aufbau = Aufbau::neu(viele(1..=250));
    let schub = aufbau.nachholen().await;
    assert_eq!(
        schub,
        Nachgeholt {
            neue: 200,
            weitere_beim_server: true
        }
    );
}

#[tokio::test]
async fn aelteste_zuerst_beginnt_nach_dem_nachholen_bei_der_aeltesten() {
    let aufbau = Aufbau::neu(viele(1..=250));
    aufbau.abgleichen().await;
    aufbau
        .kern
        .sortierung_setzen(EINGANG.into(), Sortierung::AeltesteZuerst)
        .await
        .expect("merken");
    assert_eq!(aufbau.liste().await.zeilen[0].betreff, "Mail 51");
    aufbau.bis_zum_ende().await;
    assert_eq!(aufbau.liste().await.zeilen[0].betreff, "Mail 1");
}

/// Die Büroklammer (#11665): Was nachgeholt wird, hat sie sofort; der
/// Altbestand bekommt sie einmal, in Schüben, und keiner hält den Rest auf.
#[tokio::test]
async fn jede_mail_wird_einmal_nach_ihrem_anhang_gefragt() {
    let aufbau = Aufbau::neu((1..=450).map(mail).collect());
    let gefragt = || std::mem::take(&mut *aufbau.server.strukturen.lock().unwrap());
    let mit_anhang = || {
        let speicher = aufbau.kern.speicher().expect("Speicher");
        let zahl = "SELECT count(*) FROM nachrichten WHERE hat_anhang = 1";
        let zahl: u32 = speicher
            .verbindung()
            .query_row(zahl, [], |zeile| zeile.get(0))
            .expect("Zahl");
        zahl
    };
    aufbau.abgleichen().await;
    assert_eq!((gefragt(), mit_anhang()), (vec![200], 20));
    aufbau.bis_zum_ende().await;
    assert_eq!((gefragt(), mit_anhang()), (vec![200, 50], 45));

    // Mail 7 bleibt offen und wird wieder gefragt, die anderen nicht.
    aufbau.abgleichen().await;
    assert_eq!(gefragt(), [1]);

    // Nach der Wanderung ist alles offen. Scheitert die Frage, gelingt der
    // Abgleich trotzdem.
    aufbau
        .kern
        .speicher()
        .expect("Speicher")
        .verbindung()
        .execute(
            "UPDATE nachrichten SET hat_anhang = 0, anhang_bekannt = 0",
            [],
        )
        .expect("offen");
    *aufbau.server.strukturen_scheitern.lock().unwrap() = true;
    aufbau.abgleichen().await;
    assert_eq!((gefragt(), mit_anhang()), (vec![200], 0));
    *aufbau.server.strukturen_scheitern.lock().unwrap() = false;
    aufbau.abgleichen().await;
    assert_eq!((gefragt(), mit_anhang()), (vec![200, 200, 50], 45));
}
