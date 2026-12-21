//! Eine Mail, wie nanohive sie bekommt.
//!
//! Alles entsteht allein aus der Rohfassung. Geht eine Mail nach einem Absturz
//! noch einmal hin, ist sie deshalb auf das Byte dieselbe; eine andere unter
//! derselben Id lehnte nanohive ab.
//!
//! Die Kategorie ist immer `unsure`. Sortieren wird nanohive selbst.

use mail_beweis::{Headers, Schreiber};
use mail_parser::{AddressList, DateTime, Message, MessageParser, TextList};
use mail_proto::pruefsumme;
use serde_json::{Value, json};

use crate::ablage::{Antwortziel, Merkzettel};

/// Die längste Zeile, die nanohive nimmt, in Byte.
const ZEILE_HOECHSTENS: usize = 998;
/// Die längste Adresse (RFC 5321, Abschnitt 4.5.3.1), in Byte.
const ADRESSE_HOECHSTENS: usize = 320;
/// So viel vom Namen, den sich ein Absender selbst gibt, in Zeichen.
const NAME_HOECHSTENS: usize = 60;
const ANHAENGE_HOECHSTENS: usize = 100;
/// So viel bleibt von einer Mail, die nanohive zu groß war, in Byte. Das
/// passt auch dann, wenn JSON jedes Zeichen maskiert.
const KURZER_TEXT: usize = 4096;
const KURZER_BETREFF: usize = 200;

pub struct Post {
    pub zettel: Merkzettel,
    /// Was nanohive erfährt, ohne das Gespräch.
    gesagt: Value,
}

impl Post {
    /// Liest die Rohfassung. Der Text bekommt höchstens `max_text` Byte. Ohne
    /// `zeuge` (Schreiber und Empfangsserver) gilt kein Absender als bewiesen.
    pub fn lesen(roh: &[u8], max_text: usize, zeuge: Option<(Schreiber, &str)>) -> Self {
        let koepfe = Headers::of(roh);
        // Was niemand zerlegen kann, ist eine Mail ohne Text und erreicht
        // trotzdem einen Menschen.
        let mail = MessageParser::default().parse(roh).unwrap_or_default();
        let (name, adresse) = absender(mail.from());
        let antwort_an = absender(mail.reply_to())
            .1
            .or_else(|| adresse.clone())
            .unwrap_or_default();
        let betreff = mail.subject().unwrap_or_default();
        let text = mail.body_text(0).unwrap_or_default();
        let gezeigt = kuerzen(&text, max_text);

        let mut gesagt = json!({
            "category": "unsure",
            "from": absender_gezeigt(name.as_deref(), adresse.as_deref()),
            "subject": kuerzen(betreff, ZEILE_HOECHSTENS),
            "received_at": empfangen_am(&mail, &koepfe),
            "text": gezeigt,
            "truncated": gezeigt.len() < text.len(),
            "attachments": anhaenge(&mail),
        });
        if !antwort_an.is_empty() {
            gesagt["reply_to"] = antwort_an.as_str().into();
        }
        Self {
            zettel: Merkzettel {
                id: pruefsumme(roh),
                absender: adresse.filter(|adresse| bewiesen(&koepfe, zeuge, adresse)),
                antwort: Antwortziel {
                    an: antwort_an,
                    betreff: betreff.to_owned(),
                    message_id: mail.message_id().map(str::to_owned),
                    kette: kette(&mail),
                },
            },
            gesagt,
        }
    }

    pub fn nachricht(&self, gespraech: &str) -> Value {
        let mut gesagt = self.gesagt.clone();
        gesagt["conversation"] = gespraech.into();
        gesagt
    }

    /// Dieselbe Mail gekürzt und ohne Anhangliste, für eine, die nanohive zu
    /// groß war: Als JSON kann der Text sechsmal so lang werden.
    pub fn kurz(&self, gespraech: &str) -> Value {
        let mut gesagt = self.nachricht(gespraech);
        for (feld, hoechstens) in [("text", KURZER_TEXT), ("subject", KURZER_BETREFF)] {
            gesagt[feld] = kuerzen(gesagt[feld].as_str().unwrap_or_default(), hoechstens).into();
        }
        gesagt["attachments"] = json!([]);
        gesagt["truncated"] = true.into();
        gesagt
    }
}

/// Name und Adresse, wenn genau einer genannt ist.
fn absender(von: Option<AddressList<'_>>) -> (Option<String>, Option<String>) {
    let Some(von) = von else {
        return (None, None);
    };
    let mut alle = von.mailboxes();
    match (alle.next(), alle.next()) {
        (Some(einer), None) => (
            einer.name().map(str::to_owned),
            einer
                .address()
                .filter(|adresse| ist_schlicht(adresse))
                .map(str::to_lowercase),
        ),
        _ => (None, None),
    }
}

/// Ob ein Mensch die Adresse ganz sieht und für genau eine hält: ein Wort aus
/// sichtbaren Zeichen, ohne eines, das zwei trennt. Wer eine Antwort freigibt,
/// liest sie zuerst.
fn ist_schlicht(adresse: &str) -> bool {
    adresse.len() <= ADRESSE_HOECHSTENS
        && adresse.contains('@')
        && adresse
            .chars()
            .all(|z| z.is_alphanumeric() || (z.is_ascii_graphic() && !"<>()[],;:\\\"".contains(z)))
}

/// Die Adresse zuerst, damit kein langer Name sie aus dem Blick schiebt. Der
/// Name verliert die Zeichen, an denen man eine Adresse erkennt.
fn absender_gezeigt(name: Option<&str>, adresse: Option<&str>) -> String {
    let adresse = adresse.unwrap_or("unbekannt");
    let Some(name) = name else {
        return adresse.to_owned();
    };
    let name: String = name
        .chars()
        .map(|z| if "<>()[]".contains(z) { ' ' } else { z })
        .take(NAME_HOECHSTENS)
        .collect();
    format!("{adresse} ({})", name.trim())
}

/// Ob der eigene Server bewiesen hat, dass die Mail von `adresse` kommt. Nur
/// über `prove_by`: `prove` lässt sich auf einem Stalwart von jedem täuschen,
/// der dort ein Konto hat.
fn bewiesen(koepfe: &Headers, zeuge: Option<(Schreiber, &str)>, adresse: &str) -> bool {
    adresse
        .rsplit_once('@')
        .zip(zeuge)
        .is_some_and(|((_, domain), (schreiber, server))| {
            koepfe.prove_by(schreiber, server, domain)
        })
}

/// Wann der eigene Server die Mail annahm, nach dem obersten `Received`. Ohne
/// eines gilt die Zeit des Absenders, und nie die jetzige: Noch einmal
/// übergeben, muss die Mail dasselbe sagen.
fn empfangen_am(mail: &Message<'_>, koepfe: &Headers) -> String {
    let angenommen = koepfe.all("received").next().and_then(|received| {
        let (_, zeit) = received.rsplit_once(';')?;
        let datiert = format!("Date: {}\r\n\r\n", zeit.trim());
        Some(
            MessageParser::default()
                .parse(datiert.as_bytes())?
                .date()?
                .to_timestamp(),
        )
    });
    let sekunden = angenommen
        .or_else(|| mail.date().map(|zeit| zeit.to_timestamp()))
        // RFC 3339 kennt nur vierstellige Jahre.
        .filter(|sekunden| (0..=253_402_300_799).contains(sekunden))
        .unwrap_or_default();
    DateTime::from_timestamp(sekunden).to_rfc3339()
}

fn anhaenge(mail: &Message<'_>) -> Vec<Value> {
    mail.attachments()
        .take(ANHAENGE_HOECHSTENS)
        .map(|teil| {
            let inhalt = teil.decoded();
            let art = teil.content_type().map_or_else(
                || "application/octet-stream".to_owned(),
                |art| {
                    format!(
                        "{}/{}",
                        art.ctype(),
                        art.subtype().unwrap_or("octet-stream")
                    )
                },
            );
            json!({
                "name": kuerzen(teil.attachment_name().unwrap_or("ohne Namen"), ZEILE_HOECHSTENS),
                "type": kuerzen(&art, ZEILE_HOECHSTENS),
                "bytes": inhalt.len(),
                "sha256": pruefsumme(&inhalt),
            })
        })
        .collect()
}

/// Die Message-Ids der Mails davor, die älteste zuerst.
fn kette(mail: &Message<'_>) -> Vec<String> {
    let ids = |liste: Option<TextList<'_>>| -> Vec<String> {
        liste
            .iter()
            .flat_map(TextList::iter)
            .map(str::to_owned)
            .collect()
    };
    let mut alle = ids(mail.references());
    for id in ids(mail.in_reply_to()) {
        if !alle.contains(&id) {
            alle.push(id);
        }
    }
    alle
}

/// So viel von `text`, wie in `hoechstens` Byte passt, zwischen zwei Zeichen
/// getrennt.
fn kuerzen(text: &str, hoechstens: usize) -> &str {
    let ende = (0..=hoechstens.min(text.len()))
        .rev()
        .find(|stelle| text.is_char_boundary(*stelle))
        .unwrap_or(0);
    &text[..ende]
}

#[cfg(test)]
#[path = "post_tests.rs"]
mod tests;
