//! Systembenachrichtigung bei neuer Post.
//!
//! Der Kern sagt, WAS neu ist (`Ereignis::NeuePost`, nur wirklich neue,
//! ungelesene Post im Eingang). Hier steht, OB und WIE es sich meldet: nur
//! wenn das Fenster nicht vorn ist, nur wenn es in den Einstellungen an ist,
//! und als eine Meldung je Konto, die sich ersetzt, statt sich zu stapeln.
//!
//! Gezeigt wird über GPUI (`App::show_system_notification`): unter Linux
//! die freedesktop-Benachrichtigungen über D-Bus (notify-rust, das GPUI
//! selbst mitbringt), unter macOS und Windows GPUIs eigene Umsetzung. Geprüft
//! ist nur Linux.

use std::path::{Path, PathBuf};

use mail_core::NeueNachricht;

/// Wie viele Nachrichten eine Sammelmeldung einzeln nennt.
const HOECHSTENS_GENANNT: usize = 3;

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

/// Eine Meldung je Konto: Die nächste ersetzt die vorige.
pub(crate) fn kennung(konto_id: &str) -> String {
    format!("neue-post/{konto_id}")
}

pub(crate) fn konto_aus_kennung(kennung: &str) -> Option<&str> {
    kennung.strip_prefix("neue-post/")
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
    fn kennung_traegt_das_konto() {
        assert_eq!(konto_aus_kennung(&kennung("k7")), Some("k7"));
        assert_eq!(konto_aus_kennung("fremd"), None);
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
