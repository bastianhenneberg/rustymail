//! Eine freigegebene Antwort als Entwurf bauen, mit Name und Signatur des
//! Kontos. Abgelegt wird sie mit [`mail_abholer::entwurf`]; dort steht auch,
//! warum genau einmal.
//!
//! `entwurf_speichern` passt dafür nicht. Es schreibt nur auf dieses Gerät,
//! und das spätere Hochladen wiederholt sich von selbst, jedes Mal unter
//! neuer Message-Id.

use mail_abholer::entwurf::{self, Antwort, Entwurf};
use mail_abholer::postfach::{Anschluss, Eingangsort};
use mail_proto::Anschrift;

use crate::fehler::Ergebnis;
use crate::kern::{Kern, jetzt_ms, speicherfehler};
use crate::konto::Protokoll;
use crate::schreiben;
use crate::signatur::Signaturteil;

/// Was abzulegen ist. Empfänger und Bezug hat der Aufrufer gespeichert, als
/// er die Mail übergab: Genau diesen Empfänger hat der Mensch freigegeben.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Antwortauftrag {
    pub konto_id: String,
    /// Die Id der Aktion bei nanohive. Aus ihr wird die Message-Id.
    pub aktion_id: String,
    /// Wie im Empfängerfeld: `Name <a@b>`, mehrere durch Komma getrennt.
    pub an: String,
    /// Der Betreff der beantworteten Mail. Das „Re:" setzt der Kern davor.
    pub betreff: String,
    /// Der Text ohne Signatur; die des Kontos kommt dazu.
    pub text: String,
    /// Die Message-Id der beantworteten Mail.
    pub antwort_auf: Option<String>,
    /// Deren `References`.
    pub kette: Vec<String>,
}

/// Für Dienste, nicht über die FFI-Grenze.
impl Kern {
    /// Die Verbindung eines Kontos, wie `mail-abholer` sie braucht. Der Kern
    /// merkt sie sich; eine frische gibt es an einem neuen Kern.
    pub fn anschluss(&self, konto_id: &str) -> Ergebnis<Anschluss> {
        let backend = self.backend(konto_id)?;
        let eingang = match Protokoll::aus_text(&self.konto_zeile(konto_id)?.protokoll) {
            Protokoll::Imap => Eingangsort::Inbox,
            Protokoll::Jmap => Eingangsort::NachRolle,
        };
        Ok(Anschluss { backend, eingang })
    }

    /// Baut die Antwort. Beim Server geschieht nichts.
    pub fn antwort_bauen(&self, auftrag: &Antwortauftrag) -> Ergebnis<Entwurf> {
        let an = schreiben::adressen_lesen(&entwurf::einzeilig(&auftrag.an))?;
        let anschriften: Vec<Anschrift> = an
            .iter()
            .map(|an| Anschrift {
                name: an.name.clone(),
                adresse: an.adresse.clone(),
            })
            .collect();
        let konto = self.konto_zeile(&auftrag.konto_id)?;
        let (html, signatur) = self.antwortsignatur(&auftrag.konto_id)?;
        let antwort = Antwort {
            aktion_id: &auftrag.aktion_id,
            von_name: konto.absendername.as_deref(),
            von_adresse: &konto.adresse,
            an: &anschriften,
            betreff: &auftrag.betreff,
            text: &auftrag.text,
            signatur: signatur.as_deref(),
            antwort_auf: auftrag.antwort_auf.as_deref(),
            kette: &auftrag.kette,
            am: jetzt_ms(),
        };
        match html {
            Some(html) => mit_html(&antwort, &an, &html),
            None => Ok(antwort.bauen()?),
        }
    }

    /// Die Signatur so, wie die Schreibmaske sie vorbelegt: als HTML-Teil mit
    /// Marke, damit ein öffnendes Gerät sie erkennt und seine eigene nimmt,
    /// oder — Klartext-Signatur, „Nur Text" — als Text.
    fn antwortsignatur(&self, konto_id: &str) -> Ergebnis<(Option<Signaturteil>, Option<String>)> {
        Ok(match self.signaturteil(konto_id, true)? {
            Some(teil) if self.schreibweise_lesen(konto_id)? => (Some(teil), None),
            Some(teil) => (None, Some(teil.textfassung)),
            None => (
                None,
                self.speicher()?
                    .signatur(konto_id)
                    .map_err(speicherfehler)?,
            ),
        })
    }
}

/// Mit HTML-Signatur. Das kann `mail-abholer` nicht: Es hinge sonst am
/// Schreibteil des Kerns.
fn mit_html(
    antwort: &Antwort<'_>,
    an: &[crate::ansicht::Adresse],
    signatur: &Signaturteil,
) -> Ergebnis<Entwurf> {
    let message_id = antwort.pruefen()?;
    let kette: Vec<String> = antwort
        .kette
        .iter()
        .filter_map(|id| entwurf::bezug_sauber(id))
        .collect();
    let roh = schreiben::bauen_mit_kennung(
        &schreiben::Ausgang {
            von_name: antwort.von_name,
            von_adresse: antwort.von_adresse,
            an,
            kopie: &[],
            blindkopie: &[],
            betreff: &entwurf::antwortbetreff(antwort.betreff),
            text: &entwurf::text_sauber(antwort.text),
            bezug: antwort
                .antwort_auf
                .and_then(entwurf::bezug_sauber)
                .as_deref(),
            references: &kette,
            beilagen: &[],
            gesendet_am: antwort.am,
            signatur: Some(signatur),
            dokument: None,
            bilder: &[],
        },
        false,
        &message_id,
    );
    Ok(Entwurf {
        message_id,
        roh,
        am: antwort.am,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansicht::Adresse;

    /// Der Textentwurf aus `mail-abholer` ist Byte für Byte der, den die
    /// Schreibmaske gebaut hätte.
    #[test]
    fn der_textentwurf_ist_derselbe_wie_aus_dem_schreibteil() {
        for (name, betreff, antwort_auf) in [
            (Some("Bastian Müller"), "Termin für März", Some("<m2@b.de>")),
            (None, "AW: Angebot", Some("m1@b.de")),
            (Some(" "), "", None),
        ] {
            let adresse = |name: Option<&str>, adresse: &str| Adresse {
                name: name.map(str::to_owned),
                adresse: adresse.into(),
            };
            let an = [
                adresse(Some("Muster, Erika"), "erika@example.org"),
                adresse(None, "post@example.org"),
            ];
            let anschriften = an.clone().map(|an| Anschrift {
                name: an.name,
                adresse: an.adresse,
            });
            let kette = ["m0@b.de".to_owned(), "m1@b.de".to_owned()];
            let antwort = Antwort {
                aktion_id: "a1",
                von_name: name,
                von_adresse: "ich@example.org",
                an: &anschriften,
                betreff,
                text: "Guten Tag,\r\n\r\nder Termin paßt.\r\n",
                signatur: Some("Bastian\nTel. 123"),
                antwort_auf,
                kette: &kette,
                am: 1_797_000_000_000,
            };
            let schreibteil = schreiben::bauen_mit_kennung(
                &schreiben::Ausgang {
                    von_name: name,
                    von_adresse: "ich@example.org",
                    an: &an,
                    kopie: &[],
                    blindkopie: &[],
                    betreff: &schreiben::mit_praefix(
                        betreff,
                        "Re:",
                        mail_sync::threading::ist_antwort,
                    ),
                    text: "Guten Tag,\n\nder Termin paßt.\n\n-- \nBastian\nTel. 123",
                    bezug: antwort_auf,
                    references: &kette,
                    beilagen: &[],
                    gesendet_am: 1_797_000_000_000,
                    signatur: None,
                    dokument: None,
                    bilder: &[],
                },
                false,
                "nanohive-a1@rustymail",
            );
            assert_eq!(
                String::from_utf8(antwort.bauen().unwrap().roh).unwrap(),
                String::from_utf8(schreibteil).unwrap()
            );
        }
    }
}
