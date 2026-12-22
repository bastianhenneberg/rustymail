//! Gespräche in einen anderen Ordner bringen — per Ziehen, für mehrere auf
//! einmal — und das wieder zurücknehmen.
//!
//! **Warum Rückgängig über die Message-ID geht.** Nach einem IMAP-`MOVE`
//! liegt die Nachricht im Ziel unter einer neuen UID. Der Server nennt sie
//! (COPYUID), aber async-imap gibt sie nicht heraus. Was die Nachricht über
//! den Umzug hinweg erkennbar hält, ist ihre Message-ID: Der Rückweg sucht
//! sie im Ziel und schiebt sie zurück. Bei JMAP bleibt die Kennung zwar
//! dieselbe, der Weg ist trotzdem derselbe — eine Regel für beide.
//!
//! **Warum der Rückweg ein Auftrag ist.** Hin und zurück laufen beide durch
//! die Warteschlange, in der Reihenfolge, in der sie entstanden. Wer offline
//! verschiebt und sofort zurücknimmt, schickt dem Server später beides — und
//! der Rückweg findet die Nachricht, weil der Hinweg vorher lief.

use crate::ansicht::{OrdnerAnsicht, Ordnerrolle};
use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{Kern, ordner_mit_rolle, zerlege};

/// Die Quittung eines Umzugs — alles, was das Zurücknehmen braucht. Die
/// Oberfläche hält sie, solange „Rückgängig" angeboten wird.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Verschiebung {
    pub von_ordner_id: String,
    pub nach_ordner_id: String,
    /// Wie viele Gespräche es waren.
    pub gespraeche: u32,
    /// Die Message-IDs der verschobenen Nachrichten.
    pub message_ids: Vec<String>,
    /// Nachrichten ohne Message-ID. Sie sind verschoben, lassen sich aber
    /// nicht zurückholen — die Oberfläche sagt das, statt so zu tun.
    pub ohne_kennung: u32,
    /// Beim Schlummern das gesetzte Schlüsselwort; sonst leer — auch dann,
    /// wenn der Server keine eigenen Schlüsselwörter behält.
    pub schluesselwort: Option<String>,
    /// Ob es ein Schlummern war. Nicht aus `schluesselwort` ablesbar: Ohne
    /// Schlüsselwort beim Server schläft das Gespräch trotzdem, nur lokal.
    pub geschlummert: bool,
}

pub(crate) fn speicherfehler(fehler: impl std::fmt::Display) -> Fehler {
    Fehler::Speicher {
        grund: fehler.to_string(),
    }
}

pub(crate) fn auftrag_text(operation: &mail_sync::AusstehendeOperation) -> Ergebnis<String> {
    serde_json::to_string(operation).map_err(|fehler| Fehler::Speicher {
        grund: format!("Auftrag nicht schreibbar: {fehler}"),
    })
}

/// Der Ordner eines Kontos, in den Archivieren, Löschen oder „Spam" ein
/// Gespräch legen — nach derselben Regel, nach der `gespraeche_wegraeumen`
/// ihn sucht: erst die Rolle, die der Server nennt, dann der Name.
///
/// Für eine Oberfläche, die eine Aktion nur anbieten will, wenn das Konto
/// sie kann. `OrdnerAnsicht::rolle` allein reicht dafür nicht: Sie kommt nur
/// aus SPECIAL-USE, und ohne das (GreenMail, viele Dovecot) wäre jedes Konto
/// ohne Archiv, obwohl der Kern seins über den Namen findet.
///
/// `ordner` sind die Ordner EINES Kontos, wie `ordner` sie liefert. Nur
/// Archiv, Papierkorb, Spam, Gesendet und Entwürfe; sonst `None`. Gmails
/// „Alle Nachrichten" (`all`) gilt als Archiv — wie beim Wegräumen.
pub fn ordner_fuer_rolle(ordner: &[OrdnerAnsicht], rolle: Ordnerrolle) -> Option<&OrdnerAnsicht> {
    let gesucht = server_rolle(&rolle)?;
    let roh: Vec<mail_proto::Ordner> = ordner
        .iter()
        .map(|ansicht| mail_proto::Ordner {
            pfad: ansicht.pfad.clone(),
            name: ansicht.beschriftung.clone(),
            trenner: '/',
            gesamt: 0,
            ungelesen: 0,
            // Die rohe Rolle des Servers zuerst: Nur sie kennt `all`.
            rolle: ansicht
                .serverrolle
                .clone()
                .or_else(|| server_rolle(&ansicht.rolle).map(str::to_owned)),
            uidvalidity: None,
            highestmodseq: None,
        })
        .collect();
    let pfad = ordner_mit_rolle(&roh, gesucht)?;
    ordner.iter().find(|ansicht| ansicht.pfad == pfad)
}

/// Die Rolle, wie der Server sie nennt (SPECIAL-USE ohne Rückstrich).
fn server_rolle(rolle: &Ordnerrolle) -> Option<&'static str> {
    match rolle {
        Ordnerrolle::Archiv => Some("archive"),
        Ordnerrolle::Papierkorb => Some("trash"),
        Ordnerrolle::Spam => Some("junk"),
        Ordnerrolle::Gesendet => Some("sent"),
        Ordnerrolle::Entwuerfe => Some("drafts"),
        Ordnerrolle::Eingang | Ordnerrolle::Schlummern | Ordnerrolle::Sonstiger => None,
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Verschiebt Gespräche aus `ordner_id` nach `nach_ordner_id` (eine
    /// Ordnerkennung desselben Kontos, wie `ordner` sie liefert).
    ///
    /// Lokal sind sie sofort weg, der Server bekommt es über die
    /// Warteschlange. Die Antwort ist die Quittung für
    /// `verschieben_rueckgaengig`.
    pub async fn gespraeche_verschieben(
        &self,
        ordner_id: String,
        thread_ids: Vec<String>,
        nach_ordner_id: String,
    ) -> Ergebnis<Verschiebung> {
        let (konto_id, _) = zerlege(&ordner_id)?;
        let (ziel_konto, _) = zerlege(&nach_ordner_id)?;
        if konto_id != ziel_konto {
            return Err(Fehler::Eingabe {
                grund: "Zwischen zwei Konten lässt sich nichts verschieben.".to_owned(),
            });
        }
        if ordner_id == nach_ordner_id {
            return Err(Fehler::Eingabe {
                grund: "Das liegt schon in diesem Ordner.".to_owned(),
            });
        }

        let mut quittung = Verschiebung {
            von_ordner_id: ordner_id.clone(),
            nach_ordner_id: nach_ordner_id.clone(),
            gespraeche: 0,
            message_ids: Vec::new(),
            ohne_kennung: 0,
            schluesselwort: None,
            geschlummert: false,
        };

        {
            let speicher = self.speicher()?;
            for thread_id in &thread_ids {
                let nachrichten = speicher
                    .nachrichten_im_thread(&ordner_id, thread_id)
                    .map_err(speicherfehler)?;
                if nachrichten.is_empty() {
                    continue;
                }
                quittung.gespraeche += 1;
                for nachricht in nachrichten {
                    let auftrag = mail_sync::AusstehendeOperation::Verschieben {
                        nachricht_id: nachricht.id.clone(),
                        nach_ordner_id: nach_ordner_id.clone(),
                    };
                    speicher
                        .auftrag_anlegen(&konto_id, "verschieben", &auftrag_text(&auftrag)?)
                        .map_err(speicherfehler)?;
                    speicher
                        .nachricht_vergessen(&nachricht.id)
                        .map_err(speicherfehler)?;
                    match nachricht.message_id {
                        Some(message_id) if !message_id.is_empty() => {
                            quittung.message_ids.push(message_id)
                        }
                        _ => quittung.ohne_kennung += 1,
                    }
                }
            }
        }

        if quittung.gespraeche == 0 {
            return Err(Fehler::NichtGefunden {
                was: "Gespräche zum Verschieben".to_owned(),
            });
        }
        // Zurück in den Eingang gezogen ist keine neue Post.
        if self.postbuch.ist_eingang(&nach_ordner_id) {
            self.postbuch.selbst_eingeraeumt(&quittung.message_ids);
        }

        // Gleich versuchen. Scheitert es, ist das kein Fehler für den
        // Aufrufer: Lokal stimmt alles, der nächste Abgleich nimmt es mit.
        if let Err(fehler) = self.warteschlange_abarbeiten(konto_id).await {
            tracing::debug!(%fehler, "Warteschlange noch nicht leer");
        }

        Ok(quittung)
    }

    /// Legt Gespräche ins Archiv oder in den Papierkorb — wie
    /// `archivieren` und `loeschen`, aber für mehrere auf einmal und mit
    /// Quittung für `verschieben_rueckgaengig`.
    ///
    /// Das Ziel sucht der Kern wie dort: erst über die Rolle, die der Server
    /// nennt, dann über den Namen. Eine Oberfläche, die nur `ordner` kennt,
    /// fände ohne SPECIAL-USE kein Archiv — und böte kein Rückgängig an.
    pub async fn gespraeche_wegraeumen(
        &self,
        ordner_id: String,
        thread_ids: Vec<String>,
        ziel: Ordnerrolle,
    ) -> Ergebnis<Verschiebung> {
        let rolle = match ziel {
            Ordnerrolle::Archiv => "archive",
            Ordnerrolle::Papierkorb => "trash",
            _ => {
                return Err(Fehler::Eingabe {
                    grund: "Wegräumen geht nur ins Archiv oder in den Papierkorb.".to_owned(),
                });
            }
        };
        let (konto_id, _) = zerlege(&ordner_id)?;
        let ordner = self.backend(&konto_id)?.ordner().await?;
        let ziel = ordner_mit_rolle(&ordner, rolle).ok_or_else(|| Fehler::NichtGefunden {
            was: format!("Ordner mit der Rolle „{rolle}“"),
        })?;
        self.gespraeche_verschieben(ordner_id, thread_ids, format!("{konto_id}/{ziel}"))
            .await
    }

    /// Nimmt einen Umzug zurück: Die Nachrichten kommen in ihren alten
    /// Ordner, gefunden über ihre Message-ID. War es ein Schlummern, ist das
    /// Schlummern damit aufgehoben.
    ///
    /// Ohne Netz liegt der Rückweg in der Warteschlange; die Nachrichten
    /// erscheinen wieder, sobald der Server erreichbar ist.
    pub async fn verschieben_rueckgaengig(&self, verschiebung: Verschiebung) -> Ergebnis<()> {
        let (konto_id, _) = zerlege(&verschiebung.von_ordner_id)?;
        // Was zurück in den Eingang kommt, ist keine neue Post.
        if self.postbuch.ist_eingang(&verschiebung.von_ordner_id) {
            self.postbuch.selbst_eingeraeumt(&verschiebung.message_ids);
        }

        {
            let speicher = self.speicher()?;
            for message_id in &verschiebung.message_ids {
                if verschiebung.geschlummert {
                    speicher
                        .schlummer_vergessen(&konto_id, message_id)
                        .map_err(speicherfehler)?;
                }
                let auftrag = mail_sync::AusstehendeOperation::Zurueckholen {
                    message_id: message_id.clone(),
                    von_ordner_id: verschiebung.nach_ordner_id.clone(),
                    nach_ordner_id: verschiebung.von_ordner_id.clone(),
                    ungelesen: false,
                    schluesselwort_weg: verschiebung.schluesselwort.clone(),
                };
                speicher
                    .auftrag_anlegen(&konto_id, "zurueckholen", &auftrag_text(&auftrag)?)
                    .map_err(speicherfehler)?;
                // Was davon schon im Ziel abgeglichen war, ist dort nicht
                // mehr — sonst stünde es kurz an beiden Stellen.
                speicher
                    .nachrichten_mit_message_id_vergessen(&verschiebung.nach_ordner_id, message_id)
                    .map_err(speicherfehler)?;
            }
        }

        if let Err(fehler) = self.warteschlange_abarbeiten(konto_id).await {
            tracing::debug!(%fehler, "Warteschlange noch nicht leer");
        }
        // Die Zurückgeholten tragen im alten Ordner neue Kennungen; der
        // Abgleich bringt sie in den Bestand.
        if let Err(fehler) = self.abgleichen(verschiebung.von_ordner_id.clone()).await {
            tracing::debug!(%fehler, "Abgleich nach Rückgängig");
        }
        Ok(())
    }
}

/// Führt einen `Zurueckholen`-Auftrag aus. Findet sich nichts, ist das ein
/// Erfolg: schon zurück, oder ein anderes Gerät war schneller.
pub(crate) async fn zurueckholen(
    backend: &dyn mail_proto::Kontobackend,
    message_id: &str,
    von_ordner_id: &str,
    nach_ordner_id: &str,
    ungelesen: bool,
    schluesselwort_weg: Option<&str>,
) -> Ergebnis<()> {
    let (_, von) = zerlege(von_ordner_id)?;
    let (_, nach) = zerlege(nach_ordner_id)?;

    for fundort in backend.nach_message_id(&von, message_id).await?.fundorte() {
        let mut weg = Vec::new();
        if ungelesen {
            weg.push(mail_proto::Flagge::Gelesen);
        }
        if let Some(wort) = schluesselwort_weg {
            weg.push(mail_proto::Flagge::Eigen(wort.to_owned()));
        }
        // Erst die Flaggen, dann der Umzug: Danach liegt sie unter einer
        // Kennung, die wir nicht kennen.
        if !weg.is_empty()
            && let Err(fehler) = backend
                .flaggen_setzen(&von, &fundort.kennung, &[], &weg)
                .await
        {
            // Ein Server ohne eigene Schlüsselwörter lehnt das ab. Dann
            // kommt die Nachricht trotzdem zurück — wichtiger als die Flagge.
            tracing::warn!(%fehler, "Flaggen beim Zurückholen");
        }
        backend.verschieben(&von, &fundort.kennung, &nach).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::konto::{Anmeldeart, Kontoentwurf, Protokoll, Verbindungsdaten, Verschluesselung};
    use crate::{Einrichtung, Ereignis, EreignisHoerer, Tresor};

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

    struct Taub;

    impl EreignisHoerer for Taub {
        fn hoere(&self, _ereignis: Ereignis) {}
    }

    /// Ein Server ohne SPECIAL-USE, wie GreenMail: Archiv und Papierkorb
    /// erkennt man nur am Namen. Merkt sich, was er verschieben sollte.
    #[derive(Default)]
    struct Namensserver {
        verschoben: Mutex<Vec<(String, String, String)>>,
    }

    fn ordner(pfad: &str) -> mail_proto::Ordner {
        mail_proto::Ordner {
            pfad: pfad.into(),
            name: pfad.into(),
            trenner: '/',
            gesamt: 0,
            ungelesen: 0,
            rolle: None,
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[async_trait::async_trait]
    impl mail_proto::Kontobackend for Namensserver {
        async fn ordner(&self) -> mail_proto::Ergebnis<Vec<mail_proto::Ordner>> {
            Ok(vec![ordner("INBOX"), ordner("Archive"), ordner("Trash")])
        }
        async fn kopfzeilen(
            &self,
            _pfad: &str,
            _marke: Option<&str>,
            _anzahl: u32,
        ) -> mail_proto::Ergebnis<mail_proto::Seite> {
            Err(mail_proto::Protokollfehler::NochNichtGebaut("Test"))
        }
        async fn rohfassung(&self, _: &str, _: &str) -> mail_proto::Ergebnis<Vec<u8>> {
            Err(mail_proto::Protokollfehler::NochNichtGebaut("Test"))
        }
        async fn flaggen_setzen(
            &self,
            _: &str,
            _: &str,
            _: &[mail_proto::Flagge],
            _: &[mail_proto::Flagge],
        ) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn verschieben(
            &self,
            von: &str,
            kennung: &str,
            nach: &str,
        ) -> mail_proto::Ergebnis<()> {
            self.verschoben
                .lock()
                .unwrap()
                .push((von.into(), kennung.into(), nach.into()));
            Ok(())
        }
        async fn anhaengen(
            &self,
            _: &str,
            _: &[u8],
            _: i64,
            _: &[mail_proto::Flagge],
        ) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn senden(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn nach_message_id(
            &self,
            _: &str,
            _: &str,
        ) -> mail_proto::Ergebnis<mail_proto::Fundlage> {
            Ok(mail_proto::Fundlage::NichtDa)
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
    }

    #[tokio::test]
    async fn wegraeumen_findet_archiv_und_papierkorb_am_namen_und_quittiert() {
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
                geheimnis: "x".into(),
            })
            .await
            .expect("anlegen");
        let eingang = format!("{konto}/INBOX");
        {
            let mut speicher = kern.speicher().expect("Speicher");
            speicher
                .ordner_sichern(&eingang, &konto, "INBOX", '/')
                .expect("Ordner");
            let zeilen: Vec<_> = ["a", "b"]
                .iter()
                .enumerate()
                .map(|(nummer, thread)| mail_store::Nachrichtenzeile {
                    id: format!("{eingang}/{}", nummer + 1),
                    konto_id: konto.clone(),
                    ordner_id: eingang.clone(),
                    server_kennung: (nummer + 1).to_string(),
                    message_id: Some(format!("{thread}@beispiel.de")),
                    thread_schluessel: (*thread).into(),
                    betreff: (*thread).into(),
                    betreff_normalisiert: (*thread).into(),
                    von_name: None,
                    von_adresse: "kunde@beispiel.de".into(),
                    gesendet_am: 1,
                    groesse: 1,
                    flaggen: String::new(),
                    gelesen: false,
                    markiert: false,
                    hat_anhang: false,
                    empfaenger: None,
                })
                .collect();
            speicher.nachrichten_schreiben(&zeilen).expect("schreiben");
        }
        let server = Arc::new(Namensserver::default());
        kern.gemerkte_backends()
            .expect("Verbindungen")
            .insert(konto.clone(), server.clone());

        let quittung = kern
            .gespraeche_wegraeumen(eingang.clone(), vec!["a".into()], Ordnerrolle::Archiv)
            .await
            .expect("archivieren");
        assert_eq!(quittung.nach_ordner_id, format!("{konto}/Archive"));
        assert_eq!(quittung.message_ids, ["a@beispiel.de"]);
        let quittung = kern
            .gespraeche_wegraeumen(eingang.clone(), vec!["b".into()], Ordnerrolle::Papierkorb)
            .await
            .expect("löschen");
        assert_eq!(quittung.nach_ordner_id, format!("{konto}/Trash"));
        assert_eq!(
            *server.verschoben.lock().unwrap(),
            [
                ("INBOX".to_owned(), "1".to_owned(), "Archive".to_owned()),
                ("INBOX".to_owned(), "2".to_owned(), "Trash".to_owned()),
            ]
        );
        assert!(matches!(
            kern.gespraeche_wegraeumen(eingang, vec!["a".into()], Ordnerrolle::Gesendet)
                .await,
            Err(Fehler::Eingabe { .. })
        ));
    }

    fn ansicht(pfad: &str, rolle: Ordnerrolle) -> OrdnerAnsicht {
        OrdnerAnsicht {
            id: format!("k/{pfad}"),
            pfad: pfad.into(),
            beschriftung: pfad.rsplit('/').next().unwrap_or(pfad).into(),
            rolle,
            gesamt: 0,
            ungelesen: 0,
            serverrolle: None,
        }
    }

    /// Gmail: kein Archiv-Ordner, nur `[Gmail]/All Mail` mit `\All`. Dorthin
    /// archiviert der Kern (`ordner_mit_rolle`), also findet die Oberfläche
    /// das Archiv dort auch — Menü und Werkzeugleiste laufen nicht
    /// auseinander. Papierkorb und Spam kommen über ihre Rollen.
    #[test]
    fn ordner_fuer_rolle_nimmt_bei_gmail_alle_nachrichten_als_archiv() {
        let gmail = |pfad: &str, rolle: Ordnerrolle, server: Option<&str>| OrdnerAnsicht {
            serverrolle: server.map(str::to_owned),
            ..ansicht(pfad, rolle)
        };
        let ordner = [
            gmail("INBOX", Ordnerrolle::Eingang, None),
            gmail("[Gmail]/All Mail", Ordnerrolle::Sonstiger, Some("all")),
            gmail("[Gmail]/Trash", Ordnerrolle::Papierkorb, Some("trash")),
            gmail("[Gmail]/Spam", Ordnerrolle::Spam, Some("junk")),
            gmail("[Gmail]/Sent Mail", Ordnerrolle::Gesendet, Some("sent")),
        ];
        let pfad = |rolle| ordner_fuer_rolle(&ordner, rolle).map(|o| o.pfad.as_str());
        assert_eq!(pfad(Ordnerrolle::Archiv), Some("[Gmail]/All Mail"));
        assert_eq!(pfad(Ordnerrolle::Papierkorb), Some("[Gmail]/Trash"));
        assert_eq!(pfad(Ordnerrolle::Spam), Some("[Gmail]/Spam"));

        // Ohne die rohe Rolle wäre „All Mail" ein Ordner wie jeder andere
        // — genau die Lücke, die das Menü grau zeigte.
        let ohne: Vec<_> = ordner
            .iter()
            .cloned()
            .map(|o| OrdnerAnsicht {
                serverrolle: None,
                ..o
            })
            .collect();
        assert!(ordner_fuer_rolle(&ohne, Ordnerrolle::Archiv).is_none());
    }

    /// Ohne SPECIAL-USE (GreenMail) heisst alles „Sonstiger" — Archiv und
    /// Spam findet die Oberfläche trotzdem, wie der Kern beim Wegräumen.
    #[test]
    fn ordner_fuer_rolle_findet_ueber_den_namen() {
        let ordner = [
            ansicht("INBOX", Ordnerrolle::Eingang),
            ansicht("Archive", Ordnerrolle::Sonstiger),
            ansicht("INBOX/Junk", Ordnerrolle::Sonstiger),
            ansicht("Rechnungen gesendet 2024", Ordnerrolle::Sonstiger),
        ];
        let pfad = |rolle| ordner_fuer_rolle(&ordner, rolle).map(|o| o.pfad.as_str());
        assert_eq!(pfad(Ordnerrolle::Archiv), Some("Archive"));
        assert_eq!(pfad(Ordnerrolle::Spam), Some("INBOX/Junk"));
        assert_eq!(pfad(Ordnerrolle::Papierkorb), None);
        assert_eq!(pfad(Ordnerrolle::Gesendet), None);
        assert_eq!(pfad(Ordnerrolle::Eingang), None);
    }

    /// Nennt der Server die Rolle, gilt sie vor dem Namen.
    #[test]
    fn ordner_fuer_rolle_zieht_die_serverrolle_vor() {
        let ordner = [
            ansicht("Archiv", Ordnerrolle::Sonstiger),
            ansicht("Ablage", Ordnerrolle::Archiv),
        ];
        assert_eq!(
            ordner_fuer_rolle(&ordner, Ordnerrolle::Archiv).map(|o| o.pfad.as_str()),
            Some("Ablage")
        );
    }
}
