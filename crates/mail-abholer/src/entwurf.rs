//! Eine freigegebene Antwort als Entwurf beim Server ablegen — genau einmal.
//!
//! Ein Agent schlägt eine Antwort vor, ein Mensch gibt sie frei, und sie soll
//! im Ordner „Entwürfe" liegen, wo jedes Gerät sie findet. Gesendet wird hier
//! nichts.
//!
//! Einmal versuchen, am Namen wiederfinden, **nie wiederholen**. Lieber fehlt
//! eine Antwort, als dass sie zweimal daliegt. Deshalb steht die Aktion in der
//! Message-Id: Nach einem Absturz sagt [`liegt`], ob der Entwurf noch ankam.
//!
//! [`Antwort::bauen`] schreibt nur Text. Wer mehr will, baut selbst und legt
//! mit [`ablegen`] ab, unter dem Namen aus [`message_id`].

use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as Kopfadresse;
use mail_proto::bezug::{ist_antwort, saeubere_id};
use mail_proto::rolle::ordner_mit_rolle;
use mail_proto::{Anschrift, Flagge, Fundlage, Kontobackend, Protokollfehler};

use crate::fehler::{Ergebnis, Fehler};

/// So viele der neuesten Entwürfe werden durchgesehen, wenn die Suche des
/// Servers kein sicheres Nein gibt.
const NACHSEHEN_IN: u32 = 200;

/// Was über einen Entwurf in „Entwürfe" feststeht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lage {
    /// Er liegt dort: Der Server fand ihn, oder er steht in den neuesten
    /// Kopfzeilen.
    Da,
    /// Er liegt sicher nicht dort: Der ganze Ordner ist befragt, oder es gibt
    /// keinen Ordner „Entwürfe".
    NichtDa,
    /// Nicht gefunden, aber nicht alles befragt: Die Suche des Servers sagt
    /// nichts Sicheres, und der Ordner ist größer als das, was nachgesehen
    /// wurde.
    Unklar,
}

/// Was abzulegen ist. Empfänger und Bezug hat der Aufrufer gespeichert, als er
/// die Mail übergab: Genau diesen Empfänger hat der Mensch freigegeben.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Antwort<'a> {
    /// Die Id der Aktion. Aus ihr wird die Message-Id.
    pub aktion_id: &'a str,
    pub von_name: Option<&'a str>,
    pub von_adresse: &'a str,
    pub an: &'a [Anschrift],
    /// Der Betreff der beantworteten Mail. Das „Re:" kommt davor.
    pub betreff: &'a str,
    /// Der Text ohne Signatur.
    pub text: &'a str,
    /// Eine Signatur als Text, mit oder ohne „-- " davor.
    pub signatur: Option<&'a str>,
    /// Die Message-Id der beantworteten Mail.
    pub antwort_auf: Option<&'a str>,
    /// Deren `References`.
    pub kette: &'a [String],
    /// Unix-Millisekunden.
    pub am: i64,
}

/// Eine fertige Nachricht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entwurf {
    /// Dieselbe wie in `roh`, ohne spitze Klammern.
    pub message_id: String,
    pub roh: Vec<u8>,
    /// Unix-Millisekunden.
    pub am: i64,
}

/// Wie das Ablegen ausging. Ein `Err` daneben heißt immer: Es ist sicher
/// nichts geschehen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Antwortablage {
    Abgelegt,
    /// Beim Ablegen ging etwas schief, und der Entwurf ist nicht zu finden.
    /// Oder schon vorher liess sich nicht sicher nachsehen, ob er aus einem
    /// früheren Versuch daliegt. Er kann trotzdem daliegen. Ein Mensch sieht nach; noch einmal
    /// ablegen darf man ihn nicht.
    Unklar {
        grund: String,
    },
}

impl Antwort<'_> {
    /// Ob sich daraus ein Entwurf machen lässt, und wie er heißt.
    pub fn pruefen(&self) -> Ergebnis<String> {
        let message_id = message_id(self.aktion_id)?;
        let eingabe = |grund: String| Err(Fehler::Eingabe { grund });
        if self.an.is_empty() {
            return eingabe("Die Antwort hat keinen Empfänger.".into());
        }
        if let Some(schlecht) = self.an.iter().find(|an| !adresse_taugt(&an.adresse)) {
            return eingabe(format!(
                "„{}“ ist keine E-Mail-Adresse.",
                einzeilig(&schlecht.adresse)
            ));
        }
        if self.text.trim().is_empty() {
            return eingabe("Die Antwort hat keinen Text.".into());
        }
        Ok(message_id)
    }

    /// Die Nachricht als reiner Text.
    pub fn bauen(&self) -> Ergebnis<Entwurf> {
        let message_id = self.pruefen()?;
        let mut text = text_sauber(self.text);
        if let Some(block) = self.signatur.and_then(signaturblock) {
            text = format!("{text}\n\n{block}");
        }
        let bezug = self.antwort_auf.and_then(bezug_sauber);
        let mut kette: Vec<String> = self
            .kette
            .iter()
            .filter_map(|id| bezug_sauber(id))
            .collect();
        if let Some(bezug) = &bezug
            && !kette.contains(bezug)
        {
            kette.push(bezug.clone());
        }

        // Ohne Namen nur die Adresse — nicht `"post@x.de" <post@x.de>`.
        let von_name = self.von_name.map(einzeilig).filter(|name| !name.is_empty());
        let an = self
            .an
            .iter()
            .map(|an| Kopfadresse::new_address(an.name.as_deref().map(einzeilig), &*an.adresse))
            .collect();
        let mut bauer = MessageBuilder::new()
            .from(Kopfadresse::new_address(von_name, self.von_adresse))
            .subject(antwortbetreff(self.betreff))
            .message_id(message_id.clone())
            .date(self.am / 1000)
            .text_body(text)
            .to(Kopfadresse::new_list(an));
        if let Some(bezug) = bezug {
            bauer = bauer.in_reply_to(bezug);
        }
        if !kette.is_empty() {
            bauer = bauer.references(kette);
        }
        let roh = bauer.write_to_vec().map_err(|fehler| Fehler::Unerwartet {
            grund: format!("Der Entwurf lässt sich nicht schreiben: {fehler}"),
        })?;
        Ok(Entwurf {
            message_id,
            roh,
            am: self.am,
        })
    }
}

/// Legt den Entwurf in „Entwürfe" ab. Liegt er unter diesem Namen schon da,
/// geschieht nichts, und die Antwort ist `Abgelegt`.
///
/// Je Aktion einmal zu rufen, nie zweimal zugleich. Wer nicht weiß, wie ein
/// früherer Aufruf ausging, fragt [`liegt`]: Einen Entwurf, den inzwischen
/// jemand gesendet oder gelöscht hat, legte ein zweiter Aufruf neu an.
pub async fn ablegen(backend: &dyn Kontobackend, entwurf: &Entwurf) -> Ergebnis<Antwortablage> {
    let pfad = match ordner_mit_rolle(&backend.ordner().await?, "drafts") {
        Some(pfad) => pfad,
        None => backend.entwuerfe_ordner_anlegen().await?,
    };
    ablegen_in(backend, &pfad, entwurf).await
}

/// Liegt der Entwurf `message_id` in „Entwürfe"? Für das Aufräumen nach einem
/// Absturz: [`Lage::Da`] heißt erledigt. [`Lage::NichtDa`] heißt nur, dass er
/// jetzt nicht dort liegt — er kann auch schon geändert, gesendet oder gelöscht
/// sein. [`Lage::Unklar`] heißt, es ließ sich nicht sicher nachsehen.
pub async fn liegt(backend: &dyn Kontobackend, message_id: &str) -> Ergebnis<Lage> {
    match ordner_mit_rolle(&backend.ordner().await?, "drafts") {
        Some(pfad) => Ok(liegt_in(backend, &pfad, message_id).await?),
        None => Ok(Lage::NichtDa),
    }
}

async fn ablegen_in(
    backend: &dyn Kontobackend,
    pfad: &str,
    entwurf: &Entwurf,
) -> Ergebnis<Antwortablage> {
    let message_id = &entwurf.message_id;
    match liegt_in(backend, pfad, message_id).await? {
        Lage::Da => return Ok(Antwortablage::Abgelegt),
        Lage::NichtDa => {}
        // Sie kann aus einem früheren Versuch schon dort liegen, hinter dem,
        // was der Server durchsuchen liess. Ein zweites Mal ablegen hiesse
        // womöglich doppelt.
        Lage::Unklar => {
            tracing::warn!(%message_id, "nicht sicher nachzusehen, ob die Antwort schon liegt");
            return Ok(Antwortablage::Unklar {
                grund: "Im Ordner „Entwürfe“ lässt sich nicht sicher nachsehen, ob die \
                        Antwort schon liegt."
                    .to_owned(),
            });
        }
    }
    let fehler = match backend
        .anhaengen(
            pfad,
            &entwurf.roh,
            entwurf.am,
            &[Flagge::Entwurf, Flagge::Gelesen],
        )
        .await
    {
        Ok(()) => return Ok(Antwortablage::Abgelegt),
        // Ohne Anmeldung kam der Befehl nie beim Server an.
        Err(fehler @ Protokollfehler::AnmeldungAbgelehnt(_)) => return Err(fehler.into()),
        Err(fehler) => fehler,
    };
    // Die Verbindung kann gerissen sein, nachdem der Server die Nachricht
    // schon hatte.
    match liegt_in(backend, pfad, message_id).await {
        Ok(Lage::Da) => Ok(Antwortablage::Abgelegt),
        Ok(Lage::NichtDa | Lage::Unklar) | Err(_) => {
            tracing::warn!(%message_id, %fehler, "unklar, ob die Antwort abgelegt ist");
            Ok(Antwortablage::Unklar {
                grund: fehler.to_string(),
            })
        }
    }
}

/// Erst die Suche des Servers. Kann sie nur „unklar" sagen, die neuesten
/// Kopfzeilen: Hat der Ordner nicht mehr, steht damit das Nein fest.
async fn liegt_in(
    backend: &dyn Kontobackend,
    pfad: &str,
    message_id: &str,
) -> mail_proto::Ergebnis<Lage> {
    match backend.nach_message_id(pfad, message_id).await? {
        Fundlage::Gefunden(_) => return Ok(Lage::Da),
        Fundlage::NichtDa => return Ok(Lage::NichtDa),
        Fundlage::Unklar => {}
    }
    let seite = backend.kopfzeilen(pfad, None, NACHSEHEN_IN).await?;
    Ok(
        if seite
            .kopfzeilen
            .iter()
            .any(|kopf| kopf.message_id.as_deref() == Some(message_id))
        {
            Lage::Da
        } else if seite.weiter_ab.is_none() {
            Lage::NichtDa
        } else {
            Lage::Unklar
        },
    )
}

/// Ohne spitze Klammern. Eine Id mit anderen Zeichen wird abgelehnt statt
/// bereinigt: Zwei Aktionen könnten sonst denselben Namen bekommen.
///
/// Der Name ist fest. Ein anderer fände nach einem Wechsel des Dienstes nicht,
/// was der vorige ablegte.
pub fn message_id(aktion_id: &str) -> Ergebnis<String> {
    let erlaubt = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    if aktion_id.is_empty() || aktion_id.len() > 128 || !aktion_id.bytes().all(erlaubt) {
        return Err(Fehler::Eingabe {
            grund: format!("„{aktion_id}“ taugt nicht als Id einer Aktion."),
        });
    }
    Ok(format!("nanohive-{aktion_id}@rustymail"))
}

/// Mit „Re:" davor, wenn der Betreff noch keines trägt.
pub fn antwortbetreff(betreff: &str) -> String {
    let betreff = einzeilig(betreff);
    if betreff.is_empty() {
        "Re:".to_owned()
    } else if ist_antwort(&betreff) {
        betreff
    } else {
        format!("Re: {betreff}")
    }
}

pub fn text_sauber(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end().to_owned()
}

/// Betreff und Empfänger stammen aus einer fremden Mail. Ein Zeilenumbruch
/// darin wäre in der neuen eine eigene Kopfzeile.
pub fn einzeilig(text: &str) -> String {
    text.replace(char::is_control, " ").trim().to_owned()
}

/// Wie [`einzeilig`], für Message-Ids: Was keine ist, fällt weg.
pub fn bezug_sauber(id: &str) -> Option<String> {
    let id = saeubere_id(id);
    (!id.is_empty()
        && id
            .chars()
            .all(|z| !z.is_whitespace() && !z.is_control() && !matches!(z, '<' | '>')))
    .then_some(id)
}

fn adresse_taugt(adresse: &str) -> bool {
    adresse
        .split_once('@')
        .is_some_and(|(lokal, domain)| !lokal.is_empty() && !domain.is_empty())
        && !adresse
            .chars()
            .any(|z| z.is_whitespace() || z.is_control() || matches!(z, '<' | '>' | ',' | ';'))
}

/// Die Signatur mit ihrem Trenner. „-- " mit Leerzeichen am Ende ist die
/// Marke (RFC 3676 §4.3), an der andere Programme sie erkennen und beim
/// Antworten weglassen. Wer sie schon mit eingetippt hat, bekommt sie nicht
/// doppelt.
pub fn signaturblock(signatur: &str) -> Option<String> {
    let text = signatur.trim_matches(['\n', '\r']).trim_end();
    let text = match text.split_once('\n') {
        Some((erste, rest)) if erste.trim_end() == "--" => rest,
        None if text == "--" => "",
        _ => text,
    };
    (!text.trim().is_empty()).then(|| format!("-- \n{text}"))
}

#[cfg(test)]
#[path = "entwurf_tests.rs"]
pub(crate) mod tests;
