//! Der ganze Dienst gegen ein gespieltes nanohive und einen gespielten
//! Mailserver. Ein Absturz ist hier ein Ende ohne Vorwarnung: Die Laufzeit des
//! Dienstes verschwindet, Datenbank, Mailserver und nanohive bleiben.

mod hilfe;

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hilfe::attrappe::{Attrappe, MAX_TEXT, Stoerung};
use hilfe::testpostfach::{ADRESSE, KONTO, MARKE, Testpostfach};
use mail_abholer::eingang::Eingangsstelle;
use mail_abholer::entwurf::Antwortablage;
use mail_abholer::postfach::Postfach as _;
use rustymail_kanal::ablage::{Ablage, Uebernahme, jetzt_ms, kontoname};
use rustymail_kanal::dienst::{Dienst, RUNDE_FRIST};
use rustymail_kanal::nanohive::Nanohive;
use rustymail_kanal::postfach::{Postfach, Postfachfehler};
use serde_json::json;

/// Was der Dienst ins Protokoll schreibt.
#[derive(Clone, Default)]
struct Protokoll(Arc<Mutex<Vec<u8>>>);

impl Protokoll {
    fn zeilen(&self, stufe: &str, was: &str) -> Vec<String> {
        String::from_utf8(self.0.lock().unwrap().clone())
            .unwrap()
            .lines()
            .filter(|zeile| zeile.trim_start().starts_with(stufe) && zeile.contains(was))
            .map(str::to_owned)
            .collect()
    }
}

impl Write for Protokoll {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Laufend(Option<tokio::runtime::Runtime>);

impl Laufend {
    fn abstuerzen(mut self) {
        self.beenden();
    }

    fn beenden(&mut self) {
        if let Some(laufzeit) = self.0.take() {
            // Blockiert kurz; die Attrappe läuft auf anderen Fäden weiter.
            std::thread::spawn(move || laufzeit.shutdown_timeout(Duration::from_secs(2)))
                .join()
                .unwrap();
        }
    }
}

impl Drop for Laufend {
    fn drop(&mut self) {
        self.beenden();
    }
}

struct Aufbau {
    ort: tempfile::TempDir,
    postfach: Arc<Testpostfach>,
    ablage: Ablage,
    konto: String,
    protokoll: Protokoll,
    frist: Duration,
}

impl Aufbau {
    /// Ein eingeschaltetes Konto mit leerem Eingang.
    fn neu() -> Self {
        let aufbau = Self::aus();
        aufbau
            .ablage
            .einschalten(KONTO, Some(MARKE), None, &Eingangsstelle::default())
            .unwrap();
        aufbau
    }

    fn aus() -> Self {
        let ort = tempfile::tempdir().unwrap();
        let ablage = Ablage::oeffnen(&ort.path().join("kanal.sqlite3")).unwrap();
        ablage.konto_aufnehmen(KONTO, ADRESSE).unwrap();
        Self {
            ort,
            postfach: Arc::new(Testpostfach::neu()),
            ablage,
            konto: kontoname(ADRESSE),
            protokoll: Protokoll::default(),
            frist: RUNDE_FRIST,
        }
    }

    fn socket(&self) -> PathBuf {
        self.ort.path().join("nanohive.sock")
    }

    async fn attrappe(&self) -> Attrappe {
        Attrappe::neu(&self.socket()).await
    }

    /// Wie ein neuer Prozess: eigene Laufzeit, eigene Verbindung zur Datenbank.
    fn starten(&self) -> Laufend {
        let protokoll = self.protokoll.clone();
        let schreiber: Arc<dyn tracing::Subscriber + Send + Sync> = Arc::new(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(move || protokoll.clone())
                .finish(),
        );
        let laufzeit = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            // Je Faden, nicht für den ganzen Prozess: Die Tests laufen
            // nebeneinander.
            .on_thread_start(move || {
                std::mem::forget(tracing::subscriber::set_default(schreiber.clone()));
            })
            .build()
            .unwrap();
        let ablage = Ablage::oeffnen(&self.ort.path().join("kanal.sqlite3")).unwrap();
        let dienst = Dienst {
            ablage: Arc::new(ablage),
            postfach: self.postfach.clone() as Arc<dyn Postfach>,
            nanohive: Arc::new(Nanohive::neu(&self.socket()).unwrap()),
            takt: Duration::from_millis(30),
            frist: self.frist,
        };
        laufzeit.spawn(dienst.laufen());
        Laufend(Some(laufzeit))
    }

    /// Wartet, bis die Zusage von nanohive beim Dienst angekommen ist. Die
    /// Attrappe kennt die Mail schon vorher.
    async fn abgehakt(&self, id: &str) {
        bis("die Zusage", || {
            self.ablage.ist_uebergeben(KONTO, id).unwrap()
        })
        .await;
    }

    /// Reicht eine Mail durch und gibt eine Antwort darauf frei.
    async fn freigabe(&self, nanohive: &Attrappe, aktion: &str) {
        let id = self.postfach.mail("Frage", "Wann?");
        bis("die Mail", || nanohive.betreffe() == ["Frage"]).await;
        nanohive.freigeben(
            aktion,
            "draft",
            &self.konto,
            &id,
            json!({ "text": "Morgen." }),
        );
    }
}

async fn bis(was: &str, bedingung: impl Fn() -> bool) {
    let ende = Instant::now() + Duration::from_secs(20);
    while !bedingung() {
        assert!(Instant::now() < ende, "{was} kam nicht");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Lange genug, dass mehrere Runden vergehen.
async fn runden() {
    tokio::time::sleep(Duration::from_millis(400)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn jede_mail_kommt_einmal_und_in_reihenfolge() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    let erste = aufbau.postfach.mail("1", &"lang ".repeat(MAX_TEXT));
    aufbau.postfach.mail("2", "kurz");
    let dienst = aufbau.starten();
    bis("zwei Mails", || nanohive.betreffe().len() == 2).await;
    let dritte = aufbau.postfach.mail("3", "kurz");
    bis("die dritte", || nanohive.betreffe() == ["1", "2", "3"]).await;
    // Stirbt der Dienst vor der Zusage, kommt sie zu Recht noch einmal.
    aufbau.abgehakt(&dritte).await;
    dienst.abstuerzen();
    aufbau.postfach.mail("4", "in der Pause");
    let _dienst = aufbau.starten();
    bis("die vierte", || nanohive.betreffe() == ["1", "2", "3", "4"]).await;
    runden().await;

    assert_eq!(nanohive.uebergaben().len(), 4, "keine ging zweimal hin");
    let zustand = nanohive.zustand();
    let (konto, id, mail) = &zustand.mails[0];
    assert_eq!((konto, id), (&aufbau.konto, &erste));
    assert_eq!(mail["truncated"], true);
    assert_eq!(mail["category"], "unsure");
    assert_eq!(mail["conversation"], erste);
    assert_eq!(zustand.konten[&aufbau.konto], "ok");
}

/// Der Weg vom Konto bis zum Gespräch: Nur wer bewiesen ist, kommt in seines
/// zurück. Der Bestand ohne Schreiber reicht weiter, was ankommt.
#[tokio::test(flavor = "multi_thread")]
async fn nur_mit_schreiber_kehrt_ein_absender_in_sein_gespraech_zurueck() {
    let echt = include_str!("../../../crates/mail-beweis/proben/echt-shop.eml");
    let kopf = echt.trim_end();
    let folge = kopf.replace("Message-ID: <echt-shop@", "Message-ID: <folge@");
    assert_ne!(folge, kopf);
    let folge = format!("{folge}\r\nIn-Reply-To: <echt-shop@evil.example>\r\n\r\nx");
    for mit_schreiber in [false, true] {
        let aufbau = Aufbau::neu();
        if mit_schreiber {
            aufbau
                .ablage
                .zeuge_setzen(KONTO, ("mx.example.org", "stalwart"))
                .unwrap();
        } else {
            // So steht es nach der Wanderung in einem Bestand, der schon
            // einen Empfangsserver nannte.
            rusqlite::Connection::open(aufbau.ort.path().join("kanal.sqlite3"))
                .unwrap()
                .execute("UPDATE konten SET empfangsserver = 'mx.example.org'", [])
                .unwrap();
        }
        let nanohive = aufbau.attrappe().await;
        let erste = aufbau.postfach.roh(echt.into());
        let zweite = aufbau.postfach.roh(folge.clone().into());
        let _dienst = aufbau.starten();
        bis("beide Mails", || nanohive.betreffe().len() == 2).await;
        let zustand = nanohive.zustand();
        let gespraeche: Vec<_> = zustand.mails.iter().map(|m| &m.2["conversation"]).collect();
        let erwartet = if mit_schreiber { &erste } else { &zweite };
        assert_eq!(
            gespraeche,
            [&json!(erste), &json!(erwartet)],
            "{mit_schreiber}"
        );
    }
}

/// Bug #1949: Ohne Zeile je Mail sah ein gesunder Dienst aus wie ein hängender.
#[tokio::test(flavor = "multi_thread")]
async fn nach_einer_pause_kommt_auch_die_zweite_und_beide_stehen_im_protokoll() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    let _dienst = aufbau.starten();
    let erste = aufbau.postfach.mail("Geheim-1", "x");
    bis("die erste", || nanohive.betreffe() == ["Geheim-1"]).await;
    runden().await;
    let zweite = aufbau.postfach.mail("Geheim-2", "x");
    bis("die zweite", || {
        nanohive.betreffe() == ["Geheim-1", "Geheim-2"]
    })
    .await;
    runden().await;

    let zeilen = aufbau.protokoll.zeilen("INFO", "an nanohive übergeben");
    assert_eq!(zeilen.len(), 2, "{zeilen:?}");
    assert!(zeilen[0].contains(&erste), "{zeilen:?}");
    assert!(zeilen[1].contains(&zweite), "{zeilen:?}");
    let inhalt = aufbau.protokoll.zeilen("", "Geheim");
    assert!(inhalt.is_empty(), "nichts aus der Mail: {inhalt:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn eine_haengende_runde_steht_im_protokoll_und_beginnt_neu() {
    let mut aufbau = Aufbau::neu();
    aufbau.frist = Duration::from_millis(300);
    let nanohive = aufbau.attrappe().await;
    aufbau.postfach.zustand().verstummt = true;
    aufbau.postfach.mail("1", "x");
    let _dienst = aufbau.starten();
    bis("die Mail", || nanohive.betreffe() == ["1"]).await;
    runden().await;
    let zeilen = aufbau.protokoll.zeilen("WARN", "hängt");
    assert_eq!(zeilen.len(), 1, "{zeilen:?}");
    assert!(zeilen[0].contains("eine Mail lesen"), "{zeilen:?}");
    assert_eq!(nanohive.uebergaben().len(), 1);
}

/// nanohive nimmt an und antwortet nicht. Nach der Frist kommt dieselbe Mail
/// noch einmal, und sie geht nicht beiseite.
#[tokio::test(flavor = "multi_thread")]
async fn verstummt_nanohive_haengt_die_runde_und_die_mail_bleibt_offen() {
    let mut aufbau = Aufbau::neu();
    aufbau.frist = Duration::from_millis(300);
    let nanohive = aufbau.attrappe().await;
    nanohive.stoeren(Stoerung::Haengt);
    let id = aufbau.postfach.mail("1", "x");
    let _dienst = aufbau.starten();
    bis("die Zusage", || {
        aufbau.ablage.ist_uebergeben(KONTO, &id).unwrap()
    })
    .await;
    let zeilen = aufbau.protokoll.zeilen("WARN", "hängt");
    assert_eq!(zeilen.len(), 1, "{zeilen:?}");
    assert!(zeilen[0].contains("an nanohive übergeben"), "{zeilen:?}");
    assert!(aufbau.ablage.beiseite(KONTO).unwrap().is_empty());
    assert_eq!(nanohive.betreffe(), ["1"]);
}

/// Eine verlangte Pause ist kein Hängen, auch wenn sie länger ist als die
/// Frist.
#[tokio::test(flavor = "multi_thread")]
async fn eine_verlangte_pause_haelt_er_trotz_frist_ein() {
    let mut aufbau = Aufbau::neu();
    aufbau.frist = Duration::from_millis(300);
    let nanohive = aufbau.attrappe().await;
    nanohive.stoeren(Stoerung::Status(503, Some(2)));
    aufbau.postfach.mail("1", "x");
    let _dienst = aufbau.starten();
    bis("die Mail", || nanohive.betreffe() == ["1"]).await;
    let uebergaben = nanohive.uebergaben();
    let pause = uebergaben[1].wann - uebergaben[0].wann;
    assert!(pause >= Duration::from_millis(1900), "{pause:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn ohne_antwort_kommt_dieselbe_mail_noch_einmal() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    nanohive.stoeren(Stoerung::AbbruchVorher);
    nanohive.stoeren(Stoerung::AbbruchNachher);
    let id = aufbau.postfach.mail("1", "x");
    let _dienst = aufbau.starten();
    bis("die Zusage", || {
        aufbau.ablage.ist_uebergeben(KONTO, &id).unwrap()
    })
    .await;

    let uebergaben = nanohive.uebergaben();
    let stati: Vec<_> = uebergaben.iter().map(|anfrage| anfrage.status).collect();
    assert_eq!(stati, [None, None, Some(200)]);
    for paar in uebergaben.windows(2) {
        assert_eq!(
            (&paar[0].ziel, &paar[0].koerper),
            (&paar[1].ziel, &paar[1].koerper)
        );
        let pause = paar[1].wann - paar[0].wann;
        assert!(pause >= Duration::from_millis(900), "{pause:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stirbt_der_dienst_vor_der_zusage_kommt_die_mail_wieder() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    nanohive.stoeren(Stoerung::Haengt);
    let id = aufbau.postfach.mail("1", "x");
    let dienst = aufbau.starten();
    bis("der Versuch", || !nanohive.uebergaben().is_empty()).await;
    dienst.abstuerzen();
    assert!(!aufbau.ablage.ist_uebergeben(KONTO, &id).unwrap());
    let _dienst = aufbau.starten();
    bis("die Zusage", || {
        aufbau.ablage.ist_uebergeben(KONTO, &id).unwrap()
    })
    .await;
    assert_eq!(nanohive.betreffe(), ["1"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn bei_503_wartet_er_so_lange_wie_verlangt() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    nanohive.stoeren(Stoerung::Status(503, Some(2)));
    aufbau.postfach.mail("1", "x");
    aufbau.postfach.mail("2", "x");
    let _dienst = aufbau.starten();
    bis("beide", || nanohive.betreffe() == ["1", "2"]).await;
    let uebergaben = nanohive.uebergaben();
    assert_eq!(uebergaben[0].ziel, uebergaben[1].ziel);
    assert_eq!(uebergaben[0].koerper, uebergaben[1].koerper);
    let pause = uebergaben[1].wann - uebergaben[0].wann;
    assert!(pause >= Duration::from_millis(1900), "{pause:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn zu_gross_heisst_gekuerzt_und_dann_beiseite() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    nanohive.stoeren(Stoerung::Status(413, None));
    let gekuerzte = aufbau.postfach.mail("1", "x");
    let dienst = aufbau.starten();
    bis("gekürzt", || nanohive.betreffe() == ["1"]).await;
    let uebergaben = nanohive.uebergaben();
    assert_eq!(uebergaben[0].ziel, uebergaben[1].ziel);
    assert_eq!(uebergaben[1].koerper["truncated"], true);
    aufbau.abgehakt(&gekuerzte).await;
    dienst.abstuerzen();

    nanohive.stoeren(Stoerung::Status(413, None));
    nanohive.stoeren(Stoerung::Status(413, None));
    let zweite = aufbau.postfach.mail("2", "x");
    aufbau.postfach.mail("3", "x");
    let _dienst = aufbau.starten();
    bis("die dritte", || nanohive.betreffe() == ["1", "3"]).await;
    let beiseite = aufbau.ablage.beiseite(KONTO).unwrap();
    assert_eq!(beiseite.len(), 1);
    assert_eq!(beiseite[0].id.as_ref(), Some(&zweite));
}

#[tokio::test(flavor = "multi_thread")]
async fn eine_abgelehnte_mail_haelt_die_naechste_nicht_auf() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    nanohive.stoeren(Stoerung::Status(422, None));
    let abgelehnte = aufbau.postfach.mail("1", "x");
    let zweite = aufbau.postfach.mail("2", "x");
    let dienst = aufbau.starten();
    bis("die zweite", || nanohive.betreffe() == ["2"]).await;
    aufbau.abgehakt(&zweite).await;
    dienst.abstuerzen();
    let _dienst = aufbau.starten();
    runden().await;
    assert_eq!(nanohive.uebergaben().len(), 2, "sie kommt nicht wieder");
    let beiseite = aufbau.ablage.beiseite(KONTO).unwrap();
    assert_eq!(beiseite[0].id, Some(abgelehnte));
    assert_eq!(beiseite[0].betreff.as_deref(), Some("1"));
    assert!(beiseite[0].grund.contains("passt nicht"), "{beiseite:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn was_der_server_nicht_herausgibt_kommt_beiseite() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    aufbau.postfach.mail("1", "x");
    aufbau.postfach.mail("2", "x");
    aufbau.postfach.zustand().unlesbar = Some(0);
    let _dienst = aufbau.starten();
    bis("die zweite", || nanohive.betreffe() == ["2"]).await;
    bis("beiseite", || {
        aufbau.ablage.beiseite(KONTO).unwrap().len() == 1
    })
    .await;
    // Eine riesige wird gar nicht erst geholt.
    aufbau.postfach.zustand().angebliche_groesse = Some(65 * 1024 * 1024);
    let gelesen = aufbau.postfach.zustand().gelesen;
    aufbau.postfach.mail("3", "x");
    bis("beiseite", || {
        aufbau.ablage.beiseite(KONTO).unwrap().len() == 2
    })
    .await;
    assert_eq!(aufbau.postfach.zustand().gelesen, gelesen);
    assert_eq!(aufbau.ablage.offen(KONTO).unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn ist_nanohive_nicht_da_wartet_die_mail() {
    let aufbau = Aufbau::neu();
    aufbau.postfach.mail("1", "x");
    let _dienst = aufbau.starten();
    runden().await;
    let nanohive = aufbau.attrappe().await;
    bis("die Mail", || nanohive.betreffe() == ["1"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ein_ausgeschaltetes_konto_zeigt_nur_seinen_zustand() {
    let aufbau = Aufbau::aus();
    let nanohive = aufbau.attrappe().await;
    aufbau.postfach.mail("1", "geht niemanden etwas an");
    let _dienst = aufbau.starten();
    bis("der Zustand", || {
        nanohive
            .zustand()
            .konten
            .get(&aufbau.konto)
            .map(String::as_str)
            == Some("ok")
    })
    .await;
    runden().await;
    assert!(nanohive.uebergaben().is_empty());
    assert_eq!(aufbau.postfach.zustand().gelesen, 0);
    let gemeldet = nanohive
        .zustand()
        .anfragen
        .iter()
        .find(|anfrage| anfrage.ziel.contains("/accounts/"))
        .unwrap()
        .koerper
        .clone();
    assert_eq!(gemeldet, json!({ "label": ADRESSE, "state": "ok" }));
}

#[tokio::test(flavor = "multi_thread")]
async fn ohne_marke_ist_schluss_bis_jemand_wieder_einschaltet() {
    for danach in [None, Some("fremde-marke")] {
        let aufbau = Aufbau::neu();
        let nanohive = aufbau.attrappe().await;
        aufbau.postfach.mail("1", "x");
        let _dienst = aufbau.starten();
        bis("die erste", || nanohive.betreffe() == ["1"]).await;
        aufbau.postfach.zustand().marke = danach.map(str::to_owned);
        aufbau.postfach.mail("2", "x");
        bis("aus", || !aufbau.ablage.konto(KONTO).unwrap().unwrap().an).await;
        aufbau.postfach.mail("3", "x");
        // Auch wenn die alte Marke wiederkäme: Wer abschaltet, meint es so.
        aufbau.postfach.zustand().marke = Some(MARKE.into());
        runden().await;
        assert_eq!(nanohive.betreffe(), ["1"]);
        let konto = aufbau.ablage.konto(KONTO).unwrap().unwrap();
        assert!(konto.aus_grund.unwrap().contains("anderen Gerät"));
        assert_eq!(konto.marke, None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ein_gestoertes_postfach_ist_nicht_aus_und_geht_danach_weiter() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    aufbau.postfach.mail("1", "x");
    aufbau.postfach.zustand().fehler = Some(Postfachfehler::Unerreichbar("weg".into()));
    let stand = |soll: &str| {
        nanohive
            .zustand()
            .konten
            .get(&aufbau.konto)
            .map(String::as_str)
            == Some(soll)
    };
    let _dienst = aufbau.starten();
    bis("unreachable", || stand("unreachable")).await;
    runden().await;
    assert!(nanohive.uebergaben().is_empty());
    assert!(aufbau.ablage.konto(KONTO).unwrap().unwrap().an);

    aufbau.postfach.zustand().fehler = None;
    bis("die Mail", || nanohive.betreffe() == ["1"]).await;
    assert!(stand("ok"));
    aufbau.postfach.zustand().fehler = Some(Postfachfehler::Anmeldung("nein".into()));
    bis("login_needed", || stand("login_needed")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wer_beim_warten_abschaltet_gibt_nichts_mehr_weiter() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    nanohive.stoeren(Stoerung::Status(503, Some(1)));
    aufbau.postfach.mail("1", "x");
    let _dienst = aufbau.starten();
    bis("der Versuch", || !nanohive.uebergaben().is_empty()).await;
    assert!(aufbau.ablage.ausschalten(KONTO, None, "von Hand").unwrap());
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(nanohive.uebergaben().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn eine_freigegebene_antwort_wird_genau_ein_entwurf() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    let _dienst = aufbau.starten();
    aufbau.freigabe(&nanohive, "a-1").await;
    bis("done", || nanohive.aktion("a-1").0 == "done").await;
    runden().await;
    let zustand = aufbau.postfach.zustand();
    let [auftrag] = zustand.abgelegt.as_slice() else {
        panic!("{:?}", zustand.abgelegt);
    };
    assert_eq!(auftrag.konto_id, KONTO);
    assert_eq!(auftrag.aktion_id, "a-1");
    assert_eq!(auftrag.an, "erika@example.org");
    assert_eq!(auftrag.betreff, "Frage");
    assert_eq!(auftrag.text, "Morgen.");
    assert_eq!(auftrag.antwort_auf.as_deref(), Some("Frage@example.org"));
    assert_eq!(auftrag.kette, ["davor@example.org"]);
}

/// Der Dienst stirbt, nachdem der Entwurf daliegt und bevor nanohive es weiß.
#[tokio::test(flavor = "multi_thread")]
async fn ein_absturz_nach_dem_ablegen_legt_nie_ein_zweites_mal_ab() {
    for (noch_da, ausgang) in [(true, "done"), (false, "unknown")] {
        let aufbau = Aufbau::neu();
        let nanohive = aufbau.attrappe().await;
        nanohive.meldung_stoeren("done", Stoerung::AbbruchVorher);
        let dienst = aufbau.starten();
        aufbau.freigabe(&nanohive, "a-1").await;
        bis("der Entwurf", || {
            aufbau.postfach.zustand().abgelegt.len() == 1
        })
        .await;
        bis("die verlorene Meldung", || {
            let zustand = nanohive.zustand();
            zustand
                .anfragen
                .iter()
                .any(|a| a.koerper["state"] == "done")
        })
        .await;
        dienst.abstuerzen();
        assert_eq!(nanohive.aktion("a-1").0, "started");
        if !noch_da {
            // Inzwischen hat ihn jemand gesendet.
            aufbau.postfach.zustand().entwuerfe.clear();
        }
        let _dienst = aufbau.starten();
        bis(ausgang, || nanohive.aktion("a-1").0 == ausgang).await;
        runden().await;
        assert_eq!(aufbau.postfach.zustand().abgelegt.len(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ein_absturz_vor_dem_ablegen_ist_unklar() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    nanohive.meldung_stoeren("started", Stoerung::Haengt);
    let dienst = aufbau.starten();
    aufbau.freigabe(&nanohive, "a-1").await;
    bis("started", || nanohive.aktion("a-1").0 == "started").await;
    dienst.abstuerzen();
    let _dienst = aufbau.starten();
    bis("unknown", || nanohive.aktion("a-1").0 == "unknown").await;
    runden().await;
    assert!(aufbau.postfach.zustand().abgelegt.is_empty());
}

/// Das erste Wort kam an, nur die Antwort nicht. Beim zweiten sagt nanohive
/// 409, und trotzdem darf genau dieser Dienst weitermachen.
#[tokio::test(flavor = "multi_thread")]
async fn ein_verlorenes_started_haelt_die_antwort_nicht_auf() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    nanohive.meldung_stoeren("started", Stoerung::AbbruchNachher);
    let _dienst = aufbau.starten();
    aufbau.freigabe(&nanohive, "a-1").await;
    bis("done", || nanohive.aktion("a-1").0 == "done").await;
    assert_eq!(aufbau.postfach.zustand().abgelegt.len(), 1);
}

/// 409 auf das erste Wort: Jemand hat sie schon begonnen.
#[tokio::test(flavor = "multi_thread")]
async fn eine_schon_begonnene_aktion_bleibt_liegen() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    for _ in 0..1000 {
        nanohive.meldung_stoeren("started", Stoerung::Status(409, None));
    }
    let _dienst = aufbau.starten();
    aufbau.freigabe(&nanohive, "a-1").await;
    bis("der Versuch", || {
        let zustand = nanohive.zustand();
        zustand.anfragen.iter().any(|a| a.status == Some(409))
    })
    .await;
    runden().await;
    assert!(aufbau.postfach.zustand().abgelegt.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn ist_der_ausgang_unklar_wird_nicht_noch_einmal_abgelegt() {
    for (beim_ablegen, ausgang) in [
        (
            Ok(Antwortablage::Unklar {
                grund: "abgerissen".into(),
            }),
            "unknown",
        ),
        (Err(Postfachfehler::Unerreichbar("weg".into())), "failed"),
    ] {
        let aufbau = Aufbau::neu();
        let nanohive = aufbau.attrappe().await;
        aufbau.postfach.zustand().beim_ablegen = Some(beim_ablegen);
        let _dienst = aufbau.starten();
        aufbau.freigabe(&nanohive, "a-1").await;
        bis(ausgang, || nanohive.aktion("a-1").0 == ausgang).await;
        assert!(nanohive.aktion("a-1").1.is_some(), "ein Grund gehört dazu");
        aufbau.postfach.zustand().beim_ablegen = None;
        runden().await;
        assert!(aufbau.postfach.zustand().abgelegt.is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn was_er_nicht_kennt_meldet_er_als_gescheitert() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    let mail = aufbau.postfach.mail("1", "x");
    let _dienst = aufbau.starten();
    bis("die Mail", || nanohive.betreffe() == ["1"]).await;
    let text = json!({ "text": "x" });
    let konto = &aufbau.konto;
    nanohive.freigeben("a-1", "senden", konto, &mail, text.clone());
    nanohive.freigeben("a-2", "draft", "anderes", &mail, text.clone());
    nanohive.freigeben("a-3", "draft", konto, "unbekannt", text);
    nanohive.freigeben("a-4", "draft", konto, &mail, json!({ "anders": 1 }));
    for aktion in ["a-1", "a-2", "a-3", "a-4"] {
        bis(aktion, || nanohive.aktion(aktion).0 == "failed").await;
        assert!(nanohive.aktion(aktion).1.is_some(), "{aktion} ohne Grund");
    }
    assert!(aufbau.postfach.zustand().abgelegt.is_empty());
}

/// Eine Frage je Runde und eine je Mail, unmittelbar vor der Übergabe.
#[tokio::test(flavor = "multi_thread")]
async fn wechselt_die_marke_mitten_in_der_runde_geht_keine_mail_mehr_hinaus() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    let mails: Vec<_> = (1..=4)
        .map(|n| aufbau.postfach.mail(&n.to_string(), "x"))
        .collect();
    aufbau.postfach.zustand().wechselt_nach = Some((3, "fremde".into()));
    let _dienst = aufbau.starten();
    bis("aus", || !aufbau.ablage.konto(KONTO).unwrap().unwrap().an).await;
    runden().await;
    assert_eq!(nanohive.betreffe(), ["1", "2"]);
    assert!(aufbau.ablage.ist_uebergeben(KONTO, &mails[1]).unwrap());
    let zustand = aufbau.postfach.zustand();
    let stand = &zustand.staende[MARKE];
    assert_eq!(stand.offen, [(2, 3)], "dritte und vierte (gezählt ab 0)");
    assert!(stand.unklar.is_empty(), "sie ging nie hinaus");
}

/// Eine Mail, die wartet, darf nach dem Wechsel auch beim nächsten Versuch
/// nicht hinaus.
#[tokio::test(flavor = "multi_thread")]
async fn auch_vor_jeder_wiederholung_fragt_er_nach_der_marke() {
    for (stoerung, unklar) in [
        (Stoerung::Status(503, Some(1)), false),
        (Stoerung::AbbruchNachher, true),
        (Stoerung::Status(500, Some(1)), true),
    ] {
        let aufbau = Aufbau::neu();
        let nanohive = aufbau.attrappe().await;
        nanohive.stoeren(stoerung);
        aufbau.postfach.mail("1", "x");
        let _dienst = aufbau.starten();
        bis("der Versuch", || !nanohive.uebergaben().is_empty()).await;
        aufbau.postfach.zustand().marke = Some("fremde".into());
        bis("aus", || !aufbau.ablage.konto(KONTO).unwrap().unwrap().an).await;
        runden().await;
        assert_eq!(nanohive.uebergaben().len(), 1, "{stoerung:?}");
        let zustand = aufbau.postfach.zustand();
        let stand = &zustand.staende[MARKE];
        let (offen, unklare) = if unklar { (0, 1) } else { (1, 0) };
        assert_eq!(stand.offen.len(), offen, "{stoerung:?}");
        assert_eq!(stand.unklar.len(), unklare, "{stoerung:?}");
    }
}

/// Ist nanohive gar nicht zu erreichen, ist die Mail sicher nicht dort, auch
/// nach vielen Versuchen.
#[tokio::test(flavor = "multi_thread")]
async fn ohne_nanohive_bleibt_die_mail_fuer_das_naechste_geraet_offen() {
    let mut aufbau = Aufbau::neu();
    aufbau.frist = Duration::from_millis(300);
    let nanohive = aufbau.attrappe().await;
    let _dienst = aufbau.starten();
    bis("der Zustand", || !nanohive.zustand().konten.is_empty()).await;
    drop(nanohive);
    std::fs::remove_file(aufbau.socket()).unwrap();
    aufbau.postfach.mail("1", "x");
    // Die Runde hängt dabei mehrmals und beginnt neu.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(aufbau.protokoll.zeilen("WARN", "hängt").len() > 1);
    aufbau.postfach.zustand().marke = Some("fremde".into());
    bis("aus", || !aufbau.ablage.konto(KONTO).unwrap().unwrap().an).await;
    bis("der letzte Stand", || {
        let zustand = aufbau.postfach.zustand();
        zustand.staende[MARKE].offen == [(0, 0)]
    })
    .await;
}

/// Stirbt der Dienst beim Übergeben und ist nach dem Neustart abgelöst, weiß
/// niemand, ob nanohive die Mail hat. Das neue Gerät muss es erfahren.
#[tokio::test(flavor = "multi_thread")]
async fn nach_einem_absturz_bleibt_die_mail_unterwegs_unklar() {
    let aufbau = Aufbau::neu();
    let nanohive = aufbau.attrappe().await;
    nanohive.stoeren(Stoerung::Haengt);
    aufbau.postfach.mail("1", "x");
    aufbau.postfach.mail("2", "x");
    let dienst = aufbau.starten();
    bis("der Versuch", || !nanohive.uebergaben().is_empty()).await;
    dienst.abstuerzen();
    aufbau.postfach.zustand().marke = Some("fremde".into());
    let _dienst = aufbau.starten();
    bis("aus", || !aufbau.ablage.konto(KONTO).unwrap().unwrap().an).await;
    runden().await;
    let zustand = aufbau.postfach.zustand();
    let stand = &zustand.staende[MARKE];
    assert_eq!(
        (stand.unklar.as_slice(), stand.offen.as_slice()),
        (&[0][..], &[(1, 1)][..])
    );
}

/// Ein stilles Postfach kostet nichts außer der Frage nach der Marke.
#[tokio::test(flavor = "multi_thread")]
async fn ohne_neue_post_wird_kein_stand_geschrieben() {
    let aufbau = Aufbau::neu();
    let _nanohive = aufbau.attrappe().await;
    let _dienst = aufbau.starten();
    bis("viele Runden", || aufbau.postfach.zustand().gefragt > 5).await;
    assert_eq!(aufbau.postfach.zustand().geschriebene_staende, 1);
    aufbau.postfach.mail("1", "x");
    runden().await;
    // Einer vor der Übergabe, einer danach.
    assert_eq!(aufbau.postfach.zustand().geschriebene_staende, 3);
}

/// Der Befehl `konto an --uebernehmen` auf einem zweiten Gerät am selben
/// Postfach, mit kürzerer Wartezeit.
async fn uebernehmen(alt: &Aufbau, wartet_ms: i64, vorgaenger: &str) -> Aufbau {
    let neu = Aufbau {
        postfach: alt.postfach.clone(),
        ..Aufbau::aus()
    };
    neu.postfach.zustand().marke = Some("neue-marke".into());
    let mut stelle = Eingangsstelle::default();
    neu.postfach.neue(KONTO, &mut stelle).await.unwrap();
    for mail in stelle.offen.clone() {
        stelle.erledigt(&mail);
    }
    let uebernahme = Uebernahme {
        ab: jetzt_ms() + wartet_ms,
        geraet: "laptop".into(),
        erbt: Some(vec![vorgaenger.into()]),
    };
    neu.ablage
        .uebernehmen(KONTO, Some("neue-marke"), None, &stelle, Some(&uebernahme))
        .unwrap();
    neu
}

/// Zwei Geräte, zwei nanohives, ein Postfach. Das zweite übernimmt, während
/// das erste mitten in einer Runde ist.
#[tokio::test(flavor = "multi_thread")]
async fn uebernehmen_mitten_in_der_runde_verdoppelt_und_verliert_nichts() {
    let alt = Aufbau::neu();
    let altes_nanohive = alt.attrappe().await;
    altes_nanohive.stoeren(Stoerung::Status(503, Some(1)));
    for n in 1..=6 {
        alt.postfach.mail(&n.to_string(), "x");
    }
    let _alter_dienst = alt.starten();
    bis("die erste hängt", || {
        !altes_nanohive.uebergaben().is_empty()
    })
    .await;
    // Die Marke wechselt, wenn die dritte Mail an der Reihe ist.
    alt.postfach.zustand().wechselt_nach = Some((2, "neue-marke".into()));
    bis("die zweite", || altes_nanohive.betreffe() == ["1", "2"]).await;
    let neu = uebernehmen(&alt, 1000, MARKE).await;
    alt.postfach.mail("7", "nach dem Übernehmen");
    let neues_nanohive = neu.attrappe().await;
    let _neuer_dienst = neu.starten();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(neues_nanohive.uebergaben().is_empty(), "es wartet noch");

    bis("der Rest", || {
        neues_nanohive.betreffe() == ["3", "4", "5", "6", "7"]
    })
    .await;
    runden().await;
    assert_eq!(altes_nanohive.betreffe(), ["1", "2"]);
    assert_eq!(neues_nanohive.uebergaben().len(), 5);
    let konto = neu.ablage.konto(KONTO).unwrap().unwrap();
    assert_eq!(konto.erbt, None);
    assert!(konto.hinweis.unwrap().contains("nachholt: 4"));
    let zustand = neu.postfach.zustand();
    let staende: Vec<_> = zustand.staende.keys().collect();
    assert_eq!(staende, ["neue-marke"], "der alte ist aufgeräumt");
}

/// Verstummt das alte Gerät beim Übergeben, zeigt das neue die eine Mail an
/// und holt die übrigen nach.
#[tokio::test(flavor = "multi_thread")]
async fn eine_unklare_mail_wird_angezeigt_und_nicht_noch_einmal_weitergegeben() {
    let alt = Aufbau::neu();
    let altes_nanohive = alt.attrappe().await;
    altes_nanohive.stoeren(Stoerung::Haengt);
    alt.postfach.mail("1", "x");
    alt.postfach.mail("2", "x");
    let dienst = alt.starten();
    bis("der Versuch", || !altes_nanohive.uebergaben().is_empty()).await;
    dienst.abstuerzen();

    let neu = uebernehmen(&alt, 0, MARKE).await;
    let neues_nanohive = neu.attrappe().await;
    let _dienst = neu.starten();
    bis("die zweite", || neues_nanohive.betreffe() == ["2"]).await;
    runden().await;
    assert_eq!(neues_nanohive.uebergaben().len(), 1);
    let beiseite = neu.ablage.beiseite(KONTO).unwrap();
    assert_eq!(beiseite.len(), 1);
    assert!(beiseite[0].grund.contains("„laptop“"), "{beiseite:?}");
}

/// Etwa von einer Fassung, die noch nichts hinterlegte.
#[tokio::test(flavor = "multi_thread")]
async fn ohne_stand_gilt_vorhandenes_als_erledigt_und_status_sagt_es() {
    let alt = Aufbau::aus();
    alt.postfach.mail("1", "x");
    let neu = uebernehmen(&alt, 0, "unbekannte").await;
    let nanohive = neu.attrappe().await;
    let _dienst = neu.starten();
    neu.postfach.mail("2", "x");
    bis("die neue", || nanohive.betreffe() == ["2"]).await;
    let hinweis = neu.ablage.konto(KONTO).unwrap().unwrap().hinweis.unwrap();
    assert!(hinweis.contains("nicht bekannt"), "{hinweis}");
}

/// Ein Konto, das schon läuft, bleibt nach dem Update nicht stehen, auch wenn
/// sein Server nur die Marke annimmt und keinen Stand.
#[tokio::test(flavor = "multi_thread")]
async fn ohne_uebergabestand_beim_server_geht_es_weiter() {
    let aufbau = Aufbau::neu();
    aufbau.postfach.zustand().ohne_staende = true;
    let nanohive = aufbau.attrappe().await;
    aufbau.postfach.mail("1", "x");
    aufbau.postfach.mail("2", "x");
    let _dienst = aufbau.starten();
    bis("beide", || nanohive.betreffe() == ["1", "2"]).await;
    assert!(!aufbau.protokoll.zeilen("WARN", "Übergabestand").is_empty());
}

/// Eingeschaltet ohne Marke, bevor es dafür eine Bestätigung brauchte.
#[tokio::test(flavor = "multi_thread")]
async fn ein_bestand_ohne_marke_laeuft_nach_dem_update_weiter() {
    let aufbau = Aufbau::aus();
    aufbau
        .ablage
        .einschalten(KONTO, None, None, &Eingangsstelle::default())
        .unwrap();
    aufbau.postfach.zustand().marke = None;
    let nanohive = aufbau.attrappe().await;
    aufbau.postfach.mail("1", "x");
    let _dienst = aufbau.starten();
    bis("die Mail", || nanohive.betreffe() == ["1"]).await;
    assert!(aufbau.postfach.zustand().staende.is_empty());
}
