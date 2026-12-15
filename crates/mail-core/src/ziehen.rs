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

use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{Kern, zerlege};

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

        // Gleich versuchen. Scheitert es, ist das kein Fehler für den
        // Aufrufer: Lokal stimmt alles, der nächste Abgleich nimmt es mit.
        if let Err(fehler) = self.warteschlange_abarbeiten(konto_id).await {
            tracing::debug!(%fehler, "Warteschlange noch nicht leer");
        }

        Ok(quittung)
    }

    /// Nimmt einen Umzug zurück: Die Nachrichten kommen in ihren alten
    /// Ordner, gefunden über ihre Message-ID. War es ein Schlummern, ist das
    /// Schlummern damit aufgehoben.
    ///
    /// Ohne Netz liegt der Rückweg in der Warteschlange; die Nachrichten
    /// erscheinen wieder, sobald der Server erreichbar ist.
    pub async fn verschieben_rueckgaengig(&self, verschiebung: Verschiebung) -> Ergebnis<()> {
        let (konto_id, _) = zerlege(&verschiebung.von_ordner_id)?;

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

    for fundort in backend.nach_message_id(&von, message_id).await? {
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
