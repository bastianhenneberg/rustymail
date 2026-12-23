//! Der Mailserver, wie die Regeln ihn brauchen.
//!
//! Als Vertrag ([`Postfach`]), damit der Ablauf ohne Server zu prüfen ist. Die
//! eine echte Erfüllung ist [`Serverpostfach`]: Jede Frage hat eine Frist, und
//! nach jedem Fehler beginnt das Konto mit einer neuen Verbindung.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use mail_proto::AccountBackend;
use thiserror::Error;

use crate::eingang::{self, Eingangslesung, Eingangsmail, Eingangsrunde, Eingangsstelle};
use crate::entwurf::{self, Antwortablage, Entwurf, Lage};
use crate::fehler::{self, Fehler};
use crate::marke;
use crate::uebergabestand::{self, Erbe, Uebergabestand};

/// Eine kurze Frage. Das Protokoll selbst hat für IMAP keine Frist: Verstummt
/// der Server, wartete es für immer.
pub const FRIST: Duration = Duration::from_secs(90);
/// Viel zu lesen: ein großer Anhang, oder der ganze Eingang nach einer neuen
/// Nummerierung.
pub const LANGE_FRIST: Duration = Duration::from_secs(15 * 60);

/// Warum es mit dem Mailserver nicht ging. Der Grund ist frei vom Passwort.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Postfachfehler {
    #[error("{0}")]
    Anmeldung(String),
    #[error("{0}")]
    Unerreichbar(String),
    /// Der Server ist da, aber das geht nicht. Noch einmal hilft kaum.
    #[error("{0}")]
    GehtNicht(String),
}

pub type Ergebnis<T> = Result<T, Postfachfehler>;

/// Was [`crate::regeln`] und das Lesen vom Mailserver brauchen.
#[async_trait]
pub trait Postfach: Send + Sync {
    /// Siehe [`marke::gilt`].
    async fn marke_gilt(&self, konto_id: &str, marke: Option<&str>) -> Ergebnis<bool>;
    /// Hinterlegt beim Server, was unter der eigenen Marke weitergereicht ist.
    async fn stand_hinterlegen(
        &self,
        konto_id: &str,
        marke: &str,
        stand: &Uebergabestand,
    ) -> Ergebnis<()>;
    /// Dasselbe zum letzten Mal: Die eigene Marke gilt nicht mehr.
    async fn stand_abgeben(
        &self,
        konto_id: &str,
        marke: &str,
        stand: Option<&Uebergabestand>,
    ) -> Ergebnis<()>;
    async fn stand_loeschen(&self, konto_id: &str, marke: &str) -> Ergebnis<()>;
    /// Macht in `stelle` wieder offen, was die vorigen Marken offen ließen.
    async fn erben(
        &self,
        konto_id: &str,
        vorgaenger: &[String],
        stelle: &mut Eingangsstelle,
    ) -> Ergebnis<Erbe>;
    async fn neue(&self, konto_id: &str, stelle: &mut Eingangsstelle) -> Ergebnis<Eingangsrunde>;
    async fn groesse(
        &self,
        konto_id: &str,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Option<u32>>;
    async fn lesen(
        &self,
        konto_id: &str,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Eingangslesung>;
}

/// Wo der Eingang liegt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eingangsort {
    /// Er heißt `INBOX`. Gilt für jeden IMAP-Server.
    Inbox,
    /// Der Ordner mit der Rolle `inbox`. Für JMAP, wo er keinen festen Namen
    /// hat; kostet eine Frage mehr.
    NachRolle,
}

/// Eine Verbindung zu einem Konto.
#[derive(Clone)]
pub struct Anschluss {
    pub backend: Arc<dyn AccountBackend>,
    pub eingang: Eingangsort,
}

/// Woher die Verbindungen kommen. Server und Passwort kennt nur der Dienst.
pub trait Verbinder: Send + Sync {
    /// Immer eine frische Verbindung, mit dem Passwort von jetzt.
    fn verbinden(&self, konto_id: &str) -> Ergebnis<Anschluss>;
    /// Damit es in keinem Fehlertext stehen bleibt.
    fn geheimnis(&self, konto_id: &str) -> Option<String>;
}

/// Das Postfach beim echten Server.
pub struct Serverpostfach<V> {
    pub verbinder: V,
    /// Je Konto eine, damit ein Abbruch nur dieses Konto betrifft.
    anschluesse: Mutex<HashMap<String, Anschluss>>,
}

impl<V: Verbinder> Serverpostfach<V> {
    pub fn neu(verbinder: V) -> Self {
        Self {
            verbinder,
            anschluesse: Mutex::default(),
        }
    }

    fn anschluesse(&self) -> MutexGuard<'_, HashMap<String, Anschluss>> {
        self.anschluesse
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Meldet sich an und liest nichts.
    pub async fn pruefen(&self, konto_id: &str) -> Ergebnis<()> {
        self.fragen(konto_id, FRIST, |anschluss| async move {
            anschluss.backend.folders().await?;
            Ok(())
        })
        .await
    }

    /// Lässt `arbeit` auf der Verbindung des Kontos laufen. Nach jedem Fehler
    /// beginnt das Konto mit einer neuen. Nach Ablauf der Frist MUSS es das:
    /// Auf der alten kann noch eine halbe Antwort liegen. Ebenso, wenn der
    /// Aufrufer mittendrin aufgibt; deshalb ist sie solange nicht unter den
    /// gemerkten.
    async fn fragen<T, F>(
        &self,
        konto_id: &str,
        frist: Duration,
        arbeit: impl FnOnce(Anschluss) -> F,
    ) -> Ergebnis<T>
    where
        F: Future<Output = fehler::Ergebnis<T>>,
    {
        let gemerkt = self.anschluesse().remove(konto_id);
        let anschluss = match gemerkt {
            Some(anschluss) => anschluss,
            None => self.verbinder.verbinden(konto_id)?,
        };
        let ergebnis = befristet(frist, arbeit(anschluss.clone()))
            .await
            .map_err(|fehler| self.sauber(konto_id, fehler))?;
        self.anschluesse().insert(konto_id.to_owned(), anschluss);
        Ok(ergebnis)
    }

    /// Legt eine Antwort ab. Je Aktion einmal zu rufen; ein Fehler heißt, es
    /// ist nichts geschehen. Auf einer eigenen Verbindung: Die Antwort soll
    /// nicht warten, bis der Eingang einen großen Anhang geladen hat.
    pub async fn entwurf_ablegen(
        &self,
        konto_id: &str,
        entwurf: &Entwurf,
    ) -> Ergebnis<Antwortablage> {
        let anschluss = self.verbinder.verbinden(konto_id)?;
        let ablegen = entwurf::ablegen(anschluss.backend.as_ref(), entwurf);
        match tokio::time::timeout(FRIST, ablegen).await {
            Ok(Ok(Antwortablage::Unklar { grund })) => Ok(Antwortablage::Unklar {
                grund: self
                    .sauber(konto_id, Fehler::Unerwartet { grund })
                    .to_string(),
            }),
            Ok(ergebnis) => ergebnis.map_err(|fehler| self.sauber(konto_id, fehler)),
            // Mitten im Ablegen verstummt: Nur Nachsehen sagt, ob es ankam.
            Err(_) => Ok(match self.liegt(konto_id, &entwurf.message_id).await {
                Ok(Lage::Da) => Antwortablage::Abgelegt,
                Ok(Lage::NichtDa | Lage::Unklar) | Err(_) => Antwortablage::Unklar {
                    grund: "Der Mailserver antwortete beim Ablegen nicht.".into(),
                },
            }),
        }
    }

    /// Liegt die Antwort dieser Aktion in „Entwürfe“? Siehe [`entwurf::liegt`].
    pub async fn entwurf_liegt(&self, konto_id: &str, aktion_id: &str) -> Ergebnis<Lage> {
        let message_id =
            entwurf::message_id(aktion_id).map_err(|fehler| self.sauber(konto_id, fehler))?;
        self.liegt(konto_id, &message_id).await
    }

    async fn liegt(&self, konto_id: &str, message_id: &str) -> Ergebnis<Lage> {
        let anschluss = self.verbinder.verbinden(konto_id)?;
        befristet(
            FRIST,
            entwurf::liegt(anschluss.backend.as_ref(), message_id),
        )
        .await
        .map_err(|fehler| self.sauber(konto_id, fehler))
    }

    /// Ein Server darf in seiner Absage wiederholen, was man ihm schickte,
    /// und die Absage geht ins Protokoll und an den Empfänger der Mails.
    fn sauber(&self, konto_id: &str, fehler: Fehler) -> Postfachfehler {
        let geheimnis = self.verbinder.geheimnis(konto_id);
        let grund = ohne_geheimnis(&fehler.to_string(), geheimnis.as_deref());
        match fehler {
            Fehler::AnmeldungAbgelehnt { .. } => Postfachfehler::Anmeldung(grund),
            Fehler::NichtErreichbar { .. } => Postfachfehler::Unerreichbar(grund),
            _ => Postfachfehler::GehtNicht(grund),
        }
    }
}

#[async_trait]
impl<V: Verbinder> Postfach for Serverpostfach<V> {
    async fn marke_gilt(&self, konto_id: &str, marke: Option<&str>) -> Ergebnis<bool> {
        self.fragen(konto_id, FRIST, |anschluss| async move {
            marke::gilt(anschluss.backend.as_ref(), marke).await
        })
        .await
    }

    async fn stand_hinterlegen(
        &self,
        konto_id: &str,
        marke: &str,
        stand: &Uebergabestand,
    ) -> Ergebnis<()> {
        self.fragen(konto_id, FRIST, |anschluss| async move {
            uebergabestand::hinterlegen(anschluss.backend.as_ref(), marke, stand).await
        })
        .await
    }

    async fn stand_abgeben(
        &self,
        konto_id: &str,
        marke: &str,
        stand: Option<&Uebergabestand>,
    ) -> Ergebnis<()> {
        self.fragen(konto_id, FRIST, |anschluss| async move {
            uebergabestand::abgeben(anschluss.backend.as_ref(), marke, stand).await
        })
        .await
    }

    async fn stand_loeschen(&self, konto_id: &str, marke: &str) -> Ergebnis<()> {
        self.fragen(konto_id, FRIST, |anschluss| async move {
            uebergabestand::loeschen(anschluss.backend.as_ref(), marke).await
        })
        .await
    }

    async fn erben(
        &self,
        konto_id: &str,
        vorgaenger: &[String],
        stelle: &mut Eingangsstelle,
    ) -> Ergebnis<Erbe> {
        self.fragen(konto_id, FRIST, |anschluss| async move {
            uebergabestand::erben(anschluss.backend.as_ref(), vorgaenger, stelle).await
        })
        .await
    }

    async fn neue(&self, konto_id: &str, stelle: &mut Eingangsstelle) -> Ergebnis<Eingangsrunde> {
        self.fragen(konto_id, LANGE_FRIST, |anschluss| async move {
            let runde = eingang::neue(&anschluss, stelle).await?;
            if runde.neu_nummeriert {
                tracing::warn!(
                    konto_id,
                    offen = stelle.offen.len(),
                    "Der Server hat den Eingang neu nummeriert"
                );
            }
            Ok(runde)
        })
        .await
    }

    async fn groesse(
        &self,
        konto_id: &str,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Option<u32>> {
        self.fragen(konto_id, FRIST, |anschluss| async move {
            eingang::groesse(anschluss.backend.as_ref(), stelle, mail).await
        })
        .await
    }

    async fn lesen(
        &self,
        konto_id: &str,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Eingangslesung> {
        self.fragen(konto_id, LANGE_FRIST, |anschluss| async move {
            eingang::lesen(anschluss.backend.as_ref(), stelle, mail).await
        })
        .await
    }
}

async fn befristet<T>(
    frist: Duration,
    arbeit: impl Future<Output = fehler::Ergebnis<T>>,
) -> fehler::Ergebnis<T> {
    tokio::time::timeout(frist, arbeit)
        .await
        .unwrap_or_else(|_| {
            Err(Fehler::NichtErreichbar {
                grund: "Der Mailserver antwortet nicht.".into(),
            })
        })
}

pub fn ohne_geheimnis(text: &str, geheimnis: Option<&str>) -> String {
    match geheimnis {
        Some(geheimnis) if !geheimnis.is_empty() => text.replace(geheimnis, "•••"),
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testpostfach::Testpostfach;

    struct Verbindungen;

    impl Verbinder for Verbindungen {
        fn verbinden(&self, _: &str) -> Ergebnis<Anschluss> {
            Ok(Anschluss {
                backend: Arc::new(Testpostfach::neu()),
                eingang: Eingangsort::Inbox,
            })
        }
        fn geheimnis(&self, _: &str) -> Option<String> {
            Some("geheim".into())
        }
    }

    fn gemerkt(postfach: &Serverpostfach<Verbindungen>) -> Option<Anschluss> {
        postfach.anschluesse().get("a").cloned()
    }

    #[tokio::test]
    async fn nach_einem_abbruch_beginnt_das_konto_mit_neuer_verbindung() {
        let postfach = Serverpostfach::neu(Verbindungen);
        assert!(!postfach.marke_gilt("a", Some("m")).await.unwrap());
        let erster = gemerkt(&postfach).expect("eine heile Verbindung bleibt");

        let stumm = postfach.fragen("a", FRIST, |anschluss| async move {
            assert!(Arc::ptr_eq(&anschluss.backend, &erster.backend));
            std::future::pending::<fehler::Ergebnis<()>>().await
        });
        let abbruch = tokio::time::timeout(Duration::from_millis(50), stumm).await;
        assert!(abbruch.is_err());
        assert!(gemerkt(&postfach).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn verstummt_der_server_endet_die_frage_nach_ihrer_frist() {
        let postfach = Serverpostfach::neu(Verbindungen);
        let beginn = tokio::time::Instant::now();
        let stumm = postfach.fragen("a", FRIST, |_| {
            std::future::pending::<fehler::Ergebnis<()>>()
        });
        assert!(matches!(stumm.await, Err(Postfachfehler::Unerreichbar(_))));
        assert_eq!(beginn.elapsed().as_secs(), FRIST.as_secs());
        assert!(gemerkt(&postfach).is_none());
    }

    #[tokio::test]
    async fn wiederholt_der_server_das_passwort_steht_es_nicht_im_fehler() {
        let postfach = Serverpostfach::neu(Verbindungen);
        let absage = postfach.fragen("a", FRIST, |_| async {
            Err::<(), _>(Fehler::AnmeldungAbgelehnt {
                grund: "LOGIN a geheim".into(),
            })
        });
        assert_eq!(
            absage.await,
            Err(Postfachfehler::Anmeldung(
                "Anmeldung abgelehnt: LOGIN a •••".into()
            ))
        );
    }

    /// Immer dasselbe Postfach.
    struct Dasselbe(Arc<Testpostfach>);

    impl Verbinder for Dasselbe {
        fn verbinden(&self, _: &str) -> Ergebnis<Anschluss> {
            Ok(Anschluss {
                backend: self.0.clone(),
                eingang: Eingangsort::Inbox,
            })
        }
        fn geheimnis(&self, _: &str) -> Option<String> {
            None
        }
    }

    #[tokio::test]
    async fn ein_nicht_sicher_gefundener_entwurf_ist_unklar() {
        let post = Arc::new(entwurf::tests::entwuerfe_ohne_sichere_suche());
        entwurf::tests::mehr_als_eine_seite(&post).await;
        let postfach = Serverpostfach::neu(Dasselbe(post));
        assert_eq!(
            postfach.entwurf_liegt("a", "a1").await.unwrap(),
            Lage::Unklar
        );
    }
}
