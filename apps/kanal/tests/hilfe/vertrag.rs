//! Prüft Anfragen und Antworten gegen `openapi.json` von nanohive.
//!
//! Die Datei ist eine wortgleiche Kopie aus nanohive 0.10.0 (`81c917f`,
//! `spec/channel/openapi.json`). Von JSON Schema kann der Prüfer nur, was darin
//! vorkommt; alles andere ist ein Fehler, damit eine neuere Kopie nicht still
//! ungeprüft bleibt.

use serde_json::{Map, Value};

pub struct Vertrag(Value);

impl Vertrag {
    pub fn laden() -> Self {
        Self(serde_json::from_str(include_str!("../daten/openapi.json")).expect("openapi.json"))
    }

    /// Der Eintrag zu Methode und Pfad; prüft Pfad und Abfrage.
    fn vorgang(&self, methode: &str, ziel: &str) -> Result<&Value, String> {
        let (pfad, abfrage) = ziel.split_once('?').unwrap_or((ziel, ""));
        let teile: Vec<&str> = pfad.split('/').collect();
        let (muster, eintrag) = self.0["paths"]
            .as_object()
            .expect("paths")
            .iter()
            .find(|(muster, _)| {
                let muster: Vec<&str> = muster.split('/').collect();
                muster.len() == teile.len()
                    && muster
                        .iter()
                        .zip(&teile)
                        .all(|(soll, ist)| soll.starts_with('{') || soll == ist)
            })
            .ok_or_else(|| format!("kein Pfad {pfad}"))?;
        let vorgang = eintrag
            .get(methode.to_lowercase())
            .ok_or_else(|| format!("{methode} gibt es für {muster} nicht"))?;

        let leer = Vec::new();
        let angaben: Vec<&Value> = [&eintrag["parameters"], &vorgang["parameters"]]
            .into_iter()
            .flat_map(|liste| liste.as_array().unwrap_or(&leer))
            .collect();
        let angabe = |ort: &str, name: &str| {
            angaben
                .iter()
                .find(|angabe| angabe["in"] == ort && angabe["name"] == name)
                .ok_or_else(|| format!("{ort}-Angabe {name} ist unbekannt"))
        };
        for (soll, ist) in muster.split('/').zip(&teile) {
            if let Some(name) = soll.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                let schema = &angabe("path", name)?["schema"];
                self.passt(schema, &Value::from(*ist), name)?;
            }
        }
        for paar in abfrage.split('&').filter(|paar| !paar.is_empty()) {
            let (name, wert) = paar.split_once('=').ok_or("Abfrage ohne Wert")?;
            let wert: Value = serde_json::from_str(wert).map_err(|_| "Abfrage ist keine Zahl")?;
            self.passt(&angabe("query", name)?["schema"], &wert, name)?;
        }
        Ok(vorgang)
    }

    pub fn anfrage(
        &self,
        methode: &str,
        ziel: &str,
        art: Option<&str>,
        koerper: &[u8],
    ) -> Result<Value, String> {
        let vorgang = self.vorgang(methode, ziel)?;
        let Some(inhalt) = vorgang.get("requestBody") else {
            return if koerper.is_empty() {
                Ok(Value::Null)
            } else {
                Err("ein Körper, wo keiner hingehört".into())
            };
        };
        if art != Some("application/json") {
            return Err(format!("Content-Type ist {art:?}"));
        }
        let wert: Value = serde_json::from_slice(koerper).map_err(|_| "kein JSON")?;
        self.passt(
            &inhalt["content"]["application/json"]["schema"],
            &wert,
            "Körper",
        )?;
        Ok(wert)
    }

    /// Damit auch die Attrappe nur sagt, was nanohive sagen darf.
    pub fn antwort(&self, methode: &str, ziel: &str, status: u16, koerper: &Value) {
        let vorgang = self.vorgang(methode, ziel).expect("vorher geprüft");
        let antwort = vorgang["responses"]
            .get(status.to_string())
            .unwrap_or_else(|| panic!("{methode} {ziel} antwortet nie {status}"));
        if let Some(inhalt) = antwort.get("content") {
            let schema = inhalt
                .as_object()
                .and_then(|arten| arten.values().next())
                .expect("Inhalt");
            self.passt(&schema["schema"], koerper, "Antwort")
                .unwrap_or_else(|fehler| panic!("{methode} {ziel}: {fehler}"));
        }
    }

    fn passt(&self, schema: &Value, wert: &Value, wo: &str) -> Result<(), String> {
        let regeln: &Map<String, Value> = schema.as_object().expect("Schema");
        let text = wert.as_str();
        let verletzt = |regel: &str| Err(format!("{wo} verletzt {regel}: {wert}"));
        for (regel, soll) in regeln {
            let zahl = || soll.as_u64().expect("Zahl");
            let gut = match regel.as_str() {
                "$ref" => {
                    let zeiger = soll.as_str().unwrap().trim_start_matches('#');
                    self.passt(self.0.pointer(zeiger).expect("$ref"), wert, wo)?;
                    true
                }
                "description" => {
                    // Längen in Byte stehen nur in der Beschreibung.
                    let text_der_regel = soll.as_str().unwrap();
                    ![(998, "998 bytes"), (320, "320 bytes")]
                        .iter()
                        .any(|(hoechstens, wort)| {
                            text_der_regel.contains(wort)
                                && text.is_some_and(|text| text.len() > *hoechstens)
                        })
                }
                "type" => match soll.as_str().unwrap() {
                    "object" => wert.is_object(),
                    "array" => wert.is_array(),
                    "string" => wert.is_string(),
                    "boolean" => wert.is_boolean(),
                    "integer" => wert.is_i64() || wert.is_u64(),
                    andere => panic!("type {andere}"),
                },
                "const" => wert == soll,
                "enum" => soll.as_array().unwrap().contains(wert),
                "minimum" => wert
                    .as_i64()
                    .is_none_or(|ist| ist >= soll.as_i64().unwrap()),
                "minLength" => text.is_none_or(|text| text.chars().count() as u64 >= zahl()),
                "maxLength" => text.is_none_or(|text| text.chars().count() as u64 <= zahl()),
                "maxItems" => wert.as_array().is_none_or(|ist| ist.len() as u64 <= zahl()),
                "pattern" => text.is_none_or(|text| muster(soll.as_str().unwrap(), text)),
                "format" => {
                    assert_eq!(soll, "date-time");
                    text.is_none_or(ist_zeit)
                }
                "required" => {
                    for feld in soll.as_array().unwrap() {
                        if wert.get(feld.as_str().unwrap()).is_none() {
                            return Err(format!("{wo}: {feld} fehlt"));
                        }
                    }
                    true
                }
                "properties" => {
                    for (name, inhalt) in wert.as_object().into_iter().flatten() {
                        match soll.get(name) {
                            Some(schema) => self.passt(schema, inhalt, name)?,
                            // Die Attrappe schickt absichtlich fremde Felder.
                            None if name == super::attrappe::FREMD => {}
                            None => return Err(format!("{wo}: {name} gibt es nicht")),
                        }
                    }
                    true
                }
                "items" => {
                    for inhalt in wert.as_array().into_iter().flatten() {
                        self.passt(soll, inhalt, wo)?;
                    }
                    true
                }
                "additionalProperties" => {
                    for (name, inhalt) in wert.as_object().into_iter().flatten() {
                        self.passt(soll, inhalt, name)?;
                    }
                    true
                }
                andere => panic!("{andere} kann dieser Prüfer nicht"),
            };
            if !gut {
                return verletzt(regel);
            }
        }
        Ok(())
    }
}

/// Alle Muster der Datei haben die Form `^[A-Za-z0-9._-]{1,n}$`.
fn muster(muster: &str, text: &str) -> bool {
    let hoechstens: usize = muster
        .strip_prefix("^[A-Za-z0-9._-]{1,")
        .and_then(|rest| rest.strip_suffix("}$"))
        .and_then(|zahl| zahl.parse().ok())
        .unwrap_or_else(|| panic!("Muster {muster}"));
    (1..=hoechstens).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// `2026-12-18T21:04:00Z`, die eine Form, die der Dienst schreibt.
fn ist_zeit(text: &str) -> bool {
    text.len() == 20
        && text
            .bytes()
            .zip("0000-00-00T00:00:00Z".bytes())
            .all(|(ist, soll)| {
                if soll == b'0' {
                    ist.is_ascii_digit()
                } else {
                    ist == soll
                }
            })
}

#[test]
fn der_pruefer_merkt_jeden_verstoss() {
    let vertrag = Vertrag::laden();
    let gut = serde_json::json!({
        "conversation": "g", "category": "unsure", "from": "a@b.example",
        "received_at": "2026-12-18T21:04:00Z", "text": "x",
    });
    let ziel = "/v0/accounts/a/messages/1";
    let pruefen = |ziel: &str, wert: &Value| {
        vertrag.anfrage(
            "PUT",
            ziel,
            Some("application/json"),
            wert.to_string().as_bytes(),
        )
    };
    pruefen(ziel, &gut).unwrap();
    for (feld, wert) in [
        ("conversation", Value::from("")),
        ("category", Value::from("nicht erlaubt")),
        ("from", Value::from("ü".repeat(500))),
        ("received_at", Value::from("gestern")),
        ("truncated", Value::from("ja")),
        ("attachments", serde_json::json!([{ "name": "x" }])),
        ("erfunden", Value::from(1)),
    ] {
        let mut falsch = gut.clone();
        falsch[feld] = wert;
        assert!(pruefen(ziel, &falsch).is_err(), "{feld}");
    }
    let mut ohne = gut.clone();
    ohne.as_object_mut().unwrap().remove("text");
    assert!(pruefen(ziel, &ohne).is_err());
    assert!(pruefen("/v0/accounts/a@b/messages/1", &gut).is_err());
    assert!(pruefen("/v0/anderswo", &gut).is_err());
    assert!(vertrag.anfrage("PUT", ziel, None, b"{}").is_err());
    assert!(
        vertrag
            .anfrage("GET", "/v0/actions?wait=-1", None, b"")
            .is_err()
    );
    assert!(
        vertrag
            .anfrage("GET", "/v0/actions?warte=1", None, b"")
            .is_err()
    );
}
