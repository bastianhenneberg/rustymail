//! Feststellen, welche Nachrichten einen Anhang haben (#11665) — für die
//! Büroklammer in der Liste und den Filter „Mit Anhang", ohne dass jemand die
//! Mail öffnet.
//!
//! Ein Weg für alles: neue Post, nachgeholte und gesuchte Mails und was vor
//! dieser Fassung schon dalag. Wer Nachrichten einordnet, ruft danach
//! `anhaenge_erkennen`; gefragt wird jede genau einmal.
//!
//! Die Frage geht getrennt von den Kopfzeilen hinaus: Eine Antwort auf
//! `BODYSTRUCTURE`, die imap-proto nicht versteht, kann den ganzen Strom
//! abbrechen. Stünde sie in derselben Anfrage, käme ein Ordner mit einer einzigen
//! solchen Mail nie mehr durch den Abgleich. Aus demselben Grund ist ein
//! Fehler hier keiner des Abgleichs: Dann fehlt die Büroklammer bis zum
//! nächsten Mal.

use mail_proto::Kontobackend;
use mail_store::Speicher;

use crate::fehler::Ergebnis;
use crate::kern::{Kern, speicherfehler};
use crate::koerper::{self, Zerlegung};

/// So viele Nachrichten je Frage.
const SCHUB: u32 = 200;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Erkannt {
    /// So viele Nachrichten tragen jetzt neu eine Büroklammer.
    pub mit_anhang: usize,
    /// Es sind noch welche offen.
    pub weitere: bool,
}

impl Kern {
    /// Stellt für die neuesten Nachrichten ohne Befund fest, ob sie einen
    /// Anhang haben, höchstens `schuebe` × 200.
    pub(crate) async fn anhaenge_erkennen(
        &self,
        backend: &dyn Kontobackend,
        ordner_id: &str,
        pfad: &str,
        schuebe: usize,
    ) -> Erkannt {
        let mut erkannt = Erkannt::default();
        // Worauf der Server nichts sagt, bleibt offen und darf den Rest
        // nicht aufhalten.
        let mut ohne_antwort = 0;
        for _ in 0..schuebe {
            let schub = self
                .schub_erkennen(backend, ordner_id, pfad, &mut ohne_antwort)
                .await;
            match schub {
                Ok(schub) => {
                    erkannt.mit_anhang += schub.mit_anhang;
                    erkannt.weitere = schub.weitere;
                }
                Err(fehler) => {
                    tracing::warn!(%ordner_id, %fehler, "Anhänge nicht erkannt");
                    erkannt.weitere = false;
                }
            }
            if !erkannt.weitere {
                break;
            }
        }
        erkannt
    }

    async fn schub_erkennen(
        &self,
        backend: &dyn Kontobackend,
        ordner_id: &str,
        pfad: &str,
        ohne_antwort: &mut u32,
    ) -> Ergebnis<Erkannt> {
        let mut mit_anhang = 0;
        let offen = self
            .speicher()?
            .ohne_anhangbefund(ordner_id, SCHUB, *ohne_antwort)
            .map_err(speicherfehler)?;
        let weitere = offen.len() == SCHUB as usize;

        let mut fragen = Vec::new();
        for nachricht in offen {
            // Je Nachricht neu gesperrt: Die Liste soll dazwischen lesen
            // können.
            if nachricht.koerper_geholt
                && let Some(hat_anhang) =
                    aus_dem_bestand(&mut *self.speicher()?, &nachricht.nachricht_id)?
            {
                mit_anhang += usize::from(hat_anhang);
            } else {
                fragen.push(nachricht.server_kennung);
            }
        }
        if !fragen.is_empty() {
            let befunde = backend.mit_anhang(pfad, &fragen).await?;
            *ohne_antwort += fragen.len().saturating_sub(befunde.len()) as u32;
            mit_anhang += self
                .speicher()?
                .anhangbefund_schreiben(ordner_id, &befunde)
                .map_err(speicherfehler)?;
        }
        Ok(Erkannt {
            mit_anhang,
            weitere,
        })
    }
}

/// Der Befund aus der Rohfassung, die schon hier liegt. `None`: Sie fehlt
/// oder lässt sich nicht zerlegen.
fn aus_dem_bestand(speicher: &mut Speicher, nachricht_id: &str) -> Ergebnis<Option<bool>> {
    let rohdaten = speicher
        .rohfassung(nachricht_id)
        .map_err(speicherfehler)?
        .and_then(|(_, rohdaten)| rohdaten);
    let Some(zerlegung) = rohdaten.and_then(|roh| koerper::zerlegen(&roh, nachricht_id)) else {
        return Ok(None);
    };
    ablegen(speicher, nachricht_id, &zerlegung)?;
    Ok(Some(zerlegung.hat_anhang))
}

/// Legt die Anhänge einer geladenen Mail ab. Ab hier gilt ihr Befund, gleich
/// was der Server über den Aufbau gesagt hat.
pub(crate) fn ablegen(
    speicher: &mut Speicher,
    nachricht_id: &str,
    zerlegung: &Zerlegung,
) -> Ergebnis<()> {
    let anhaenge: Vec<_> = zerlegung
        .anhaenge
        .iter()
        .map(|anhang| mail_store::Anhangzeile {
            id: anhang.id.clone(),
            dateiname: anhang.dateiname.clone(),
            medientyp: anhang.medientyp.clone(),
            groesse: anhang.groesse as u32,
            content_id: anhang.content_id.clone(),
            inline: anhang.inline,
        })
        .collect();
    speicher
        .anhaenge_schreiben(nachricht_id, &anhaenge, zerlegung.hat_anhang)
        .map_err(speicherfehler)
}
