//! Ein Vorschlag, wie nanohive ihn nennt, und seine Prüfsumme.

use serde::Deserialize;
use serde_json::Value;

/// Die größte ganze Zahl, die jeder JSON-Leser von ihren Nachbarn
/// unterscheidet, 2^53 - 1. Größere nimmt nanohive von keinem Agenten an.
const GROESSTE_ZAHL: f64 = 9_007_199_254_740_991.0;
/// Darunter schreibt RFC 8785 mit Exponent; auch das nimmt nanohive nicht an.
const KLEINSTE_ZAHL: f64 = 0.000_001;

/// Ein Vorschlag. Alle Texte sind roh: Vor dem Anzeigen gehen sie durch
/// [`crate::anzeige`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Vorschlag {
    pub id: String,
    /// Die Prüfsumme, die nanohive nennt. Ob sie stimmt, sagt
    /// [`Vorschlag::pruefsumme_stimmt`].
    pub digest: String,
    /// `waiting`, `refused`, `expired` … Nur `waiting` nimmt eine Entscheidung.
    pub state: String,
    pub created_at: String,
    pub channel: String,
    pub account: String,
    pub message: String,
    pub about: Bezug,
    pub action: String,
    pub description: String,
    /// `inward`, `outward` oder `destructive`.
    pub effect: String,
    pub fields: Vec<Feld>,
}

/// Von wem die Mail kam und worum es ging.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Bezug {
    /// Wen die Antwort erreicht. Fehlt, wenn der Kanal es nicht sagte.
    pub reply_to: Option<String>,
    /// Der Absender in den Worten der Mail, durch nichts bewiesen.
    pub from: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Feld {
    pub name: String,
    pub label: String,
    /// Text, Zahl oder ja/nein.
    pub value: Value,
}

/// Eine Mail, die kein Agent beantwortet hat.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct OhneAntwort {
    pub channel: String,
    pub account: String,
    pub message: String,
    pub about: Option<Bezug>,
    /// `failed`, `refused` oder `waiting`.
    pub state: String,
    pub reason: Option<String>,
    pub tries: u32,
    pub received_at: String,
}

impl Vorschlag {
    /// Was die Prüfsumme deckt, in der Form von RFC 8785 (`spec/digest.md`).
    ///
    /// Gebaut aus genau den Angaben, die auch gezeigt werden, nicht aus der
    /// Antwort von nanohive: Käme dort etwas hinzu, das ein Mensch sehen muss
    /// und wir nicht kennen, passte die Prüfsumme nicht mehr. Von Hand und
    /// sortiert, weil `serde_json` in diesem Baum die Reihenfolge der Eingabe
    /// behält (`preserve_order`).
    ///
    /// `None`, wenn ein Wert keine Form hat, die nanohive je annimmt.
    fn kanonisch(&self) -> Option<String> {
        let felder: Option<Vec<String>> = self
            .fields
            .iter()
            .map(|feld| {
                Some(format!(
                    r#"{{"label":{},"name":{},"value":{}}}"#,
                    in_json(&feld.label),
                    in_json(&feld.name),
                    wert(&feld.value)?
                ))
            })
            .collect();
        let antwort_an = self.about.reply_to.as_deref().map_or(String::new(), |an| {
            format!(r#""reply_to":{},"#, in_json(an))
        });
        Some(format!(
            r#"{{"about":{{"from":{},{antwort_an}"subject":{}}},"account":{},"action":{},"channel":{},"description":{},"effect":{},"fields":[{}],"message":{}}}"#,
            in_json(&self.about.from),
            in_json(&self.about.subject),
            in_json(&self.account),
            in_json(&self.action),
            in_json(&self.channel),
            in_json(&self.description),
            in_json(&self.effect),
            felder?.join(","),
            in_json(&self.message),
        ))
    }

    /// Ob nanohives Prüfsumme zu dem passt, was hier gezeigt wird. Wenn nicht,
    /// darf niemand darauf hin entscheiden.
    pub fn pruefsumme_stimmt(&self) -> bool {
        self.kanonisch()
            .is_some_and(|form| mail_proto::pruefsumme(form.as_bytes()) == self.digest)
    }
}

impl Feld {
    /// Der Wert als Text, noch roh.
    pub fn als_text(&self) -> String {
        match &self.value {
            Value::String(text) => text.clone(),
            Value::Bool(true) => "ja".to_owned(),
            Value::Bool(false) => "nein".to_owned(),
            andere => andere.to_string(),
        }
    }
}

/// `text` als JSON. serde_json maskiert wie RFC 8785: die kurzen Formen, sonst
/// `\u001b` in Kleinbuchstaben, und nichts darüber hinaus.
fn in_json(text: &str) -> String {
    Value::from(text).to_string()
}

fn wert(wert: &Value) -> Option<String> {
    match wert {
        Value::String(_) | Value::Bool(_) => Some(wert.to_string()),
        Value::Number(zahl) => {
            let zahl = zahl.as_f64()?;
            if zahl == 0.0 {
                return Some("0".to_owned());
            }
            // Dazwischen schreibt Rust wie ECMAScript: so kurz wie eindeutig,
            // ohne Exponent und ohne `.0`.
            (KLEINSTE_ZAHL..=GROESSTE_ZAHL)
                .contains(&zahl.abs())
                .then(|| zahl.to_string())
        }
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn vorschlag(gedeckt: &Value, digest: &str) -> Vorschlag {
        let mut ganz = gedeckt.clone();
        for (name, wert) in [
            ("id", json!("0191b2c3-0000-7000-8000-0000aabbccdd")),
            ("digest", json!(digest)),
            ("state", json!("waiting")),
            ("decided_by", Value::Null),
            ("reason", Value::Null),
            ("created_at", json!("2026-12-21T17:00:00Z")),
        ] {
            ganz[name] = wert;
        }
        serde_json::from_value(ganz).expect("Vorschlag")
    }

    fn vektoren() -> Vec<Value> {
        serde_json::from_str(include_str!("../spec/digest-vectors.json")).expect("Vektoren")
    }

    #[test]
    fn jeder_vektor_von_nanohive_trifft() {
        let vektoren = vektoren();
        assert_eq!(vektoren.len(), 9);
        for vektor in &vektoren {
            let digest = vektor["digest"].as_str().unwrap();
            let vorschlag = vorschlag(&vektor["suggestion"], digest);
            assert_eq!(
                vorschlag.kanonisch().as_deref(),
                vektor["canonical"].as_str(),
                "{}",
                vektor["name"]
            );
            assert!(vorschlag.pruefsumme_stimmt(), "{}", vektor["name"]);
        }
    }

    /// Jede einzelne gezeigte Angabe hängt an der Prüfsumme.
    #[test]
    fn jede_geaenderte_angabe_faellt_auf() {
        let vektor = &vektoren()[0];
        let digest = vektor["digest"].as_str().unwrap();
        for stelle in [
            "/channel",
            "/account",
            "/message",
            "/about/reply_to",
            "/about/from",
            "/about/subject",
            "/action",
            "/description",
            "/effect",
            "/fields/0/name",
            "/fields/0/label",
            "/fields/0/value",
        ] {
            let mut anders = vektor["suggestion"].clone();
            *anders.pointer_mut(stelle).expect(stelle) = json!("anders");
            assert!(!vorschlag(&anders, digest).pruefsumme_stimmt(), "{stelle}");
        }
        let mut mehr = vektor["suggestion"].clone();
        let doppelt = mehr["fields"][0].clone();
        mehr["fields"].as_array_mut().unwrap().push(doppelt);
        assert!(!vorschlag(&mehr, digest).pruefsumme_stimmt());
    }

    #[test]
    fn zahlen_stehen_wie_in_rfc_8785() {
        for (roh, form) in [
            ("3.0", Some("3")),
            ("-0.0", Some("0")),
            ("0.000001", Some("0.000001")),
            ("-9007199254740991", Some("-9007199254740991")),
            ("1234.5678901234567", Some("1234.5678901234567")),
            // Mit Exponent, zu groß oder gar kein Wert: Darauf entscheidet niemand.
            ("0.0000001", None),
            ("9007199254740992", None),
            ("1e300", None),
            ("null", None),
            ("[1]", None),
        ] {
            let gelesen: Value = serde_json::from_str(roh).unwrap();
            assert_eq!(wert(&gelesen).as_deref(), form, "{roh}");
        }
    }
}
