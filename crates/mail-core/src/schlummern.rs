//! Schlummern: ein Gespräch aus dem Weg räumen, bis es wieder dran ist.
//!
//! **Wo der Zustand lebt.** Beim Server, damit jedes Gerät ihn sieht: Die
//! Nachrichten liegen im Ordner „Schlummern" und tragen das Schlüsselwort
//! `$schlummer-<unixsekunden>`. Andere Programme sehen ein Gespräch, das
//! nicht mehr im Eingang steht, und einen Ordner, der sagt, warum. Jedes
//! Gerät mit diesem Kern liest die Weckzeit aus dem Schlüsselwort — und das
//! Gerät, das gerade läuft, weckt für alle. Ein Telefon muss dafür nicht im
//! Hintergrund wach sein.
//!
//! **Server ohne eigene Schlüsselwörter** (bei IMAP fehlt `\*` in
//! PERMANENTFLAGS, Exchange meist): Das Gespräch zieht trotzdem nach
//! „Schlummern", die Zeit aber steht nur auf diesem Gerät. Ein anderes
//! Gerät sieht es dort liegen und lässt es liegen — es rät keine Zeit.
//!
//! Auf dem Gerät liegt eine Kopie (`schlummernd`, Wanderung 007): Der Wecker
//! muss ohne Netz wissen, was fällig ist, und die Gesprächsliste stellt ein
//! geweckte Gespräch nach oben, obwohl ein Umzug das Datum der Mail behält.
//!
//! **Wecken** heißt: per Message-ID im Ordner „Schlummern" finden,
//! Schlüsselwort weg, die neueste Nachricht wieder ungelesen, zurück in den
//! Eingang. Als Auftrag in der Warteschlange — ohne Netz geht nichts
//! verloren, und weckt ein anderes Gerät zuerst, findet dieses nichts mehr.
//!
//! Das ist eine eigene Fähigkeit dieser App, keine Übernahme von anderswo.

use std::collections::HashMap;

use crate::ansicht::Ordnerrolle;
use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{Kern, jetzt_ms, rolle, zerlege};
use crate::ziehen::{Verschiebung, auftrag_text, speicherfehler};

/// Der Name des Ordners beim Server. ASCII, damit IMAP kein modifiziertes
/// UTF-7 braucht, und deutsch wie der Rest der App.
pub const SCHLUMMER_ORDNER: &str = "Schlummern";

/// Wie oft ein Gerät beim Server nachsieht, ob ein anderes etwas
/// geschlummert hat. Das eigene Wecken braucht kein Netz und läuft bei
/// jedem Abgleich.
const FREMDES_ALLE_MS: i64 = 5 * 60 * 1000;

/// Ist das der Schlummern-Ordner? Über den Namen, denn eine Rolle dafür
/// kennt weder IMAP noch JMAP. Auch unterhalb des Eingangs
/// („INBOX.Schlummern"), wo manche Server eigene Ordner verlangen.
pub(crate) fn ist_schlummer_ordner(ordner: &mail_proto::Ordner) -> bool {
    ordner.name.eq_ignore_ascii_case(SCHLUMMER_ORDNER)
        || ordner
            .pfad
            .rsplit(['/', '.'])
            .next()
            .is_some_and(|letzter| letzter.eq_ignore_ascii_case(SCHLUMMER_ORDNER))
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Nimmt Gespräche aus `ordner_id` bis `bis` (Unix-Millisekunden) aus dem
    /// Weg. Legt den Ordner „Schlummern" beim Server an, falls er fehlt.
    ///
    /// Die Antwort ist eine Quittung wie beim Verschieben:
    /// `verschieben_rueckgaengig` hebt das Schlummern wieder auf.
    pub async fn schlummern(
        &self,
        ordner_id: String,
        thread_ids: Vec<String>,
        bis: i64,
    ) -> Ergebnis<Verschiebung> {
        let (konto_id, _) = zerlege(&ordner_id)?;
        // Auf volle Sekunden: So genau trägt das Schlüsselwort die Zeit, und
        // alle Geräte sollen dieselbe sehen.
        let bis = bis.div_euclid(1000) * 1000;
        if bis <= jetzt_ms() {
            return Err(Fehler::Eingabe {
                grund: "Dieser Zeitpunkt ist schon vorbei.".to_owned(),
            });
        }

        let backend = self.backend(&konto_id)?;
        let ordner = backend.ordner().await?;
        let pfad = match ordner.iter().find(|o| ist_schlummer_ordner(o)) {
            Some(gefunden) => gefunden.pfad.clone(),
            None => backend
                .ordner_sicherstellen(SCHLUMMER_ORDNER)
                .await
                .map_err(|fehler| Fehler::Eingabe {
                    grund: format!(
                        "Der Ordner „{SCHLUMMER_ORDNER}“ ließ sich nicht anlegen: {fehler}"
                    ),
                })?,
        };
        let schlummer_id = format!("{konto_id}/{pfad}");
        let schon_dort = schlummer_id == ordner_id;

        // Das Wort muss die Quelle annehmen (dort wird es gesetzt) und
        // „Schlummern" behalten (dorthin zieht es mit). Sonst: trotzdem
        // verschieben, die Zeit aber nur hier — ein Wort, das der Server
        // still verwirft, wäre eine Weckzeit, die es nirgends gibt.
        let (_, quelle) = zerlege(&ordner_id)?;
        let mut am_server = true;
        for pruefen in [quelle.as_str(), pfad.as_str()] {
            match backend.eigene_schluesselwoerter(pruefen).await {
                Ok(true) => {}
                Ok(false) => am_server = false,
                Err(fehler) => {
                    tracing::warn!(%fehler, "PERMANENTFLAGS nicht lesbar — Zeit nur lokal");
                    am_server = false;
                }
            }
            if !am_server || schon_dort {
                break;
            }
        }
        let wort = if am_server {
            mail_store::schluesselwort_fuer(bis)
        } else {
            tracing::info!("der Server behält keine eigenen Schlüsselwörter — Weckzeit nur lokal");
            String::new()
        };

        let mut quittung = Verschiebung {
            von_ordner_id: ordner_id.clone(),
            nach_ordner_id: schlummer_id.clone(),
            gespraeche: 0,
            message_ids: Vec::new(),
            ohne_kennung: 0,
            schluesselwort: Some(wort.clone()).filter(|wort| !wort.is_empty()),
            geschlummert: true,
        };

        {
            let speicher = self.speicher()?;

            // Erst prüfen, dann ändern: Eine Nachricht ohne Message-ID
            // fände niemand wieder, sie bliebe in „Schlummern" liegen.
            let mut gespraeche = Vec::new();
            for thread_id in &thread_ids {
                let nachrichten = speicher
                    .nachrichten_im_thread(&ordner_id, thread_id)
                    .map_err(speicherfehler)?;
                if nachrichten
                    .iter()
                    .any(|n| n.message_id.as_deref().is_none_or(str::is_empty))
                {
                    return Err(Fehler::Eingabe {
                        grund: "In diesem Gespräch ist eine Nachricht ohne Message-ID — \
                                sie fände nach dem Schlummern niemand wieder."
                            .to_owned(),
                    });
                }
                if !nachrichten.is_empty() {
                    gespraeche.push((thread_id.clone(), nachrichten));
                }
            }

            for (thread_id, nachrichten) in gespraeche {
                quittung.gespraeche += 1;
                for nachricht in nachrichten {
                    let message_id = nachricht.message_id.clone().unwrap_or_default();
                    let alt = speicher
                        .schlummer_eintrag(&konto_id, &message_id)
                        .map_err(speicherfehler)?;

                    // Erneut geschlummert: das alte Wort muss weg, sonst
                    // trägt die Nachricht zwei Zeiten.
                    if let Some(alt) = alt
                        .filter(|alt| !alt.schluesselwort.is_empty() && alt.schluesselwort != wort)
                    {
                        let weg = mail_sync::AusstehendeOperation::FlaggeSetzen {
                            nachricht_id: nachricht.id.clone(),
                            flagge: alt.schluesselwort,
                            gesetzt: false,
                        };
                        speicher
                            .auftrag_anlegen(&konto_id, "flagge", &auftrag_text(&weg)?)
                            .map_err(speicherfehler)?;
                    }
                    if !wort.is_empty() {
                        let setzen = mail_sync::AusstehendeOperation::FlaggeSetzen {
                            nachricht_id: nachricht.id.clone(),
                            flagge: wort.clone(),
                            gesetzt: true,
                        };
                        speicher
                            .auftrag_anlegen(&konto_id, "flagge", &auftrag_text(&setzen)?)
                            .map_err(speicherfehler)?;
                    }

                    if !schon_dort {
                        let umzug = mail_sync::AusstehendeOperation::Verschieben {
                            nachricht_id: nachricht.id.clone(),
                            nach_ordner_id: schlummer_id.clone(),
                        };
                        speicher
                            .auftrag_anlegen(&konto_id, "verschieben", &auftrag_text(&umzug)?)
                            .map_err(speicherfehler)?;
                        speicher
                            .nachricht_vergessen(&nachricht.id)
                            .map_err(speicherfehler)?;
                    }

                    speicher
                        .schlummern_merken(&mail_store::Schlummerzeile {
                            konto_id: konto_id.clone(),
                            message_id: message_id.clone(),
                            thread_schluessel: thread_id.clone(),
                            bis,
                            schluesselwort: wort.clone(),
                            geweckt_am: None,
                        })
                        .map_err(speicherfehler)?;
                    quittung.message_ids.push(message_id);
                }
            }
        }

        if quittung.gespraeche == 0 {
            return Err(Fehler::NichtGefunden {
                was: "Gespräche zum Schlummern".to_owned(),
            });
        }

        if let Err(fehler) = self.warteschlange_abarbeiten(konto_id).await {
            tracing::debug!(%fehler, "Warteschlange noch nicht leer");
        }
        // Damit „Schlummern" in der Seitenleiste gleich zeigt, was dort liegt.
        if let Err(fehler) = self.abgleichen(schlummer_id).await {
            tracing::debug!(%fehler, "Abgleich von Schlummern");
        }
        Ok(quittung)
    }

    /// Weckt, was fällig ist, und gibt zurück, wie viele Gespräche es waren.
    ///
    /// Billig, wenn nichts fällig ist: dann ohne Netz. Alle fünf Minuten
    /// sieht es zusätzlich beim Server nach, ob ein anderes Gerät etwas
    /// geschlummert hat. Der Beobachter ruft das bei jedem Abgleich; eine
    /// Plattform ohne Beobachter (Telefon im Hintergrund) ruft es selbst.
    pub async fn schlummer_wecken(&self, konto_id: String) -> Ergebnis<u32> {
        let jetzt = jetzt_ms();

        let nachsehen = {
            let mut blick = self.schlummer_blick.lock().map_err(speicherfehler)?;
            let faellig = blick
                .get(&konto_id)
                .is_none_or(|zuletzt| jetzt - zuletzt >= FREMDES_ALLE_MS);
            if faellig {
                blick.insert(konto_id.clone(), jetzt);
            }
            faellig
        };

        let mut ordner = None;
        if nachsehen {
            let liste = self.backend(&konto_id)?.ordner().await?;
            if let Some(schlummer) = liste.iter().find(|o| ist_schlummer_ordner(o)) {
                let schlummer_id = format!("{konto_id}/{}", schlummer.pfad);
                self.abgleichen(schlummer_id.clone()).await?;
                let neu = self
                    .speicher()?
                    .schlummer_aus_ordner_uebernehmen(&konto_id, &schlummer_id)
                    .map_err(speicherfehler)?;
                if neu > 0 {
                    tracing::info!(neu, "geschlummert von einem anderen Gerät");
                }
            }
            ordner = Some(liste);
        }

        let faellig = {
            let speicher = self.speicher()?;
            speicher
                .schlummer_aufraeumen(jetzt)
                .map_err(speicherfehler)?;
            speicher
                .schlummer_faellig(&konto_id, jetzt)
                .map_err(speicherfehler)?
        };
        if faellig.is_empty() {
            return Ok(0);
        }

        let ordner = match ordner {
            Some(liste) => liste,
            None => self.backend(&konto_id)?.ordner().await?,
        };
        let eingang = ordner
            .iter()
            .find(|o| rolle(o) == Ordnerrolle::Eingang)
            .map(|o| format!("{konto_id}/{}", o.pfad))
            .ok_or_else(|| Fehler::NichtGefunden {
                was: "Eingang".to_owned(),
            })?;
        let schlummer_id = ordner
            .iter()
            .find(|o| ist_schlummer_ordner(o))
            .map(|o| format!("{konto_id}/{}", o.pfad));

        // Ungelesen wird nur die neueste Nachricht je Gespräch. Wären es
        // alle, bliebe das Gespräch fett, nachdem man es gelesen hat — die
        // älteren sind zugeklappt, und gelesen ist nur, was aufgeklappt wurde.
        let neueste: HashMap<String, String> = match &schlummer_id {
            Some(schlummer_id) => self
                .speicher()?
                .neueste_je_thread(schlummer_id, &faellig)
                .map_err(speicherfehler)?,
            None => HashMap::new(),
        };

        let mut gespraeche = std::collections::HashSet::new();
        {
            let speicher = self.speicher()?;
            for eintrag in &faellig {
                gespraeche.insert(eintrag.thread_schluessel.clone());
                if let Some(schlummer_id) = &schlummer_id {
                    let ungelesen = neueste
                        .get(&eintrag.thread_schluessel)
                        .is_none_or(|neueste| *neueste == eintrag.message_id);
                    let auftrag = mail_sync::AusstehendeOperation::Zurueckholen {
                        message_id: eintrag.message_id.clone(),
                        von_ordner_id: schlummer_id.clone(),
                        nach_ordner_id: eingang.clone(),
                        ungelesen,
                        schluesselwort_weg: Some(eintrag.schluesselwort.clone())
                            .filter(|wort| !wort.is_empty()),
                    };
                    speicher
                        .auftrag_anlegen(&konto_id, "zurueckholen", &auftrag_text(&auftrag)?)
                        .map_err(speicherfehler)?;
                    speicher
                        .nachrichten_mit_message_id_vergessen(schlummer_id, &eintrag.message_id)
                        .map_err(speicherfehler)?;
                }
                speicher
                    .schlummer_geweckt(&konto_id, &eintrag.message_id, jetzt)
                    .map_err(speicherfehler)?;
            }
        }

        let konto_id_kopie = konto_id.clone();
        if let Err(fehler) = self.warteschlange_abarbeiten(konto_id).await {
            tracing::debug!(%fehler, "Warteschlange noch nicht leer");
        }
        if let Err(fehler) = self.abgleichen(eingang).await {
            tracing::debug!(%fehler, "Abgleich des Eingangs nach dem Wecken");
        }
        if let Some(schlummer_id) = schlummer_id {
            if let Err(fehler) = self.abgleichen(schlummer_id.clone()).await {
                tracing::debug!(%fehler, "Abgleich von Schlummern nach dem Wecken");
            }
            // Die Zeilen dort sind lokal schon weg, bevor der Abgleich läuft —
            // der meldet deshalb „nichts geändert". Wer den Ordner gerade
            // ansieht, muss es trotzdem erfahren.
            self.hoerer
                .hoere(crate::ereignis::Ereignis::AbgleichFertig {
                    konto_id: konto_id_kopie.clone(),
                    ordner_id: schlummer_id,
                    neue: 0,
                    geaendert: true,
                });
        }

        tracing::info!(gespraeche = gespraeche.len(), "geweckt");
        Ok(gespraeche.len() as u32)
    }

    /// Wann das nächste Gespräch dieses Kontos wiederkommt — für eine
    /// Plattform, die sich einen Wecker stellen will.
    pub async fn naechste_weckzeit(&self, konto_id: String) -> Ergebnis<Option<i64>> {
        self.speicher()?
            .naechste_weckzeit(&konto_id)
            .map_err(speicherfehler)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordner(pfad: &str, name: &str) -> mail_proto::Ordner {
        mail_proto::Ordner {
            pfad: pfad.into(),
            name: name.into(),
            trenner: '/',
            gesamt: 0,
            ungelesen: 0,
            rolle: None,
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[test]
    fn der_schlummer_ordner_wird_am_namen_erkannt() {
        assert!(ist_schlummer_ordner(&ordner("Schlummern", "Schlummern")));
        assert!(ist_schlummer_ordner(&ordner(
            "INBOX.Schlummern",
            "Schlummern"
        )));
        // JMAP: der Pfad ist eine Id, der Name entscheidet.
        assert!(ist_schlummer_ordner(&ordner("b7", "Schlummern")));
        assert!(!ist_schlummer_ordner(&ordner(
            "Archiv/Schlummernd",
            "Schlummernd"
        )));
        assert!(!ist_schlummer_ordner(&ordner("INBOX", "INBOX")));
    }

    use std::sync::{Arc, Mutex as StdMutex};

    use crate::ereignis::{Ereignis, EreignisHoerer};
    use crate::kern::Einrichtung;
    use crate::konto::{Anmeldeart, Kontoentwurf, Protokoll, Verbindungsdaten, Verschluesselung};
    use crate::tresor::Tresor;
    use mail_proto::{Flagge, Kontobackend};

    /// Ein Postfach im Speicher, geteilt von zwei „Geräten". `eigene` sagt,
    /// ob es eigene Schlüsselwörter behält — wenn nicht, verwirft es sie
    /// still, wie ein Server ohne `\*` in PERMANENTFLAGS.
    /// Eine Nachricht beim Server: (Pfad, Kennung, Message-ID, Flaggen).
    type Liegend = (String, String, String, Vec<Flagge>);

    struct Nachahmung {
        eigene: bool,
        bestand: StdMutex<Vec<Liegend>>,
        naechste: StdMutex<u32>,
        gesetzt: StdMutex<Vec<String>>,
    }

    impl Nachahmung {
        fn neu(eigene: bool) -> Arc<Self> {
            Arc::new(Self {
                eigene,
                bestand: StdMutex::new(vec![(
                    "INBOX".into(),
                    "1".into(),
                    "angebot@beispiel.de".into(),
                    Vec::new(),
                )]),
                naechste: StdMutex::new(2),
                gesetzt: StdMutex::new(Vec::new()),
            })
        }

        fn wo(&self) -> Vec<(String, Vec<Flagge>)> {
            self.bestand
                .lock()
                .unwrap()
                .iter()
                .map(|(pfad, _, _, flaggen)| (pfad.clone(), flaggen.clone()))
                .collect()
        }
    }

    #[async_trait::async_trait]
    impl Kontobackend for Nachahmung {
        async fn ordner(&self) -> mail_proto::Ergebnis<Vec<mail_proto::Ordner>> {
            Ok(vec![
                ordner("INBOX", "INBOX"),
                ordner("Schlummern", "Schlummern"),
            ])
        }
        async fn kopfzeilen(
            &self,
            pfad: &str,
            _marke: Option<&str>,
            _anzahl: u32,
        ) -> mail_proto::Ergebnis<mail_proto::Seite> {
            let kopfzeilen = self
                .bestand
                .lock()
                .unwrap()
                .iter()
                .filter(|(ort, ..)| ort == pfad)
                .map(|(_, kennung, message_id, flaggen)| mail_proto::Kopfzeilen {
                    kennung: kennung.clone(),
                    message_id: Some(message_id.clone()),
                    in_reply_to: None,
                    references: Vec::new(),
                    betreff: "Angebot".into(),
                    von_name: None,
                    von: "Kunde <kunde@beispiel.de>".into(),
                    an: Vec::new(),
                    kopie: Vec::new(),
                    gesendet_am: 1_000,
                    groesse: 1,
                    flaggen: flaggen.clone(),
                })
                .collect();
            Ok(mail_proto::Seite {
                kopfzeilen,
                weiter_ab: None,
                uidvalidity: Some(1),
                stand: None,
            })
        }
        async fn rohfassung(&self, _: &str, _: &str) -> mail_proto::Ergebnis<Vec<u8>> {
            Err(mail_proto::Protokollfehler::NochNichtGebaut("Test"))
        }
        async fn flaggen_setzen(
            &self,
            pfad: &str,
            kennung: &str,
            setzen: &[Flagge],
            loeschen: &[Flagge],
        ) -> mail_proto::Ergebnis<()> {
            let mut bestand = self.bestand.lock().unwrap();
            let Some((_, _, _, flaggen)) = bestand
                .iter_mut()
                .find(|(ort, nummer, ..)| ort == pfad && nummer == kennung)
            else {
                return Ok(());
            };
            for flagge in setzen {
                if let Flagge::Eigen(wort) = flagge {
                    self.gesetzt.lock().unwrap().push(wort.clone());
                    if !self.eigene {
                        continue;
                    }
                }
                flaggen.push(flagge.clone());
            }
            flaggen.retain(|flagge| !loeschen.contains(flagge));
            Ok(())
        }
        async fn verschieben(
            &self,
            von: &str,
            kennung: &str,
            nach: &str,
        ) -> mail_proto::Ergebnis<()> {
            let mut naechste = self.naechste.lock().unwrap();
            for (ort, nummer, ..) in self.bestand.lock().unwrap().iter_mut() {
                if ort == von && nummer == kennung {
                    // Wie IMAP MOVE: eine neue Kennung im Ziel.
                    *ort = nach.to_owned();
                    *nummer = naechste.to_string();
                    *naechste += 1;
                }
            }
            Ok(())
        }
        async fn anhaengen(
            &self,
            _: &str,
            _: &[u8],
            _: i64,
            _: &[Flagge],
        ) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn senden(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn nach_message_id(
            &self,
            pfad: &str,
            message_id: &str,
        ) -> mail_proto::Ergebnis<mail_proto::Fundlage> {
            Ok(mail_proto::Fundlage::aus(
                self.bestand
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(ort, _, mid, _)| ort == pfad && mid == message_id)
                    .map(|(_, kennung, ..)| mail_proto::Fundort {
                        kennung: kennung.clone(),
                        uidvalidity: Some(1),
                    })
                    .collect(),
            ))
        }
        async fn endgueltig_loeschen(
            &self,
            _: &str,
            _: &mail_proto::Fundort,
        ) -> mail_proto::Ergebnis<bool> {
            Ok(true)
        }
        async fn entwuerfe_ordner_anlegen(&self) -> mail_proto::Ergebnis<String> {
            Err(mail_proto::Protokollfehler::NochNichtGebaut("Test"))
        }
        async fn eigene_schluesselwoerter(&self, _pfad: &str) -> mail_proto::Ergebnis<bool> {
            Ok(self.eigene)
        }
    }

    #[derive(Default)]
    struct Taschentresor(StdMutex<HashMap<String, String>>);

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

    struct Taub;

    impl EreignisHoerer for Taub {
        fn hoere(&self, _ereignis: Ereignis) {}
    }

    /// Ein Gerät: eigener Kern, eigenes Verzeichnis, derselbe Server.
    async fn geraet(server: &Arc<Nachahmung>) -> (Arc<Kern>, String, tempfile::TempDir) {
        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = Kern::neu(
            Einrichtung {
                datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
            },
            Arc::new(Taschentresor::default()),
            Arc::new(Taub),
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
                geheimnis: "Streng-geheim-42".into(),
            })
            .await
            .expect("Konto");
        kern.gemerkte_backends()
            .expect("Verbindungen")
            .insert(konto.clone(), server.clone());
        (kern, konto, verzeichnis)
    }

    /// Schlummert das eine Gespräch bis in gut einer Sekunde. Nicht die
    /// gemerkte Zeit verbiegen: Der Server ist die Quelle, ein Abgleich
    /// schriebe sie zurück — zu Recht.
    async fn schlummern_bald(kern: &Kern, konto: &str) -> Verschiebung {
        let eingang = format!("{konto}/INBOX");
        kern.abgleichen(eingang.clone()).await.expect("Abgleich");
        let thread = kern
            .threads(eingang.clone(), None, 10)
            .await
            .expect("Liste")
            .zeilen[0]
            .thread_id
            .clone();
        kern.schlummern(eingang, vec![thread], jetzt_ms() + 1_100)
            .await
            .expect("schlummern")
    }

    async fn bis_es_faellig_ist() {
        tokio::time::sleep(std::time::Duration::from_millis(1_200)).await;
    }

    #[tokio::test]
    async fn ohne_eigene_schluesselwoerter_schlaeft_es_nur_hier() {
        let server = Nachahmung::neu(false);
        let (a, konto_a, _va) = geraet(&server).await;
        let (b, konto_b, _vb) = geraet(&server).await;

        let quittung = schlummern_bald(&a, &konto_a).await;
        assert!(quittung.geschlummert);
        assert_eq!(
            quittung.schluesselwort, None,
            "kein Wort, das es nicht gibt"
        );
        assert!(
            server.gesetzt.lock().unwrap().is_empty(),
            "nicht einmal versucht: {:?}",
            server.gesetzt.lock().unwrap()
        );
        assert_eq!(server.wo(), [("Schlummern".to_owned(), Vec::new())]);
        let eintrag = a
            .speicher()
            .unwrap()
            .schlummer_eintrag(&konto_a, "angebot@beispiel.de")
            .unwrap()
            .expect("die Zeit liegt hier");
        assert_eq!(eintrag.schluesselwort, "");

        // Gerät B sieht ein Gespräch in „Schlummern", aber keine Zeit — es
        // lässt es liegen, statt zu raten.
        bis_es_faellig_ist().await;
        assert_eq!(b.schlummer_wecken(konto_b.clone()).await.expect("B"), 0);
        assert_eq!(server.wo()[0].0, "Schlummern");

        // Gerät A kennt die Zeit und weckt: zurück, ungelesen.
        assert_eq!(a.schlummer_wecken(konto_a.clone()).await.expect("A"), 1);
        assert_eq!(server.wo(), [("INBOX".to_owned(), Vec::new())]);
        let seite = a
            .threads(format!("{konto_a}/INBOX"), None, 10)
            .await
            .expect("Liste");
        assert!(seite.zeilen[0].ungelesen);
        assert_eq!(seite.zeilen[0].schlummert_bis, None);

        // Und B weckt danach nichts doppelt.
        assert_eq!(b.schlummer_wecken(konto_b).await.expect("B"), 0);
    }

    #[tokio::test]
    async fn mit_eigenen_schluesselwoertern_liest_das_andere_geraet_die_zeit() {
        let server = Nachahmung::neu(true);
        let (a, konto_a, _va) = geraet(&server).await;
        let (b, konto_b, _vb) = geraet(&server).await;

        let quittung = schlummern_bald(&a, &konto_a).await;
        let wort = quittung.schluesselwort.clone().expect("Wort gesetzt");
        assert!(wort.starts_with(mail_store::SCHLUMMER_PRAEFIX));
        assert_eq!(
            server.wo(),
            [("Schlummern".to_owned(), vec![Flagge::Eigen(wort.clone())])]
        );

        // B liest die Zeit vom Server, noch bevor sie fällig ist.
        assert_eq!(b.schlummer_wecken(konto_b.clone()).await.expect("B"), 0);
        let bei_b = b
            .speicher()
            .unwrap()
            .schlummer_eintrag(&konto_b, "angebot@beispiel.de")
            .unwrap()
            .expect("B kennt die Zeit");
        assert_eq!(bei_b.schluesselwort, wort);

        // A weckt — das Wort kommt dabei weg.
        bis_es_faellig_ist().await;
        assert_eq!(a.schlummer_wecken(konto_a).await.expect("A"), 1);
        assert_eq!(server.wo(), [("INBOX".to_owned(), Vec::new())]);
    }
}
