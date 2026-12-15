//! Neue Post, ohne dass jemand klickt.
//!
//! Ein Beobachter je Konto hält den Eingang frisch und, seltener, die
//! übrigen Ordner. Er hört auf die Klingel des Servers (IMAP IDLE, JMAP-Push)
//! und fragt im Takt nach, wo keine Klingel läutet. Was er findet, geht den
//! gewöhnlichen Weg: `Kern::abgleichen` schreibt es in den Bestand und meldet
//! `AbgleichFertig` an den Hörer der Oberfläche.
//!
//! **Die Plattform startet und stoppt ihn.** Auf dem Desktop läuft er, solange
//! das Fenster offen ist. iOS und Android lassen eine App im Hintergrund
//! keine Verbindung offen halten; dort beendet die Hülle die `Beobachtung`,
//! wenn die App in den Hintergrund geht, und startet sie beim Zurückkommen
//! neu (Push über APNs/FCM ist ein eigener Auftrag). Android lässt sie
//! weiterlaufen, solange Benachrichtigungen an sind — bis das System dem
//! Prozess das Netz sperrt (ab Android 15 nach Sekunden, `docs/MOBIL.md`). Deshalb trägt der
//! Beobachter keinen Zustand, der ein Beenden überdauern müsste: Neu
//! gestartet, gleicht er einmal ab und hört dann wieder zu.
//!
//! **Die Takte.**
//! - Gezeigter Ordner und — ohne Klingel — Eingang: **60 s.** Eine Minute ist
//!   die Wartezeit, die man bei Post noch als „gleich" erlebt. Kürzer brächte
//!   bei einem ruhigen Postfach nur Anfragen ohne Ergebnis: Ein Abgleich ohne
//!   Änderung kostet seit #11388 eine kleine Anfrage (Stalwart ~20 ms), aber
//!   jede Anfrage weckt Funk und Server.
//! - Alle übrigen schon einmal abgeglichenen Ordner: **5 min.** In sie fällt
//!   neue Post nur über Serverregeln, und für ihre Zähler in der Seitenleiste
//!   reichen Minuten. Je Ordner ist es eine Anfrage — bei zwanzig Ordnern im
//!   Minutentakt wären das zwanzig in der Minute für fast nie etwas.
//! - Mit Klingel bekommt der Eingang, solange er nicht auf dem Schirm ist,
//!   statt des Takts alle **25 min** eine Sicherheitsfrage — im selben Zug,
//!   in dem das IDLE vor den 30 Minuten erneuert wird, nach denen ein Server
//!   es verwerfen darf (RFC 2177). Ist er auf dem Schirm, bleibt es beim
//!   Minutentakt: Die Klingel bringt neue Post in Sekunden, aber nicht jeder
//!   Server meldet im IDLE, was ein anderes Gerät an Flaggen ändert
//!   (GreenMail nicht, gemessen am 14.12.2026).
//!
//! **Schlaf.** Schläft der Rechner, stirbt die Verbindung der Klingel oft
//! still — sie wartet dann auf ein IDLE, das niemand mehr bedient. Der
//! Beobachter vergleicht deshalb alle 15 s die Wanduhr mit der monotonen Uhr
//! (die im Schlaf steht). Springt die Wanduhr, war der Rechner weg: Klingel
//! neu, alles sofort abgleichen. `anstossen` tut das Zweite auf Zuruf der
//! Plattform (Fenster wieder vorn, App im Vordergrund).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use mail_proto::{Klingel, Meldung};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::fehler::Ergebnis;

/// Wie oft was geschieht. Eigene Struktur, damit Tests mit Millisekunden
/// arbeiten können statt mit Minuten.
#[derive(Debug, Clone)]
pub(crate) struct Takte {
    /// Gezeigter Ordner, und der Eingang, wenn keine Klingel läutet.
    pub gezeigt: Duration,
    /// Die übrigen abgeglichenen Ordner.
    pub uebrige: Duration,
    /// Höchste Wartezeit eines IDLE, danach wird es erneuert; zugleich die
    /// Sicherheitsfrage am Eingang trotz Klingel.
    pub erneuern: Duration,
    /// Wie oft auf einen Sprung der Wanduhr (Schlaf) geprüft wird.
    pub wach_pruefen: Duration,
    /// Ab so viel Vorsprung der Wanduhr gilt der Rechner als aufgewacht.
    pub sprung_ab: Duration,
    /// Wartezeit nach dem ersten gescheiterten Versuch, eine Klingel zu
    /// bekommen; danach verdoppelt bis `rueckoff_hoechstens`.
    pub rueckoff_anfang: Duration,
    pub rueckoff_hoechstens: Duration,
    /// Eine Klingel, die so kurz lebte, zählt als gescheiterter Versuch —
    /// sonst baut ein Server, der jede neue Verbindung gleich wieder kappt,
    /// eine Anmeldeschleife ohne Pause.
    pub kurzlebig: Duration,
    /// Überhaupt nach einer Klingel fragen. Aus nur in Tests, die den Takt
    /// prüfen.
    pub push: bool,
}

impl Default for Takte {
    fn default() -> Self {
        Self {
            gezeigt: Duration::from_secs(60),
            uebrige: Duration::from_secs(5 * 60),
            erneuern: Duration::from_secs(25 * 60),
            wach_pruefen: Duration::from_secs(15),
            sprung_ab: Duration::from_secs(30),
            rueckoff_anfang: Duration::from_secs(5),
            rueckoff_hoechstens: Duration::from_secs(5 * 60),
            kurzlebig: Duration::from_secs(2),
            push: true,
        }
    }
}

enum Befehl {
    Zeigen(Option<String>),
    Anstossen,
    Beenden,
}

/// Ein laufender Beobachter. Fällt der letzte Verweis darauf, endet er —
/// eine vergessene Beobachtung hält keine Verbindung offen.
#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Beobachtung {
    befehle: mpsc::UnboundedSender<Befehl>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl Beobachtung {
    /// Welcher Ordner gerade auf dem Schirm ist. Er wird im kurzen Takt
    /// nachgefragt, auch wenn er nicht der Eingang ist. `None`: keiner.
    pub fn ordner_zeigen(&self, ordner_id: Option<String>) {
        let _ = self.befehle.send(Befehl::Zeigen(ordner_id));
    }

    /// Jetzt abgleichen, statt auf den Takt zu warten — wenn das Fenster
    /// wieder vorn ist oder die App in den Vordergrund kommt.
    pub fn anstossen(&self) {
        let _ = self.befehle.send(Befehl::Anstossen);
    }

    /// Beenden und die Verbindung der Klingel schliessen. Auf Mobil, bevor
    /// die App in den Hintergrund geht. Danach tut die Beobachtung nichts mehr.
    pub fn beenden(&self) {
        let _ = self.befehle.send(Befehl::Beenden);
    }
}

/// Was der Beobachter vom Kern braucht. Ein eigenes Merkmal, damit sich die
/// Ablaufregeln ohne Server und ohne Minuten prüfen lassen.
#[async_trait]
pub(crate) trait Postamt: Send + Sync {
    /// Gibt es den Kern noch? Wenn nicht, endet der Beobachter.
    fn lebt(&self) -> bool;
    /// Kennung und Serverpfad des Eingangs.
    async fn eingang(&self) -> Ergebnis<(String, String)>;
    async fn klingel(&self, pfad: &str) -> Ergebnis<Option<Box<dyn Klingel>>>;
    async fn abgleichen(&self, ordner_id: &str) -> Ergebnis<()>;
    fn abgeglichene_ordner(&self) -> Ergebnis<Vec<String>>;
}

pub(crate) fn starten(postamt: Arc<dyn Postamt>, takte: Takte) -> Beobachtung {
    let (befehle, empfaenger) = mpsc::unbounded_channel();
    tokio::spawn(laufen(postamt, takte, empfaenger));
    Beobachtung { befehle }
}

/// Merkt, ob der Rechner geschlafen hat: Im Schlaf steht die monotone Uhr,
/// die Wanduhr läuft weiter.
struct Uhr {
    wand: SystemTime,
    monoton: Instant,
}

impl Uhr {
    fn neu() -> Self {
        Self {
            wand: SystemTime::now(),
            monoton: Instant::now(),
        }
    }

    fn aufgewacht(&mut self, ab: Duration) -> bool {
        let (wand, monoton) = (SystemTime::now(), Instant::now());
        let sprung = schlaf_sprung(
            wand.duration_since(self.wand).unwrap_or_default(),
            monoton.duration_since(self.monoton),
            ab,
        );
        self.wand = wand;
        self.monoton = monoton;
        sprung
    }
}

/// Ob die Wanduhr der monotonen um mehr als `ab` vorausgelaufen ist. Eine
/// Wanduhr, die zurückspringt (Zeitabgleich), ist kein Schlaf.
fn schlaf_sprung(wand: Duration, monoton: Duration, ab: Duration) -> bool {
    wand > monoton + ab
}

struct Lage {
    takte: Takte,
    eingang: Option<(String, String)>,
    eingang_versuch: Instant,
    gezeigt: Option<String>,
    push_moeglich: bool,
    klingel_versuch: Instant,
    fehlversuche: u32,
    eingang_faellig: Instant,
    gezeigt_faellig: Instant,
    uebrige_faellig: Instant,
}

enum Ausgang {
    Klingel(mail_proto::Ergebnis<Meldung>),
    Aufgewacht,
    Neuversuch,
    Ende,
}

impl Lage {
    fn neu(takte: Takte) -> Self {
        let jetzt = Instant::now();
        Self {
            eingang: None,
            eingang_versuch: jetzt,
            gezeigt: None,
            push_moeglich: takte.push,
            klingel_versuch: jetzt,
            fehlversuche: 0,
            // Beim Start einmal alles: Seit dem letzten Lauf kann überall
            // etwas gekommen sein.
            eingang_faellig: jetzt,
            gezeigt_faellig: jetzt + takte.gezeigt,
            uebrige_faellig: jetzt,
            takte,
        }
    }

    fn rueckoff(&self) -> Duration {
        match self.fehlversuche {
            0 => Duration::ZERO,
            n => self
                .takte
                .rueckoff_anfang
                .saturating_mul(1 << (n - 1).min(16))
                .min(self.takte.rueckoff_hoechstens),
        }
    }

    fn alles_faellig(&mut self) {
        let jetzt = Instant::now();
        self.eingang_faellig = jetzt;
        self.gezeigt_faellig = jetzt;
        self.uebrige_faellig = jetzt;
    }

    fn eingang_id(&self) -> Option<&str> {
        self.eingang.as_ref().map(|(id, _)| id.as_str())
    }

    /// Der gezeigte Ordner, wenn er nicht der Eingang ist.
    fn gezeigt_eigen(&self) -> Option<&str> {
        self.gezeigt
            .as_deref()
            .filter(|gezeigt| Some(*gezeigt) != self.eingang_id())
    }

    /// Mit Klingel braucht der Eingang keinen Takt — ausser er ist auf dem
    /// Schirm. Nicht jeder Server meldet im IDLE, was ein anderes Gerät an
    /// Flaggen ändert (GreenMail etwa nicht, gemessen am 14.12.2026); das
    /// „gelesen" vom Telefon soll in der offenen Liste trotzdem binnen einer
    /// Minute ankommen.
    fn eingang_takt(&self, hat_klingel: bool) -> Duration {
        let gezeigt = self.gezeigt.is_some() && self.gezeigt.as_deref() == self.eingang_id();
        if hat_klingel && !gezeigt {
            self.takte.erneuern
        } else {
            self.takte.gezeigt
        }
    }

    fn will_klingel(&self, hat_klingel: bool) -> bool {
        !hat_klingel && self.push_moeglich && self.eingang.is_some()
    }

    fn naechste_frist(&self, hat_klingel: bool) -> Instant {
        let mut frist = Instant::now() + self.takte.wach_pruefen;
        if self.eingang.is_some() {
            frist = frist.min(self.eingang_faellig).min(self.uebrige_faellig);
        } else {
            frist = frist.min(self.eingang_versuch);
        }
        if self.gezeigt_eigen().is_some() {
            frist = frist.min(self.gezeigt_faellig);
        }
        if self.will_klingel(hat_klingel) {
            frist = frist.min(self.klingel_versuch);
        }
        frist
    }

    async fn faellige_abgleichen(&mut self, postamt: &dyn Postamt, hat_klingel: bool) {
        let Some(eingang) = self.eingang_id().map(str::to_owned) else {
            return;
        };
        let jetzt = Instant::now();
        if jetzt >= self.eingang_faellig {
            abgleichen(postamt, &eingang).await;
            self.eingang_faellig = Instant::now() + self.eingang_takt(hat_klingel);
        }
        if let Some(gezeigt) = self.gezeigt_eigen().map(str::to_owned)
            && jetzt >= self.gezeigt_faellig
        {
            abgleichen(postamt, &gezeigt).await;
            self.gezeigt_faellig = Instant::now() + self.takte.gezeigt;
        }
        if jetzt >= self.uebrige_faellig {
            let gezeigt = self.gezeigt.clone();
            match postamt.abgeglichene_ordner() {
                Ok(ordner) => {
                    for ordner_id in ordner {
                        if ordner_id != eingang && Some(&ordner_id) != gezeigt.as_ref() {
                            abgleichen(postamt, &ordner_id).await;
                        }
                    }
                }
                Err(fehler) => tracing::debug!(%fehler, "Ordnerliste für den Takt fehlt"),
            }
            self.uebrige_faellig = Instant::now() + self.takte.uebrige;
        }
    }
}

/// Ein Fehler hier ist keiner für den Benutzer: Offline oder ein
/// Serverschluckauf, der nächste Takt versucht es wieder.
async fn abgleichen(postamt: &dyn Postamt, ordner_id: &str) {
    if let Err(fehler) = postamt.abgleichen(ordner_id).await {
        tracing::debug!(%ordner_id, %fehler, "Abgleich im Hintergrund gescheitert");
    }
}

async fn laufen(
    postamt: Arc<dyn Postamt>,
    takte: Takte,
    mut befehle: mpsc::UnboundedReceiver<Befehl>,
) {
    let mut lage = Lage::neu(takte);
    let mut uhr = Uhr::neu();
    let mut klingel: Option<Box<dyn Klingel>> = None;
    let mut klingel_seit = Instant::now();

    loop {
        if !postamt.lebt() {
            return;
        }
        let jetzt = Instant::now();

        if lage.eingang.is_none() && jetzt >= lage.eingang_versuch {
            match postamt.eingang().await {
                Ok(eingang) => {
                    lage.eingang = Some(eingang);
                    lage.fehlversuche = 0;
                }
                Err(fehler) => {
                    lage.fehlversuche += 1;
                    tracing::debug!(%fehler, "Eingang nicht ermittelt");
                    lage.eingang_versuch =
                        Instant::now() + lage.rueckoff().max(lage.takte.rueckoff_anfang);
                }
            }
        }

        if lage.will_klingel(klingel.is_some())
            && Instant::now() >= lage.klingel_versuch
            && let Some((_, pfad)) = lage.eingang.clone()
        {
            match postamt.klingel(&pfad).await {
                Ok(Some(neu)) => {
                    klingel = Some(neu);
                    klingel_seit = Instant::now();
                    // Was in der Zeit ohne Klingel kam, hat niemand gemeldet.
                    lage.eingang_faellig = Instant::now();
                }
                Ok(None) => lage.push_moeglich = false,
                Err(fehler) => {
                    lage.fehlversuche += 1;
                    let pause = lage.rueckoff();
                    tracing::debug!(%fehler, ?pause, "keine Klingel — bis dahin Takt");
                    lage.klingel_versuch = Instant::now() + pause;
                }
            }
        }

        let hat_klingel = klingel.is_some();
        lage.faellige_abgleichen(&*postamt, hat_klingel).await;

        let ausgang = {
            let erneuern = lage.takte.erneuern;
            let warten = async {
                match klingel.as_mut() {
                    Some(klingel) => klingel.warten(erneuern).await,
                    None => std::future::pending().await,
                }
            };
            tokio::pin!(warten);
            loop {
                let frist = lage.naechste_frist(hat_klingel);
                tokio::select! {
                    ergebnis = &mut warten => break Ausgang::Klingel(ergebnis),
                    befehl = befehle.recv() => match befehl {
                        None | Some(Befehl::Beenden) => break Ausgang::Ende,
                        Some(Befehl::Zeigen(ordner)) => {
                            lage.gezeigt = ordner;
                            // Den Ordnerwechsel gleicht die Oberfläche selbst
                            // ab; der Takt beginnt danach.
                            let takt = Instant::now() + lage.takte.gezeigt;
                            lage.gezeigt_faellig = takt;
                            lage.eingang_faellig = lage.eingang_faellig.min(
                                Instant::now() + lage.eingang_takt(hat_klingel),
                            );
                        }
                        Some(Befehl::Anstossen) => {
                            lage.eingang_faellig = Instant::now();
                            lage.gezeigt_faellig = Instant::now();
                            lage.faellige_abgleichen(&*postamt, hat_klingel).await;
                        }
                    },
                    _ = tokio::time::sleep_until(frist) => {
                        if uhr.aufgewacht(lage.takte.sprung_ab) {
                            break Ausgang::Aufgewacht;
                        }
                        if !postamt.lebt() {
                            break Ausgang::Ende;
                        }
                        let jetzt = Instant::now();
                        if (lage.eingang.is_none() && jetzt >= lage.eingang_versuch)
                            || (lage.will_klingel(hat_klingel) && jetzt >= lage.klingel_versuch)
                        {
                            break Ausgang::Neuversuch;
                        }
                        lage.faellige_abgleichen(&*postamt, hat_klingel).await;
                    }
                }
            }
        };

        match ausgang {
            Ausgang::Ende => return,
            Ausgang::Klingel(Ok(Meldung::Geaendert)) => {
                // Der Eingang sofort. Der gezeigte Ordner auch: Bei JMAP
                // gilt die Klingel dem ganzen Konto, und eine Mail, die ein
                // anderes Gerät in diesen Ordner verschoben hat, soll nicht
                // eine Minute fehlen.
                lage.eingang_faellig = Instant::now();
                lage.gezeigt_faellig = Instant::now();
                lage.fehlversuche = 0;
            }
            Ausgang::Klingel(Ok(Meldung::Still)) => lage.fehlversuche = 0,
            Ausgang::Klingel(Err(fehler)) => {
                klingel = None;
                if klingel_seit.elapsed() < lage.takte.kurzlebig {
                    lage.fehlversuche += 1;
                } else {
                    lage.fehlversuche = 0;
                }
                let pause = lage.rueckoff();
                tracing::info!(%fehler, ?pause, "Klingel verloren — neu verbinden");
                lage.klingel_versuch = Instant::now() + pause;
                // Ohne Klingel gilt wieder der Takt, nicht die lange Frist,
                // die mit Klingel galt.
                lage.eingang_faellig = lage
                    .eingang_faellig
                    .min(Instant::now() + lage.takte.gezeigt);
            }
            Ausgang::Aufgewacht => {
                tracing::info!("Rechner war im Schlaf — neu verbinden und abgleichen");
                klingel = None;
                lage.fehlversuche = 0;
                lage.klingel_versuch = Instant::now();
                lage.alles_faellig();
            }
            Ausgang::Neuversuch => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    /// Eine Klingel, deren Läuten der Test auslöst. `None` im Kanal heisst:
    /// Verbindung weg.
    struct Testklingel {
        laeuten: mpsc::UnboundedReceiver<Option<()>>,
    }

    #[async_trait]
    impl Klingel for Testklingel {
        async fn warten(&mut self, hoechstens: Duration) -> mail_proto::Ergebnis<Meldung> {
            match tokio::time::timeout(hoechstens, self.laeuten.recv()).await {
                Err(_) => Ok(Meldung::Still),
                Ok(Some(Some(()))) => Ok(Meldung::Geaendert),
                Ok(_) => Err(mail_proto::Protokollfehler::NichtErreichbar("weg".into())),
            }
        }
    }

    #[derive(Default)]
    struct Testamt {
        abgeglichen: Mutex<Vec<String>>,
        klingeln: AtomicU32,
        /// Der Test legt hier den Sender der jeweils nächsten Klingel ab.
        laeuten: Mutex<Option<mpsc::UnboundedSender<Option<()>>>>,
        kann_push: AtomicBool,
        klingel_scheitert: AtomicBool,
    }

    #[async_trait]
    impl Postamt for Testamt {
        fn lebt(&self) -> bool {
            true
        }
        async fn eingang(&self) -> Ergebnis<(String, String)> {
            Ok(("k/INBOX".into(), "INBOX".into()))
        }
        async fn klingel(&self, _pfad: &str) -> Ergebnis<Option<Box<dyn Klingel>>> {
            if !self.kann_push.load(Ordering::SeqCst) {
                return Ok(None);
            }
            self.klingeln.fetch_add(1, Ordering::SeqCst);
            if self.klingel_scheitert.load(Ordering::SeqCst) {
                return Err(crate::Fehler::NichtErreichbar {
                    grund: "aus".into(),
                });
            }
            let (sender, laeuten) = mpsc::unbounded_channel();
            *self.laeuten.lock().unwrap() = Some(sender);
            Ok(Some(Box::new(Testklingel { laeuten })))
        }
        async fn abgleichen(&self, ordner_id: &str) -> Ergebnis<()> {
            self.abgeglichen.lock().unwrap().push(ordner_id.to_owned());
            Ok(())
        }
        fn abgeglichene_ordner(&self) -> Ergebnis<Vec<String>> {
            Ok(vec![
                "k/INBOX".into(),
                "k/Archiv".into(),
                "k/Gesendet".into(),
            ])
        }
    }

    impl Testamt {
        fn zahl(&self, ordner: &str) -> usize {
            self.abgeglichen
                .lock()
                .unwrap()
                .iter()
                .filter(|o| *o == ordner)
                .count()
        }
        fn laeuten(&self, wert: Option<()>) {
            self.laeuten
                .lock()
                .unwrap()
                .as_ref()
                .expect("Klingel steht")
                .send(wert)
                .unwrap();
        }
    }

    fn schnell() -> Takte {
        Takte {
            gezeigt: Duration::from_millis(200),
            uebrige: Duration::from_millis(600),
            erneuern: Duration::from_secs(60),
            wach_pruefen: Duration::from_millis(50),
            sprung_ab: Duration::from_secs(30),
            rueckoff_anfang: Duration::from_millis(100),
            rueckoff_hoechstens: Duration::from_millis(400),
            kurzlebig: Duration::from_millis(50),
            push: true,
        }
    }

    async fn warte(ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }

    #[tokio::test]
    async fn ohne_klingel_im_takt_und_die_uebrigen_seltener() {
        let amt = Arc::new(Testamt::default());
        let beobachtung = starten(amt.clone(), schnell());
        beobachtung.ordner_zeigen(Some("k/Archiv".into()));
        warte(1000).await;
        beobachtung.beenden();
        let (eingang, archiv, gesendet) = (
            amt.zahl("k/INBOX"),
            amt.zahl("k/Archiv"),
            amt.zahl("k/Gesendet"),
        );
        // Eingang und gezeigter Ordner etwa alle 200 ms, Gesendet alle 600.
        assert!((4..=7).contains(&eingang), "Eingang {eingang}");
        assert!((3..=7).contains(&archiv), "Archiv {archiv}");
        assert!((1..=2).contains(&gesendet), "Gesendet {gesendet}");
        assert_eq!(amt.klingeln.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn mit_klingel_kein_takt_am_eingang_aber_sofort_beim_laeuten() {
        let amt = Arc::new(Testamt::default());
        amt.kann_push.store(true, Ordering::SeqCst);
        let beobachtung = starten(amt.clone(), schnell());
        warte(500).await;
        // Einmal zum Nachholen, als die Klingel kam — dann nichts mehr.
        assert_eq!(
            amt.zahl("k/INBOX"),
            1,
            "{:?}",
            amt.abgeglichen.lock().unwrap()
        );

        amt.laeuten(Some(()));
        warte(30).await;
        assert_eq!(amt.zahl("k/INBOX"), 2, "sofort nach dem Läuten");
        assert_eq!(amt.klingeln.load(Ordering::SeqCst), 1, "dieselbe Klingel");

        // Auf dem Schirm bekommt der Eingang trotz Klingel den Takt —
        // für Flaggen, die der Server im IDLE nicht meldet.
        beobachtung.ordner_zeigen(Some("k/INBOX".into()));
        warte(500).await;
        assert!(
            (3..=5).contains(&amt.zahl("k/INBOX")),
            "{}",
            amt.zahl("k/INBOX")
        );
        beobachtung.beenden();
    }

    #[tokio::test]
    async fn eine_verlorene_klingel_wird_ersetzt_und_nachgeholt() {
        let amt = Arc::new(Testamt::default());
        amt.kann_push.store(true, Ordering::SeqCst);
        let beobachtung = starten(amt.clone(), schnell());
        warte(100).await;
        assert_eq!(amt.zahl("k/INBOX"), 1);

        // Verbindung weg: sofort neu, und der Eingang wird nachgeholt.
        amt.laeuten(None);
        warte(60).await;
        assert_eq!(amt.klingeln.load(Ordering::SeqCst), 2);
        assert_eq!(amt.zahl("k/INBOX"), 2);

        // Der Server lässt eine Weile niemanden herein: Takt statt Klingel,
        // mit wachsender Pause zwischen den Versuchen.
        amt.klingel_scheitert.store(true, Ordering::SeqCst);
        amt.laeuten(None);
        warte(1000).await;
        let versuche = amt.klingeln.load(Ordering::SeqCst) - 2;
        // Pausen 0 (verlorene Klingel), dann 100, 200, 400, 400 … ms.
        assert!((3..=5).contains(&versuche), "Versuche {versuche}");
        assert!(amt.zahl("k/INBOX") >= 5, "Takt läuft weiter");

        amt.klingel_scheitert.store(false, Ordering::SeqCst);
        warte(500).await;
        let vorher = amt.zahl("k/INBOX");
        amt.laeuten(Some(()));
        warte(30).await;
        assert_eq!(amt.zahl("k/INBOX"), vorher + 1, "die neue Klingel läutet");
        beobachtung.beenden();
    }

    #[tokio::test]
    async fn anstossen_gleicht_sofort_ab_und_beenden_beendet() {
        let amt = Arc::new(Testamt::default());
        let mut takte = schnell();
        takte.gezeigt = Duration::from_secs(60);
        takte.uebrige = Duration::from_secs(60);
        let beobachtung = starten(amt.clone(), takte);
        warte(50).await;
        let vorher = amt.zahl("k/INBOX");
        beobachtung.anstossen();
        warte(30).await;
        assert_eq!(amt.zahl("k/INBOX"), vorher + 1);

        drop(beobachtung);
        warte(30).await;
        let danach = amt.abgeglichen.lock().unwrap().len();
        warte(100).await;
        assert_eq!(amt.abgeglichen.lock().unwrap().len(), danach, "beendet");
    }

    #[test]
    fn schlaf_ist_ein_vorsprung_der_wanduhr() {
        let ab = Duration::from_secs(30);
        let s = Duration::from_secs;
        assert!(!schlaf_sprung(s(15), s(15), ab));
        assert!(
            !schlaf_sprung(s(40), s(15), ab),
            "25 s Vorsprung: kein Schlaf"
        );
        assert!(schlaf_sprung(s(3600), s(15), ab));
        assert!(!schlaf_sprung(s(0), s(15), ab), "Uhr zurückgestellt");
    }
}
