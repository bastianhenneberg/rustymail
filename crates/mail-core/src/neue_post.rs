//! Wann neue Post eine Benachrichtigung wert ist.
//!
//! Der Abgleich weiss, welche Nachrichten vorher nicht im Ordner lagen und
//! ungelesen sind (`abgleich::Angeglichen::neu_ungelesen`). Daraus wird hier
//! `Ereignis::NeuePost` — aber nur, wenn es wirklich neue Post ist und nicht
//! etwas, das bloss zum ersten Mal gesehen wird:
//!
//! - **Nur der Eingang.** Was in „Gesendet“ oder einem Regelordner landet,
//!   klingelt nicht.
//! - **Nicht beim ersten Abgleich eines Ordners seit dem Start.** Dann ist
//!   alles „neu“, was seit dem letzten Lauf kam, oder bei einem frischen
//!   Konto der ganze Bestand. Das ist Altbestand, keine Ankunft.
//! - **Nicht nach einer neuen UIDVALIDITY.** Der Ordner wird dann
//!   vollständig neu gelesen (siehe `Kern::voll_abgleichen`).
//! - **Nicht, was dieses Programm selbst in den Eingang gelegt hat** — ein
//!   Rückgängig nach dem Archivieren, ein Ziehen zurück in den Eingang.
//! - **Nicht, was im selben Konto schon in einem anderen Ordner liegt.** So
//!   sieht es aus, wenn ein anderes Gerät etwas zurückgeschoben hat.
//!
//! Was gilt, steht nur im Speicher dieses Laufs: Nach einem Neustart ist
//! jeder Ordner wieder „zum ersten Mal“ dran, und genau das ist gewollt.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use crate::ereignis::{Ereignis, NeueNachricht};
use crate::kern::{Kern, zerlege};

/// Das Gedächtnis dieses Laufs für `NeuePost`.
#[derive(Default)]
pub(crate) struct Postbuch {
    /// Der Eingang je Konto, wie `Kern::ordner` ihn zuletzt gesehen hat. Bei
    /// JMAP ist der Pfad eine Mailbox-Id; den Eingang erkennt man dort nur
    /// an der Rolle, und die steht nicht in der Datenbank.
    eingaenge: Mutex<HashMap<String, String>>,
    /// Ordner, die seit dem Start schon einmal abgeglichen wurden.
    abgeglichen: Mutex<HashSet<String>>,
    /// Message-IDs, die dieses Programm selbst in einen Eingang verschoben
    /// hat und deren Ankunft deshalb nicht klingeln soll. Ein Eintrag gilt
    /// einmal.
    selbst_eingeraeumt: Mutex<HashSet<String>>,
    /// Der Gesendet-Ordner je Konto, wie `Kern::ordner` ihn zuletzt gesehen
    /// hat. Aus ihm kommen die eigenen Antworten eines Gesprächs.
    gesendete: Mutex<HashMap<String, String>>,
}

impl Postbuch {
    pub(crate) fn eingang_merken(&self, konto_id: &str, ordner_id: &str) {
        if let Ok(mut eingaenge) = self.eingaenge.lock() {
            eingaenge.insert(konto_id.to_owned(), ordner_id.to_owned());
        }
    }

    pub(crate) fn gesendet_merken(&self, konto_id: &str, ordner_id: &str) {
        if let Ok(mut gesendete) = self.gesendete.lock() {
            gesendete.insert(konto_id.to_owned(), ordner_id.to_owned());
        }
    }

    /// Der Gesendet-Ordner eines Kontos, falls die Ordnerliste ihn schon
    /// genannt hat.
    pub(crate) fn gesendet(&self, konto_id: &str) -> Option<String> {
        self.gesendete
            .lock()
            .ok()
            .and_then(|gesendete| gesendete.get(konto_id).cloned())
    }

    /// Der Eingang: gemerkt aus der Ordnerliste, sonst — bei IMAP ohne
    /// Ordnerliste — der Pfad `INBOX`, den RFC 3501 festlegt.
    pub(crate) fn ist_eingang(&self, ordner_id: &str) -> bool {
        let gemerkt = self
            .eingaenge
            .lock()
            .map(|eingaenge| eingaenge.values().any(|eingang| eingang == ordner_id))
            .unwrap_or(false);
        gemerkt
            || zerlege(ordner_id)
                .map(|(_, pfad)| pfad.eq_ignore_ascii_case("INBOX"))
                .unwrap_or(false)
    }

    /// Ob dies der erste Abgleich des Ordners seit dem Start ist. Merkt ihn
    /// sich dabei: Der zweite Aufruf sagt `false`.
    fn erster_abgleich(&self, ordner_id: &str) -> bool {
        self.abgeglichen
            .lock()
            .map(|mut abgeglichen| abgeglichen.insert(ordner_id.to_owned()))
            .unwrap_or(true)
    }

    pub(crate) fn selbst_eingeraeumt(&self, message_ids: &[String]) {
        if let Ok(mut gemerkt) = self.selbst_eingeraeumt.lock() {
            gemerkt.extend(message_ids.iter().map(|id| saeubern(id)));
        }
    }

    fn war_selbst_eingeraeumt(&self, message_id: &str) -> bool {
        self.selbst_eingeraeumt
            .lock()
            .map(|mut gemerkt| gemerkt.remove(&saeubern(message_id)))
            .unwrap_or(false)
    }
}

/// Message-IDs stehen mal mit, mal ohne spitze Klammern.
fn saeubern(message_id: &str) -> String {
    message_id
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_owned()
}

impl Kern {
    /// Nach einem erfolgreichen Abgleich: meldet `NeuePost`, wenn etwas davon
    /// wirklich neue Post ist (siehe oben). Muss bei JEDEM Abgleich gerufen
    /// werden, auch ohne Neues — sonst gälte der nächste noch als erster.
    pub(crate) fn neue_post_melden(
        &self,
        konto_id: &str,
        ordner_id: &str,
        neu_ungelesen: Vec<NeueNachricht>,
    ) {
        let erstmals = self.postbuch.erster_abgleich(ordner_id);
        if erstmals || neu_ungelesen.is_empty() || !self.postbuch.ist_eingang(ordner_id) {
            return;
        }

        let nachrichten: Vec<NeueNachricht> = {
            let Ok(speicher) = self.speicher() else {
                return;
            };
            neu_ungelesen
                .into_iter()
                .filter(|neu| {
                    let anderswo = speicher
                        .message_id_elsewhere(&neu.nachricht_id)
                        .unwrap_or(false);
                    let selbst = speicher
                        .message_id_of(&neu.nachricht_id)
                        .ok()
                        .flatten()
                        .is_some_and(|id| self.postbuch.war_selbst_eingeraeumt(&id));
                    !anderswo && !selbst
                })
                .collect()
        };
        if nachrichten.is_empty() {
            return;
        }

        tracing::debug!(%ordner_id, anzahl = nachrichten.len(), "neue Post");
        self.hoerer.hoere(Ereignis::NeuePost {
            konto_id: konto_id.to_owned(),
            ordner_id: ordner_id.to_owned(),
            nachrichten,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mail_proto::{Changes, Flag, Headers, Page, SyncState};

    use super::*;
    use crate::konto::{Anmeldeart, Kontoentwurf, Protokoll, Verbindungsdaten, Verschluesselung};
    use crate::{Einrichtung, EreignisHoerer, Ergebnis, Tresor};

    #[derive(Default)]
    struct Taschentresor(Mutex<HashMap<String, String>>);

    impl Tresor for Taschentresor {
        fn lies(&self, kennung: String) -> Ergebnis<Option<String>> {
            Ok(self.0.lock().unwrap().get(&kennung).cloned())
        }
        fn schreib(&self, kennung: String, geheimnis: String) -> Ergebnis<()> {
            self.0.lock().unwrap().insert(kennung, geheimnis);
            Ok(())
        }
        fn loesche(&self, kennung: String) -> Ergebnis<()> {
            self.0.lock().unwrap().remove(&kennung);
            Ok(())
        }
    }

    /// Hört mit und gibt je `NeuePost` die Betreffs heraus.
    #[derive(Default)]
    struct Ohr(Mutex<Vec<Ereignis>>);

    impl EreignisHoerer for Ohr {
        fn hoere(&self, ereignis: Ereignis) {
            self.0.lock().unwrap().push(ereignis);
        }
    }

    impl Ohr {
        /// Die Betreffs je `NeuePost` seit dem letzten Aufruf.
        fn neue_post(&self) -> Vec<Vec<String>> {
            std::mem::take(&mut *self.0.lock().unwrap())
                .into_iter()
                .filter_map(|ereignis| match ereignis {
                    Ereignis::NeuePost { nachrichten, .. } => {
                        Some(nachrichten.into_iter().map(|neu| neu.betreff).collect())
                    }
                    _ => None,
                })
                .collect()
        }
    }

    /// Ein Postfach im Speicher, mit Eingang und Archiv (SPECIAL-USE).
    /// `jmap_art`: Der Änderungsweg liefert jede Nachricht mit Kopfzeilen,
    /// auch die bloss geänderten — so wie JMAP `Email/changes` + `get`.
    #[derive(Default)]
    struct Probepostfach {
        uidvalidity: Mutex<u32>,
        ordner: Mutex<HashMap<String, Vec<Headers>>>,
        jmap_art: bool,
    }

    impl Probepostfach {
        fn einwerfen(&self, pfad: &str, kennung: &str, betreff: &str, flaggen: Vec<Flag>) {
            self.ordner
                .lock()
                .unwrap()
                .entry(pfad.to_owned())
                .or_default()
                .push(Headers {
                    id: kennung.into(),
                    message_id: Some(format!("<{betreff}@beispiel.de>")),
                    in_reply_to: None,
                    references: Vec::new(),
                    subject: betreff.into(),
                    from_name: None,
                    from: "kunde@beispiel.de".into(),
                    to: Vec::new(),
                    cc: Vec::new(),
                    sent_at: 1_765_706_400_000,
                    size: 100,
                    flags: flaggen,
                });
        }

        fn flagge(&self, pfad: &str, kennung: &str, flagge: Flag) {
            let mut ordner = self.ordner.lock().unwrap();
            for kopf in ordner.get_mut(pfad).into_iter().flatten() {
                if kopf.id == kennung {
                    kopf.flags.push(flagge.clone());
                }
            }
        }

        fn stand(&self, kopfzeilen: &[Headers]) -> SyncState {
            let hoechste = kopfzeilen
                .iter()
                .filter_map(|kopf| kopf.id.parse::<u32>().ok())
                .max()
                .unwrap_or(0);
            SyncState {
                uidvalidity: Some(*self.uidvalidity.lock().unwrap()),
                uidnext: Some(hoechste + 1),
                count: Some(kopfzeilen.len() as u32),
                highestmodseq: None,
                state: None,
            }
        }
    }

    fn ordner(pfad: &str, rolle: Option<&str>) -> mail_proto::Folder {
        mail_proto::Folder {
            path: pfad.into(),
            name: pfad.into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: rolle.map(Into::into),
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[async_trait::async_trait]
    impl mail_proto::AccountBackend for Probepostfach {
        async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
            Ok(vec![
                ordner("INBOX", None),
                ordner("Archiv", Some("archive")),
            ])
        }
        async fn headers(
            &self,
            pfad: &str,
            _marke: Option<&str>,
            _anzahl: u32,
        ) -> mail_proto::Result<Page> {
            let kopfzeilen = self
                .ordner
                .lock()
                .unwrap()
                .get(pfad)
                .cloned()
                .unwrap_or_default();
            let stand = self.stand(&kopfzeilen);
            Ok(Page {
                headers: kopfzeilen,
                next_cursor: None,
                uidvalidity: stand.uidvalidity,
                sync_state: Some(stand),
            })
        }
        async fn changes(
            &self,
            pfad: &str,
            stand: &SyncState,
            bekannte: &[String],
        ) -> mail_proto::Result<Option<Changes>> {
            if stand.uidvalidity != Some(*self.uidvalidity.lock().unwrap()) {
                return Ok(None);
            }
            let alle = self
                .ordner
                .lock()
                .unwrap()
                .get(pfad)
                .cloned()
                .unwrap_or_default();
            let bekannt = |kopf: &Headers| bekannte.contains(&kopf.id);
            Ok(Some(Changes {
                headers: alle
                    .iter()
                    .filter(|kopf| self.jmap_art || !bekannt(kopf))
                    .cloned()
                    .collect(),
                flags: alle
                    .iter()
                    .filter(|kopf| bekannt(kopf))
                    .map(|kopf| (kopf.id.clone(), kopf.flags.clone()))
                    .collect(),
                removed: bekannte
                    .iter()
                    .filter(|kennung| !alle.iter().any(|kopf| &kopf.id == *kennung))
                    .cloned()
                    .collect(),
                sync_state: self.stand(&alle),
            }))
        }
        async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn set_flags(
            &self,
            _: &str,
            _: &str,
            _: &[Flag],
            _: &[Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn move_message(&self, _: &str, _: &str, _: &str) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn append(
            &self,
            _: &str,
            _: &[u8],
            _: i64,
            _: &[Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn find_by_message_id(
            &self,
            _: &str,
            _: &str,
        ) -> mail_proto::Result<mail_proto::Lookup> {
            Ok(mail_proto::Lookup::Absent)
        }
        async fn delete_permanently(
            &self,
            _: &str,
            _: &mail_proto::Location,
        ) -> mail_proto::Result<bool> {
            Ok(true)
        }
        async fn create_drafts_folder(&self) -> mail_proto::Result<String> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
    }

    struct Aufbau {
        kern: Arc<Kern>,
        ohr: Arc<Ohr>,
        postfach: Arc<Probepostfach>,
        konto: String,
        _verzeichnis: tempfile::TempDir,
    }

    impl Aufbau {
        async fn neu(jmap_art: bool) -> Self {
            let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
            let ohr = Arc::new(Ohr::default());
            let kern = Kern::neu(
                Einrichtung {
                    datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
                },
                Arc::new(Taschentresor::default()),
                ohr.clone(),
            )
            .expect("Kern");
            let konto = kern
                .konto_anlegen(Kontoentwurf {
                    absendername: None,
                    beschriftung: "Arbeit".into(),
                    adresse: "post@beispiel.de".into(),
                    protokoll: Protokoll::Imap,
                    verbindung: Verbindungsdaten {
                        host: "mail.beispiel.de".into(),
                        port: 993,
                        benutzer: "post@beispiel.de".into(),
                        verschluesselung: Verschluesselung::Tls,
                        anmeldeart: Anmeldeart::Passwort,
                        anbieter: None,
                        jmap_sitzung: None,
                        smtp_host: None,
                        smtp_port: None,
                    },
                    geheimnis: "x".into(),
                })
                .await
                .expect("anlegen");
            let postfach = Arc::new(Probepostfach {
                uidvalidity: Mutex::new(7),
                jmap_art,
                ..Probepostfach::default()
            });
            kern.gemerkte_backends()
                .expect("Verbindungen")
                .insert(konto.clone(), postfach.clone());
            Self {
                kern,
                ohr,
                postfach,
                konto,
                _verzeichnis: verzeichnis,
            }
        }

        async fn abgleichen(&self, pfad: &str) -> Vec<Vec<String>> {
            self.kern
                .abgleichen(format!("{}/{pfad}", self.konto))
                .await
                .expect("abgleichen");
            self.ohr.neue_post()
        }
    }

    /// Der erste Abgleich bringt den Altbestand — still. Was danach kommt,
    /// meldet sich, einmal.
    #[tokio::test]
    async fn erstabgleich_still_danach_neue_post() {
        for jmap_art in [false, true] {
            let probe = Aufbau::neu(jmap_art).await;
            probe.postfach.einwerfen("INBOX", "1", "Alt eins", vec![]);
            probe.postfach.einwerfen("INBOX", "2", "Alt zwei", vec![]);

            assert!(probe.abgleichen("INBOX").await.is_empty(), "Altbestand");

            probe.postfach.einwerfen("INBOX", "3", "Angebot", vec![]);
            assert_eq!(probe.abgleichen("INBOX").await, [["Angebot"]], "{jmap_art}");
            assert!(
                probe.abgleichen("INBOX").await.is_empty(),
                "einmal, nicht bei jedem Takt"
            );
        }
    }

    /// Ein frisches Konto mit vollem Eingang: Auch der Bestand, der beim
    /// ersten Mal ankommt, ist keine neue Post.
    #[tokio::test]
    async fn neues_konto_klingelt_nicht_fuer_seinen_bestand() {
        let probe = Aufbau::neu(false).await;
        for nummer in 1..=50 {
            probe.postfach.einwerfen(
                "INBOX",
                &nummer.to_string(),
                &format!("Bestand {nummer}"),
                vec![],
            );
        }
        assert!(probe.abgleichen("INBOX").await.is_empty());
    }

    /// Gelesen oder markiert auf einem anderen Gerät ändert nur Flaggen.
    /// Gegenprobe im selben Aufbau: Eine echte neue Mail meldet sich.
    #[tokio::test]
    async fn gelesen_und_flagge_von_anderswo_klingeln_nicht() {
        for jmap_art in [false, true] {
            let probe = Aufbau::neu(jmap_art).await;
            probe.postfach.einwerfen("INBOX", "1", "Eins", vec![]);
            probe.postfach.einwerfen("INBOX", "2", "Zwei", vec![]);
            probe.abgleichen("INBOX").await;

            probe.postfach.flagge("INBOX", "1", Flag::Seen);
            assert!(
                probe.abgleichen("INBOX").await.is_empty(),
                "gelesen, {jmap_art}"
            );
            probe.postfach.flagge("INBOX", "2", Flag::Flagged);
            assert!(
                probe.abgleichen("INBOX").await.is_empty(),
                "markiert, {jmap_art}"
            );

            probe.postfach.einwerfen("INBOX", "3", "Drei", vec![]);
            assert_eq!(probe.abgleichen("INBOX").await, [["Drei"]], "{jmap_art}");
        }
    }

    /// Schon gelesen angekommen (am Telefon geöffnet, bevor hier
    /// abgeglichen wurde): nichts. Mehrere neue: eine Meldung mit allen.
    #[tokio::test]
    async fn schon_gelesen_still_mehrere_zusammen() {
        let probe = Aufbau::neu(false).await;
        probe.abgleichen("INBOX").await;

        probe
            .postfach
            .einwerfen("INBOX", "1", "Gelesen", vec![Flag::Seen]);
        assert!(probe.abgleichen("INBOX").await.is_empty());

        probe.postfach.einwerfen("INBOX", "2", "A", vec![]);
        probe.postfach.einwerfen("INBOX", "3", "B", vec![]);
        probe.postfach.einwerfen("INBOX", "4", "C", vec![]);
        assert_eq!(probe.abgleichen("INBOX").await, [["A", "B", "C"]]);
    }

    /// Nur der Eingang klingelt — Gegenprobe im selben Aufbau.
    #[tokio::test]
    async fn andere_ordner_klingeln_nicht() {
        let probe = Aufbau::neu(false).await;
        probe
            .kern
            .ordner(probe.konto.clone())
            .await
            .expect("Ordner");
        probe.abgleichen("Archiv").await;
        probe.abgleichen("INBOX").await;

        probe.postfach.einwerfen("Archiv", "1", "Abgelegt", vec![]);
        probe.postfach.einwerfen("INBOX", "1", "Angekommen", vec![]);
        assert!(probe.abgleichen("Archiv").await.is_empty());
        assert_eq!(probe.abgleichen("INBOX").await, [["Angekommen"]]);
    }

    /// Der Server baut den Eingang neu auf: alles unbekannt, nichts neu.
    #[tokio::test]
    async fn neue_uidvalidity_klingelt_nicht() {
        let probe = Aufbau::neu(false).await;
        probe.postfach.einwerfen("INBOX", "1", "Eins", vec![]);
        probe.abgleichen("INBOX").await;

        *probe.postfach.uidvalidity.lock().unwrap() = 8;
        probe.postfach.einwerfen("INBOX", "2", "Zwei", vec![]);
        assert!(probe.abgleichen("INBOX").await.is_empty());

        probe.postfach.einwerfen("INBOX", "3", "Drei", vec![]);
        assert_eq!(probe.abgleichen("INBOX").await, [["Drei"]], "danach wieder");
    }

    /// Selbst zurückgeholt (Rückgängig nach dem Archivieren) oder von einem
    /// anderen Gerät aus einem bekannten Ordner zurückgeschoben: keine neue
    /// Post. Die dritte, wirklich neue, schon.
    #[tokio::test]
    async fn zurueckgeschobenes_klingelt_nicht() {
        let probe = Aufbau::neu(false).await;
        probe.postfach.einwerfen("Archiv", "1", "Abgelegt", vec![]);
        probe.abgleichen("Archiv").await;
        probe.abgleichen("INBOX").await;

        // Das andere Gerät schiebt „Abgelegt“ zurück; dieses hier holt
        // „Rueckgaengig“ selbst zurück.
        probe
            .kern
            .postbuch
            .selbst_eingeraeumt(&["<Rueckgaengig@beispiel.de>".to_owned()]);
        probe.postfach.einwerfen("INBOX", "5", "Abgelegt", vec![]);
        probe
            .postfach
            .einwerfen("INBOX", "6", "Rueckgaengig", vec![]);
        probe
            .postfach
            .einwerfen("INBOX", "7", "Wirklich neu", vec![]);

        assert_eq!(probe.abgleichen("INBOX").await, [["Wirklich neu"]]);
    }

    #[test]
    fn eingang_ist_inbox_oder_gemerkt() {
        let buch = Postbuch::default();
        assert!(buch.ist_eingang("k1/INBOX"));
        assert!(buch.ist_eingang("k1/inbox"));
        assert!(!buch.ist_eingang("k1/Mb7"));
        buch.eingang_merken("k1", "k1/Mb7");
        assert!(buch.ist_eingang("k1/Mb7"));
        assert!(!buch.ist_eingang("k2/Mb7"));
    }

    #[test]
    fn erster_abgleich_nur_einmal() {
        let buch = Postbuch::default();
        assert!(buch.erster_abgleich("k1/INBOX"));
        assert!(!buch.erster_abgleich("k1/INBOX"));
        assert!(buch.erster_abgleich("k1/Archiv"));
    }

    #[test]
    fn selbst_eingeraeumt_gilt_einmal_und_ohne_klammern() {
        let buch = Postbuch::default();
        buch.selbst_eingeraeumt(&["<a@b>".to_owned()]);
        assert!(buch.war_selbst_eingeraeumt("a@b"));
        assert!(!buch.war_selbst_eingeraeumt("a@b"));
    }
}
