//! Schreiben: Antworten, Allen antworten, Weiterleiten, neue Mail.
//!
//! Zwei Hälften. Die **Vorlage** belegt eine Maske vor — wer ist Empfänger,
//! wie heisst der Betreff, was wird zitiert. Der **Bau** macht aus dem, was
//! die Person daraus gemacht hat, eine fertige RFC-5322-Nachricht.
//!
//! Beides steht im Kern und nicht in der Oberfläche, weil es drei
//! Oberflächen gibt. „Allen antworten" ohne die eigene Adresse, ein „Re:"
//! ohne „Re: AW:", eine Blindkopie, die nicht im Kopf der versandten Mail
//! steht: Das soll einmal richtig sein, nicht dreimal fast.
//!
//! Was eine Antwort zu einer Antwort macht, ist nicht das „Re:" im Betreff,
//! sondern `In-Reply-To` und `References`. Fehlen die, landet sie beim
//! Empfänger als neues Gespräch — auch wenn der Betreff stimmt. Das fällt
//! dem Absender nie auf, weil sein eigener Client über den Betreff
//! zusammenführt.

use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as Kopfadresse;
use mail_parser::MessageParser;
use mail_sync::threading;

use crate::ansicht::{Adresse, AnhangAnsicht};
use crate::fehler::{Ergebnis, Fehler};
use crate::koerper;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Schreibart {
    Neu,
    Antworten,
    AllenAntworten,
    Weiterleiten,
}

/// Womit die Maske vorbelegt wird.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Schreibvorlage {
    pub konto_id: String,
    pub art: Schreibart,
    /// Die Nachricht, auf die sich die Mail bezieht. Geht unverändert in den
    /// Sendeauftrag zurück.
    pub bezug_nachricht_id: Option<String>,
    pub an: Vec<Adresse>,
    pub kopie: Vec<Adresse>,
    pub betreff: String,
    pub zitat: Option<Zitat>,
    /// Was beim Weiterleiten mitgeht. Bei Antworten leer: Wer antwortet,
    /// schickt dem Absender nicht seine eigenen Anhänge zurück.
    pub anhaenge: Vec<AnhangAnsicht>,
}

/// Die Nachricht, auf die sich die neue bezieht.
///
/// Die Einleitungszeile („Am 13.12.2026 schrieb …") baut die Oberfläche:
/// Ein Datum formatiert jede Plattform mit ihren eigenen, lokalisierten
/// Mitteln. Deshalb kommen hier die Teile, nicht der fertige Satz.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Zitat {
    pub von: Adresse,
    pub an: Vec<Adresse>,
    pub kopie: Vec<Adresse>,
    pub betreff: String,
    pub gesendet_am: i64,
    /// Beim Antworten Zeile für Zeile mit „> " eingerückt, beim
    /// Weiterleiten unverändert.
    pub text: String,
}

/// Was die Person abschickt.
///
/// Die Empfänger kommen als Text, so wie sie im Feld stehen: Zerlegt wird
/// hier, damit „Name <a@b>, c@d; e@f" auf allen Plattformen dasselbe ergibt.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Sendeauftrag {
    pub konto_id: String,
    pub art: Schreibart,
    pub bezug_nachricht_id: Option<String>,
    pub an: String,
    pub kopie: String,
    pub blindkopie: String,
    pub betreff: String,
    pub text: String,
}

/// Was aus der Rohfassung einer Nachricht zum Schreiben gebraucht wird.
pub(crate) struct Kopf {
    pub von: Option<Adresse>,
    pub antwort_an: Vec<Adresse>,
    pub an: Vec<Adresse>,
    pub kopie: Vec<Adresse>,
    pub betreff: String,
    pub gesendet_am: i64,
    pub message_id: Option<String>,
    pub references: Vec<String>,
    pub text: String,
    pub anhaenge: Vec<AnhangAnsicht>,
}

pub(crate) fn kopf_lesen(rohdaten: &[u8], nachricht_id: &str) -> Option<Kopf> {
    let nachricht = MessageParser::default().parse(rohdaten)?;
    let zerlegung = koerper::zerlegen(rohdaten, nachricht_id)?;

    // Zum Zitieren ist der Textteil besser als der aus dem HTML gewonnene
    // Text: Er ist das, was der Absender als Text gemeint hat.
    let text = match zerlegung.text {
        Some(text) => text,
        None => match koerper::als_koerper(None, zerlegung.html) {
            crate::ansicht::Koerper::Text { inhalt } => inhalt,
            crate::ansicht::Koerper::Html { text_ersatz, .. } => text_ersatz,
        },
    };

    Some(Kopf {
        von: koerper::adressen(nachricht.from()).into_iter().next(),
        antwort_an: koerper::adressen(nachricht.reply_to()),
        an: zerlegung.an,
        kopie: zerlegung.kopie,
        betreff: nachricht.subject().unwrap_or_default().to_owned(),
        gesendet_am: nachricht
            .date()
            .map(|zeit| zeit.to_timestamp() * 1000)
            .unwrap_or(0),
        message_id: nachricht.message_id().map(str::to_owned),
        references: nachricht
            .references()
            .map(|liste| liste.iter().map(str::to_owned).collect())
            .unwrap_or_default(),
        text,
        anhaenge: zerlegung
            .anhaenge
            .into_iter()
            .filter(|anhang| !anhang.inline)
            .collect(),
    })
}

/// Absender, An und Kopie aus der Rohfassung — nur die Kopfzeilen, ohne
/// den Körper zu zerlegen. Für die Leseansicht, die das je Nachricht braucht.
pub(crate) fn beteiligte(rohdaten: &[u8]) -> Option<(Option<Adresse>, Vec<Adresse>, Vec<Adresse>)> {
    let nachricht = MessageParser::default().parse_headers(rohdaten)?;
    Some((
        koerper::adressen(nachricht.from()).into_iter().next(),
        koerper::adressen(nachricht.to()),
        koerper::adressen(nachricht.cc()),
    ))
}

/// Belegt die Maske vor.
pub(crate) fn vorlage(
    art: Schreibart,
    konto_id: &str,
    eigene_adresse: &str,
    bezug: Option<(&str, &Kopf)>,
) -> Schreibvorlage {
    let leer = Schreibvorlage {
        konto_id: konto_id.to_owned(),
        art,
        bezug_nachricht_id: None,
        an: Vec::new(),
        kopie: Vec::new(),
        betreff: String::new(),
        zitat: None,
        anhaenge: Vec::new(),
    };
    let Some((nachricht_id, kopf)) = bezug else {
        return leer;
    };
    if art == Schreibart::Neu {
        return leer;
    }

    let von = kopf.von.clone().unwrap_or(Adresse {
        name: None,
        adresse: String::new(),
    });
    // Auf die eigene Nachricht antworten heisst: an deren Empfänger, nicht
    // an sich selbst. So antwortet man aus „Gesendet" heraus nach.
    let selbst_geschrieben = gleich(&von.adresse, eigene_adresse);

    let mut an: Vec<Adresse> = Vec::new();
    let mut kopie: Vec<Adresse> = Vec::new();
    match art {
        Schreibart::Antworten | Schreibart::AllenAntworten => {
            if selbst_geschrieben {
                an = kopf.an.clone();
            } else if !kopf.antwort_an.is_empty() {
                an = kopf.antwort_an.clone();
            } else if !von.adresse.is_empty() {
                an = vec![von.clone()];
            }
            if art == Schreibart::AllenAntworten {
                let weitere = if selbst_geschrieben {
                    kopf.kopie.clone()
                } else {
                    kopf.an.iter().chain(kopf.kopie.iter()).cloned().collect()
                };
                kopie = weitere;
            }
        }
        Schreibart::Weiterleiten | Schreibart::Neu => {}
    }
    // Die eigene Adresse fliegt raus, und niemand steht zweimal da — auch
    // nicht einmal in An und einmal in Kopie.
    // Eine Mail an sich selbst: Dann bleibt man eben drin, statt eine
    // Antwort ohne Empfänger vorzubelegen.
    let vorher = an.clone();
    an.retain(|adresse| !gleich(&adresse.adresse, eigene_adresse));
    if an.is_empty() {
        an = vorher;
    }
    an = ohne_doppelte(an, &[]);
    kopie.retain(|adresse| !gleich(&adresse.adresse, eigene_adresse));
    kopie = ohne_doppelte(kopie, &an);

    let betreff = match art {
        Schreibart::Weiterleiten => mit_praefix(&kopf.betreff, "Fwd:", ist_weiterleitung),
        _ => mit_praefix(&kopf.betreff, "Re:", threading::ist_antwort),
    };

    let text = match art {
        Schreibart::Weiterleiten => kopf.text.trim_end().to_owned(),
        _ => einruecken(&kopf.text),
    };

    Schreibvorlage {
        bezug_nachricht_id: Some(nachricht_id.to_owned()),
        an,
        kopie,
        betreff,
        zitat: Some(Zitat {
            von,
            an: kopf.an.clone(),
            kopie: kopf.kopie.clone(),
            betreff: kopf.betreff.clone(),
            gesendet_am: kopf.gesendet_am,
            text,
        }),
        anhaenge: if art == Schreibart::Weiterleiten {
            kopf.anhaenge.clone()
        } else {
            Vec::new()
        },
        ..leer
    }
}

fn gleich(links: &str, rechts: &str) -> bool {
    links.trim().eq_ignore_ascii_case(rechts.trim())
}

fn ohne_doppelte(liste: Vec<Adresse>, schon_da: &[Adresse]) -> Vec<Adresse> {
    let mut ergebnis: Vec<Adresse> = Vec::with_capacity(liste.len());
    for adresse in liste {
        let doppelt = ergebnis
            .iter()
            .chain(schon_da.iter())
            .any(|vorhanden| gleich(&vorhanden.adresse, &adresse.adresse));
        if !doppelt && !adresse.adresse.trim().is_empty() {
            ergebnis.push(adresse);
        }
    }
    ergebnis
}

fn mit_praefix(betreff: &str, praefix: &str, hat_schon: impl Fn(&str) -> bool) -> String {
    if betreff.trim().is_empty() {
        return praefix.to_owned();
    }
    if hat_schon(betreff) {
        betreff.to_owned()
    } else {
        format!("{praefix} {betreff}")
    }
}

/// „Fwd:", „Fw:" und das deutsche „WG:" zählen. Wer nur auf „Fwd:" prüft,
/// baut „Fwd: WG: Angebot".
fn ist_weiterleitung(betreff: &str) -> bool {
    let klein = betreff.trim_start().to_lowercase();
    ["fwd:", "fw:", "wg:"]
        .iter()
        .any(|praefix| klein.starts_with(praefix))
}

fn einruecken(text: &str) -> String {
    text.trim_end()
        .lines()
        .map(|zeile| {
            if zeile.is_empty() {
                ">".to_owned()
            } else {
                format!("> {zeile}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Zerlegt ein Empfängerfeld: „Name <a@b>, c@d; "Nachname, Vorname" <e@f>".
///
/// Ein Komma in Anführungszeichen oder spitzen Klammern trennt nicht. Was
/// keine Adresse ist, wird gemeldet und nicht still übergangen — sonst geht
/// eine Mail an zwei von drei Leuten, und niemand merkt es.
pub fn adressen_lesen(feld: &str) -> Ergebnis<Vec<Adresse>> {
    let mut stuecke = Vec::new();
    let mut aktuell = String::new();
    let mut in_anfuehrung = false;
    let mut in_klammer = false;
    for zeichen in feld.chars() {
        match zeichen {
            '"' => in_anfuehrung = !in_anfuehrung,
            '<' if !in_anfuehrung => in_klammer = true,
            '>' if !in_anfuehrung => in_klammer = false,
            ',' | ';' | '\n' if !in_anfuehrung && !in_klammer => {
                stuecke.push(std::mem::take(&mut aktuell));
                continue;
            }
            _ => {}
        }
        aktuell.push(zeichen);
    }
    stuecke.push(aktuell);

    let mut adressen = Vec::new();
    for stueck in stuecke {
        let stueck = stueck.trim();
        if stueck.is_empty() {
            continue;
        }
        let (name, adresse) = match (stueck.rfind('<'), stueck.ends_with('>')) {
            (Some(anfang), true) => {
                let name = stueck[..anfang].trim().trim_matches('"').trim();
                let adresse = stueck[anfang + 1..stueck.len() - 1].trim();
                ((!name.is_empty()).then(|| name.to_owned()), adresse)
            }
            _ => (None, stueck),
        };
        if !ist_adresse(adresse) {
            return Err(Fehler::Eingabe {
                grund: format!("„{stueck}“ ist keine E-Mail-Adresse."),
            });
        }
        adressen.push(Adresse {
            name,
            adresse: adresse.to_owned(),
        });
    }
    Ok(adressen)
}

fn ist_adresse(text: &str) -> bool {
    // Kein Punkt in der Domain verlangt: `postmaster@localhost` und Namen im
    // eigenen Netz sind gültig, und das eigene Testkonto heisst so.
    let Some((lokal, domain)) = text.split_once('@') else {
        return false;
    };
    !lokal.is_empty()
        && !domain.is_empty()
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !text.chars().any(|zeichen| {
            zeichen.is_whitespace() || matches!(zeichen, '<' | '>' | ',' | ';' | '"')
        })
}

/// Ein Anhang, der mitgeht — beim Weiterleiten aus der Rohfassung.
pub(crate) struct Beilage {
    pub dateiname: String,
    pub medientyp: String,
    pub inhalt: Vec<u8>,
}

/// Die echten Anhänge einer Nachricht, ohne Inline-Bilder: Die gehören zur
/// Signatur oder zum Layout des Originals und nicht in die Weiterleitung.
pub(crate) fn beilagen(rohdaten: &[u8]) -> Vec<Beilage> {
    let Some(nachricht) = MessageParser::default().parse(rohdaten) else {
        return Vec::new();
    };
    nachricht
        .attachments()
        .enumerate()
        .filter(|(_, teil)| !(teil.is_inline() || teil.content_id().is_some()))
        .map(|(stelle, teil)| Beilage {
            dateiname: teil
                .attachment_name()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Anhang-{}", stelle + 1)),
            medientyp: teil
                .content_type()
                .map(|typ| match typ.subtype() {
                    Some(untertyp) => format!("{}/{}", typ.ctype(), untertyp),
                    None => typ.ctype().to_owned(),
                })
                .unwrap_or_else(|| "application/octet-stream".to_owned()),
            inhalt: teil.decoded().into_owned(),
        })
        .collect()
}

/// Alles, was in die fertige Nachricht geht.
pub(crate) struct Ausgang<'a> {
    pub von_name: Option<&'a str>,
    pub von_adresse: &'a str,
    pub an: &'a [Adresse],
    pub kopie: &'a [Adresse],
    pub blindkopie: &'a [Adresse],
    pub betreff: &'a str,
    pub text: &'a str,
    /// Die Message-Id der Nachricht, auf die geantwortet wird.
    pub bezug: Option<&'a str>,
    /// Die bisherige Kette. Die Kennung des Bezugs kommt ans Ende.
    pub references: &'a [String],
    pub beilagen: &'a [Beilage],
    pub gesendet_am: i64,
}

/// Baut die fertige Nachricht und gibt sie samt Message-Id zurück.
///
/// `mit_blindkopie`: Nur für die Kopie in „Gesendet". In der versandten
/// Fassung darf die Blindkopie nicht im Kopf stehen — sonst ist sie keine.
/// Die Empfänger der Blindkopie bekommen die Mail über den Umschlag, nicht
/// über den Kopf.
pub(crate) fn bauen(ausgang: &Ausgang<'_>, mit_blindkopie: bool) -> (Vec<u8>, String) {
    let eigene_kennung = format!(
        "{}.{}@rustymail",
        ausgang.gesendet_am,
        // Kein Zufall: Dieselbe Eingabe muss dieselbe Nachricht ergeben,
        // sonst lässt sich ein Sendevorgang nicht wiederholen, ohne eine
        // zweite Mail zu erzeugen — und die Kopie in „Gesendet" bekäme eine
        // andere Kennung als die versandte Mail.
        ausgang.von_adresse.replace(['@', '.'], "-")
    );

    let mut kette: Vec<String> = ausgang
        .references
        .iter()
        .map(|eintrag| threading::saeubere_id(eintrag))
        .collect();
    if let Some(bezug) = ausgang.bezug {
        let sauber = threading::saeubere_id(bezug);
        if !kette.contains(&sauber) {
            kette.push(sauber);
        }
    }

    // Ohne Namen nur die Adresse — nicht `"post@x.de" <post@x.de>`.
    let von = match ausgang
        .von_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        Some(name) => {
            Kopfadresse::new_address(Some(name.to_owned()), ausgang.von_adresse.to_owned())
        }
        None => Kopfadresse::new_address(None::<String>, ausgang.von_adresse.to_owned()),
    };
    let mut bauer = MessageBuilder::new()
        .from(von)
        .subject(ausgang.betreff)
        .message_id(eigene_kennung.clone())
        .date(ausgang.gesendet_am / 1000)
        .text_body(ausgang.text);

    if !ausgang.an.is_empty() {
        bauer = bauer.to(liste(ausgang.an));
    }
    if !ausgang.kopie.is_empty() {
        bauer = bauer.cc(liste(ausgang.kopie));
    }
    if mit_blindkopie && !ausgang.blindkopie.is_empty() {
        bauer = bauer.bcc(liste(ausgang.blindkopie));
    }
    if let Some(bezug) = ausgang.bezug {
        bauer = bauer.in_reply_to(threading::saeubere_id(bezug));
    }
    if !kette.is_empty() {
        bauer = bauer.references(kette);
    }
    for beilage in ausgang.beilagen {
        bauer = bauer.attachment(
            beilage.medientyp.clone(),
            beilage.dateiname.clone(),
            beilage.inhalt.as_slice(),
        );
    }

    (bauer.write_to_vec().unwrap_or_default(), eigene_kennung)
}

fn liste(adressen: &[Adresse]) -> Kopfadresse<'_> {
    Kopfadresse::new_list(
        adressen
            .iter()
            .map(|adresse| {
                Kopfadresse::new_address(adresse.name.as_deref(), adresse.adresse.as_str())
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adr(adresse: &str) -> Adresse {
        Adresse {
            name: None,
            adresse: adresse.to_owned(),
        }
    }

    fn kopf(von: &str, an: &[&str], kopie: &[&str], betreff: &str) -> Kopf {
        Kopf {
            von: Some(adr(von)),
            antwort_an: Vec::new(),
            an: an.iter().map(|a| adr(a)).collect(),
            kopie: kopie.iter().map(|a| adr(a)).collect(),
            betreff: betreff.to_owned(),
            gesendet_am: 1_700_000_000_000,
            message_id: Some("<zweite@beispiel.de>".into()),
            references: vec!["<erste@beispiel.de>".into()],
            text: "Hallo\n\nGruss".into(),
            anhaenge: Vec::new(),
        }
    }

    fn adressen_von(liste: &[Adresse]) -> Vec<&str> {
        liste.iter().map(|a| a.adresse.as_str()).collect()
    }

    const ICH: &str = "ich@beispiel.de";

    #[test]
    fn ohne_absendername_steht_nur_die_adresse_im_von() {
        let leer: Vec<Adresse> = Vec::new();
        let an = vec![Adresse {
            name: None,
            adresse: "kunde@beispiel.de".into(),
        }];
        let ausgang = Ausgang {
            von_name: None,
            von_adresse: "post@beispiel.de",
            an: &an,
            kopie: &leer,
            blindkopie: &leer,
            betreff: "Hallo",
            text: "Text",
            bezug: None,
            references: &[],
            beilagen: &[],
            gesendet_am: 1_797_000_000_000,
        };
        let (roh, _) = bauen(&ausgang, false);
        let text = String::from_utf8_lossy(&roh);
        let von = text
            .lines()
            .find(|zeile| zeile.starts_with("From:"))
            .expect("From");
        assert_eq!(von.trim(), "From: <post@beispiel.de>");
    }

    #[test]
    fn antworten_geht_an_den_absender() {
        let k = kopf(
            "kunde@beispiel.de",
            &[ICH, "kollege@beispiel.de"],
            &[],
            "Angebot",
        );
        let v = vorlage(Schreibart::Antworten, "k", ICH, Some(("n", &k)));
        assert_eq!(adressen_von(&v.an), ["kunde@beispiel.de"]);
        assert!(v.kopie.is_empty());
        assert_eq!(v.betreff, "Re: Angebot");
    }

    #[test]
    fn reply_to_hat_vorrang_vor_dem_absender() {
        let mut k = kopf("newsletter@beispiel.de", &[ICH], &[], "Neu");
        k.antwort_an = vec![adr("antworten@beispiel.de")];
        let v = vorlage(Schreibart::Antworten, "k", ICH, Some(("n", &k)));
        assert_eq!(adressen_von(&v.an), ["antworten@beispiel.de"]);
    }

    #[test]
    fn allen_antworten_ohne_mich_und_ohne_doppelte() {
        let k = kopf(
            "kunde@beispiel.de",
            &["ICH@Beispiel.de", "kollege@beispiel.de"],
            &[
                "kunde@beispiel.de",
                "chefin@beispiel.de",
                "kollege@beispiel.de",
            ],
            "Angebot",
        );
        let v = vorlage(Schreibart::AllenAntworten, "k", ICH, Some(("n", &k)));
        assert_eq!(adressen_von(&v.an), ["kunde@beispiel.de"]);
        assert_eq!(
            adressen_von(&v.kopie),
            ["kollege@beispiel.de", "chefin@beispiel.de"]
        );
    }

    #[test]
    fn auf_die_eigene_mail_antworten_geht_an_deren_empfaenger() {
        let k = kopf(
            ICH,
            &["kunde@beispiel.de"],
            &["chefin@beispiel.de"],
            "Angebot",
        );
        let v = vorlage(Schreibart::AllenAntworten, "k", ICH, Some(("n", &k)));
        assert_eq!(adressen_von(&v.an), ["kunde@beispiel.de"]);
        assert_eq!(adressen_von(&v.kopie), ["chefin@beispiel.de"]);
    }

    #[test]
    fn das_re_wird_nicht_gestapelt_auch_nicht_auf_deutsch() {
        let v = vorlage(
            Schreibart::Antworten,
            "k",
            ICH,
            Some(("n", &kopf("a@b.de", &[], &[], "AW: Angebot"))),
        );
        assert_eq!(v.betreff, "AW: Angebot");
        let v = vorlage(
            Schreibart::Antworten,
            "k",
            ICH,
            Some(("n", &kopf("a@b.de", &[], &[], "Re: Angebot"))),
        );
        assert_eq!(v.betreff, "Re: Angebot");
    }

    #[test]
    fn weiterleiten_hat_keinen_empfaenger_und_ein_fwd() {
        let v = vorlage(
            Schreibart::Weiterleiten,
            "k",
            ICH,
            Some(("n", &kopf("a@b.de", &[ICH], &[], "Angebot"))),
        );
        assert!(v.an.is_empty() && v.kopie.is_empty());
        assert_eq!(v.betreff, "Fwd: Angebot");
        let v = vorlage(
            Schreibart::Weiterleiten,
            "k",
            ICH,
            Some(("n", &kopf("a@b.de", &[ICH], &[], "WG: Angebot"))),
        );
        assert_eq!(v.betreff, "WG: Angebot");
    }

    #[test]
    fn das_zitat_ist_eingerueckt_und_leere_zeilen_auch() {
        let v = vorlage(
            Schreibart::Antworten,
            "k",
            ICH,
            Some(("n", &kopf("a@b.de", &[], &[], "x"))),
        );
        assert_eq!(v.zitat.expect("zitat").text, "> Hallo\n>\n> Gruss");
    }

    #[test]
    fn adressen_mit_namen_kommas_und_semikolons() {
        let liste = adressen_lesen(
            "Kunde <kunde@beispiel.de>, \"Henneberg, Bastian\" <b@beispiel.de>; c@beispiel.de,",
        )
        .expect("lesbar");
        assert_eq!(
            adressen_von(&liste),
            ["kunde@beispiel.de", "b@beispiel.de", "c@beispiel.de"]
        );
        assert_eq!(liste[1].name.as_deref(), Some("Henneberg, Bastian"));
    }

    #[test]
    fn eine_kaputte_adresse_wird_gemeldet_nicht_verschluckt() {
        let fehler = adressen_lesen("a@beispiel.de, kollege").expect_err("muss scheitern");
        assert!(fehler.to_string().contains("kollege"), "{fehler}");
        assert!(adressen_lesen("@beispiel.de").is_err());
        assert!(adressen_lesen("a@").is_err());
        assert!(adressen_lesen("a b@beispiel.de").is_err());
        assert!(adressen_lesen("postmaster@localhost").is_ok());
        assert!(adressen_lesen("").expect("leer ist erlaubt").is_empty());
    }

    fn ausgang<'a>(
        an: &'a [Adresse],
        bcc: &'a [Adresse],
        bezug: Option<&'a str>,
        kette: &'a [String],
    ) -> Ausgang<'a> {
        Ausgang {
            von_name: Some("Bastian"),
            von_adresse: ICH,
            an,
            kopie: &[],
            blindkopie: bcc,
            betreff: "Re: Angebot",
            text: "Mache ich.",
            bezug,
            references: kette,
            beilagen: &[],
            gesendet_am: 1_700_000_000_000,
        }
    }

    fn als_text(rohdaten: &[u8]) -> String {
        String::from_utf8_lossy(rohdaten).to_string()
    }

    #[test]
    fn eine_antwort_traegt_bezug_und_kette() {
        let an = [adr("kunde@beispiel.de")];
        let kette = vec!["<erste@beispiel.de>".to_owned()];
        let (roh, _) = bauen(
            &ausgang(&an, &[], Some("<zweite@beispiel.de>"), &kette),
            false,
        );
        let text = als_text(&roh);
        assert!(text.contains("In-Reply-To: <zweite@beispiel.de>"), "{text}");
        let zeile = text
            .lines()
            .find(|z| z.starts_with("References:"))
            .unwrap_or_default();
        assert!(
            zeile.contains("erste@beispiel.de") && zeile.contains("zweite@beispiel.de"),
            "{text}"
        );
    }

    #[test]
    fn der_bezug_steht_nicht_zweimal_in_der_kette() {
        let an = [adr("kunde@beispiel.de")];
        let kette = vec!["<zweite@beispiel.de>".to_owned()];
        let (roh, _) = bauen(
            &ausgang(&an, &[], Some("zweite@beispiel.de"), &kette),
            false,
        );
        let text = als_text(&roh);
        let zeile = text
            .lines()
            .find(|z| z.starts_with("References:"))
            .unwrap_or_default();
        assert_eq!(zeile.matches("zweite@beispiel.de").count(), 1, "{zeile}");
    }

    #[test]
    fn die_blindkopie_steht_nur_in_der_ablage() {
        let an = [adr("kunde@beispiel.de")];
        let bcc = [adr("geheim@beispiel.de")];
        let (versand, kennung_versand) = bauen(&ausgang(&an, &bcc, None, &[]), false);
        let (ablage, kennung_ablage) = bauen(&ausgang(&an, &bcc, None, &[]), true);
        assert!(!als_text(&versand).contains("geheim@beispiel.de"));
        assert!(als_text(&ablage).contains("geheim@beispiel.de"));
        // Dieselbe Mail — sonst passt die Kopie in „Gesendet" nicht zur
        // versandten, und der Verlauf zeigt sie zweimal.
        assert_eq!(kennung_versand, kennung_ablage);
    }

    #[test]
    fn weitergeleitete_anhaenge_kommen_wieder_heraus() {
        let an = [adr("kunde@beispiel.de")];
        let beilagen = [Beilage {
            dateiname: "zahlen.csv".into(),
            medientyp: "text/csv".into(),
            inhalt: b"a;b\n1;2\n".to_vec(),
        }];
        let mut a = ausgang(&an, &[], None, &[]);
        a.beilagen = &beilagen;
        let (roh, _) = bauen(&a, false);
        let wieder = beilagen_aus(&roh);
        assert_eq!(wieder, [("zahlen.csv".to_owned(), b"a;b\n1;2\n".to_vec())]);
    }

    fn beilagen_aus(roh: &[u8]) -> Vec<(String, Vec<u8>)> {
        beilagen(roh)
            .into_iter()
            .map(|b| (b.dateiname, b.inhalt))
            .collect()
    }

    #[test]
    fn der_kopf_liest_was_die_vorlage_braucht() {
        let an = [adr("kunde@beispiel.de")];
        let kette = vec!["<erste@beispiel.de>".to_owned()];
        let (roh, kennung) = bauen(
            &ausgang(&an, &[], Some("<zweite@beispiel.de>"), &kette),
            false,
        );
        let k = kopf_lesen(&roh, "n").expect("lesbar");
        assert_eq!(k.von.expect("von").adresse, ICH);
        assert_eq!(adressen_von(&k.an), ["kunde@beispiel.de"]);
        assert_eq!(k.message_id.as_deref(), Some(kennung.as_str()));
        assert_eq!(k.references, ["erste@beispiel.de", "zweite@beispiel.de"]);
        assert_eq!(k.text.trim(), "Mache ich.");
        assert_eq!(k.gesendet_am, 1_700_000_000_000);
    }
}
