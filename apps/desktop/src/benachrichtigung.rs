//! Systembenachrichtigung bei neuer Post.
//!
//! Der Kern sagt, WAS neu ist (`Ereignis::NeuePost`, nur wirklich neue,
//! ungelesene Post im Eingang). Hier steht, OB und WIE es sich meldet: nur
//! wenn das Fenster nicht vorn ist und nur wenn es in den Einstellungen an
//! ist.
//!
//! **Ein Schub, eine Meldung.** Neue Post wartet kurz ([`SAMMELN`]): Was in
//! der Zeit ankommt — der Server meldet drei Mails oft als drei Abgleiche
//! binnen einer Sekunde —, wird zu „3 neue Nachrichten“. Was später kommt,
//! bekommt eine eigene Meldung. Eine Meldung zu ERSETZEN ginge über die
//! Kennung (`SystemNotification::tag`), aber GPUIs Linux-Umsetzung tut das
//! nicht (kein `replaces_id`, `dismiss` ist leer): Kumulierte Meldungen
//! stapelten sich dort als „1“, „2“, „3 neue Nachrichten“.
//!
//! Gezeigt wird über GPUI (`App::show_system_notification`): unter Linux
//! die freedesktop-Benachrichtigungen über D-Bus (notify-rust, das GPUI
//! selbst mitbringt), unter macOS und Windows GPUIs eigene Umsetzung. Geprüft
//! ist nur Linux.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mail_core::NeueNachricht;

/// Wie viele Nachrichten eine Sammelmeldung einzeln nennt.
const HOECHSTENS_GENANNT: usize = 3;

/// So lange sammelt sich neue Post, bevor sie sich meldet.
pub(crate) const SAMMELN: Duration = Duration::from_millis(1500);

/// So viele gezeigte Meldungen merkt sich die App für den Klick. Ältere
/// öffnen beim Klick nichts mehr — der Benachrichtigungsdienst hat sie
/// meist längst weggeräumt.
const GEMERKT_HOECHSTENS: usize = 50;

/// Was eine gezeigte Meldung beim Klick öffnet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Gemeldet {
    pub(crate) konto_id: String,
    pub(crate) ordner_id: String,
    pub(crate) nachrichten: Vec<NeueNachricht>,
}

/// Wartende und gezeigte Meldungen.
#[derive(Default)]
pub(crate) struct Postmeldungen {
    wartend: Vec<Gemeldet>,
    gemeldet: VecDeque<(String, Gemeldet)>,
    nummer: u64,
}

impl Postmeldungen {
    /// Merkt neue Post vor. `true`, wenn vorher nichts wartete — dann muss
    /// jemand die Uhr stellen.
    pub(crate) fn vormerken(
        &mut self,
        konto_id: String,
        ordner_id: String,
        nachrichten: Vec<NeueNachricht>,
    ) -> bool {
        let erste = self.wartend.is_empty();
        match self
            .wartend
            .iter_mut()
            .find(|warten| warten.konto_id == konto_id && warten.ordner_id == ordner_id)
        {
            Some(warten) => warten.nachrichten.extend(nachrichten),
            None => self.wartend.push(Gemeldet {
                konto_id,
                ordner_id,
                nachrichten,
            }),
        }
        erste
    }

    /// Das Fenster kam nach vorn, oder es ist aus: Was wartet, hat sich
    /// erledigt.
    pub(crate) fn verwerfen(&mut self) {
        self.wartend.clear();
    }

    /// Die Uhr ist abgelaufen: je Konto eine Meldung, mit ihrer Kennung.
    pub(crate) fn faellig(&mut self) -> Vec<(String, Gemeldet)> {
        let faellig: Vec<(String, Gemeldet)> = std::mem::take(&mut self.wartend)
            .into_iter()
            .filter(|gemeldet| !gemeldet.nachrichten.is_empty())
            .map(|gemeldet| {
                self.nummer += 1;
                (format!("neue-post/{}", self.nummer), gemeldet)
            })
            .collect();
        self.gemeldet.extend(faellig.iter().cloned());
        while self.gemeldet.len() > GEMERKT_HOECHSTENS {
            self.gemeldet.pop_front();
        }
        faellig
    }

    /// Was die angeklickte Meldung öffnet — einmal.
    pub(crate) fn angeklickt(&mut self, kennung: &str) -> Option<Gemeldet> {
        let stelle = self
            .gemeldet
            .iter()
            .position(|(gemerkt, _)| gemerkt == kennung)?;
        self.gemeldet.remove(stelle).map(|(_, gemeldet)| gemeldet)
    }
}

/// Die Wahl in den Einstellungen. Wie die Darstellung Sache des Geräts,
/// nicht des Kontos: ein Wort in einer Datei neben der Datenbank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Benachrichtigungen {
    pub(crate) an: bool,
}

impl Default for Benachrichtigungen {
    /// Vorgabe: an. Wer ein Mailprogramm offen hat, will wissen, wenn Post
    /// kommt.
    fn default() -> Self {
        Self { an: true }
    }
}

impl Benachrichtigungen {
    pub(crate) fn datei(datenverzeichnis: &str) -> PathBuf {
        Path::new(datenverzeichnis).join("benachrichtigungen")
    }

    /// Keine Datei, oder etwas Unbekanntes darin: an.
    pub(crate) fn lesen_aus(ziel: &Path) -> Self {
        let an = std::fs::read_to_string(ziel)
            .map(|inhalt| inhalt.trim() != "aus")
            .unwrap_or(true);
        Self { an }
    }

    /// Über eine Zwischendatei, wie die Darstellung.
    pub(crate) fn speichern_in(self, ziel: &Path) -> std::io::Result<()> {
        if let Some(ordner) = ziel.parent() {
            std::fs::create_dir_all(ordner)?;
        }
        let zwischen = ziel.with_extension("neu");
        std::fs::write(&zwischen, if self.an { "an\n" } else { "aus\n" })?;
        std::fs::rename(zwischen, ziel)
    }
}

/// Überschrift und Text. Eine Nachricht: Absender und Betreff. Mehrere:
/// „3 neue Nachrichten“ und die ersten einzeln. `konto` nur, wenn es mehr
/// als ein Konto gibt — sonst ist es überflüssig.
pub(crate) fn meldung(konto: Option<&str>, neue: &[NeueNachricht]) -> (String, String) {
    let betreff = |neu: &NeueNachricht| {
        if neu.betreff.trim().is_empty() {
            "(kein Betreff)".to_owned()
        } else {
            neu.betreff.clone()
        }
    };
    let (mut ueberschrift, text) = match neue {
        [eine] => (eine.von.clone(), betreff(eine)),
        _ => {
            let mut zeilen: Vec<String> = neue
                .iter()
                .take(HOECHSTENS_GENANNT)
                .map(|neu| format!("{}: {}", neu.von, betreff(neu)))
                .collect();
            if neue.len() > HOECHSTENS_GENANNT {
                zeilen.push(format!("… und {} weitere", neue.len() - HOECHSTENS_GENANNT));
            }
            (
                format!("{} neue Nachrichten", neue.len()),
                zeilen.join("\n"),
            )
        }
    };
    if let Some(konto) = konto {
        ueberschrift = format!("{ueberschrift} · {konto}");
    }
    (ueberschrift, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn neu(von: &str, betreff: &str) -> NeueNachricht {
        NeueNachricht {
            nachricht_id: format!("k1/INBOX/{betreff}"),
            thread_id: betreff.into(),
            von: von.into(),
            betreff: betreff.into(),
            gesendet_am: 0,
        }
    }

    #[test]
    fn eine_nachricht_zeigt_absender_und_betreff() {
        assert_eq!(
            meldung(None, &[neu("kunde@beispiel.de", "Angebot")]),
            ("kunde@beispiel.de".to_owned(), "Angebot".to_owned())
        );
        assert_eq!(meldung(None, &[neu("a@b.de", "  ")]).1, "(kein Betreff)");
    }

    #[test]
    fn mehrere_werden_gezaehlt_und_die_ersten_genannt() {
        let neue: Vec<_> = (1..=5).map(|n| neu("a@b.de", &format!("B{n}"))).collect();
        let (ueberschrift, text) = meldung(Some("Arbeit"), &neue);
        assert_eq!(ueberschrift, "5 neue Nachrichten · Arbeit");
        assert_eq!(text, "a@b.de: B1\na@b.de: B2\na@b.de: B3\n… und 2 weitere");
    }

    #[test]
    fn ein_schub_wird_eine_meldung_je_konto() {
        let mut meldungen = Postmeldungen::default();
        assert!(meldungen.vormerken("k1".into(), "k1/INBOX".into(), vec![neu("a", "A")]));
        assert!(!meldungen.vormerken("k1".into(), "k1/INBOX".into(), vec![neu("b", "B")]));
        assert!(!meldungen.vormerken("k2".into(), "k2/INBOX".into(), vec![neu("c", "C")]));

        let faellig = meldungen.faellig();
        let anzahl: Vec<(&str, usize)> = faellig
            .iter()
            .map(|(_, gemeldet)| (gemeldet.konto_id.as_str(), gemeldet.nachrichten.len()))
            .collect();
        assert_eq!(anzahl, [("k1", 2), ("k2", 1)]);
        assert_ne!(faellig[0].0, faellig[1].0, "jede Meldung ihre Kennung");
        assert!(meldungen.faellig().is_empty(), "danach wartet nichts mehr");

        // Der nächste Schub stellt die Uhr wieder.
        assert!(meldungen.vormerken("k1".into(), "k1/INBOX".into(), vec![neu("d", "D")]));
    }

    #[test]
    fn klick_findet_seine_meldung_einmal() {
        let mut meldungen = Postmeldungen::default();
        meldungen.vormerken("k1".into(), "k1/INBOX".into(), vec![neu("a", "A")]);
        let (kennung, gemeldet) = meldungen.faellig().remove(0);
        assert_eq!(meldungen.angeklickt(&kennung), Some(gemeldet));
        assert_eq!(meldungen.angeklickt(&kennung), None);
        assert_eq!(meldungen.angeklickt("fremd"), None);
    }

    #[test]
    fn verworfen_wird_nichts_gemeldet() {
        let mut meldungen = Postmeldungen::default();
        meldungen.vormerken("k1".into(), "k1/INBOX".into(), vec![neu("a", "A")]);
        meldungen.verwerfen();
        assert!(meldungen.faellig().is_empty());
    }

    #[test]
    fn schalter_ist_vorgabe_an_und_merkt_sich_aus() {
        let ordner = std::env::temp_dir().join(format!(
            "rustymail-benachrichtigungen-{}",
            std::process::id()
        ));
        let datei = Benachrichtigungen::datei(&ordner.join("tief").to_string_lossy());
        assert!(Benachrichtigungen::lesen_aus(&datei).an, "ohne Datei: an");
        Benachrichtigungen { an: false }
            .speichern_in(&datei)
            .expect("speichern");
        assert!(!Benachrichtigungen::lesen_aus(&datei).an);
        Benachrichtigungen { an: true }
            .speichern_in(&datei)
            .expect("speichern");
        assert!(Benachrichtigungen::lesen_aus(&datei).an);
        assert!(!datei.with_extension("neu").exists());
        std::fs::remove_dir_all(&ordner).expect("aufräumen");
    }
}
