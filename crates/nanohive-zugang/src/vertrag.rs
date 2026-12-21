//! Prüft Anfragen und Antworten gegen `spec/openapi.json`.
//!
//! Von JSON Schema kann der Prüfer nur, was darin vorkommt; alles andere ist
//! ein Fehler, damit eine neuere Kopie nicht still ungeprüft bleibt. Vorbild
//! ist `apps/kanal/tests/hilfe/vertrag.rs` (dort die Schnittstelle für Kanäle).

use serde_json::{Value, json};

/// Dieses Feld steht in jeder Antwort der Attrappe. Der Vertrag kennt es
/// nicht, und der Zugang muss darüber hinwegsehen.
pub const FREMD: &str = "feld_einer_spaeteren_fassung";

pub struct Vertrag(Value);

impl Vertrag {
    pub fn laden() -> Self {
        Self(serde_json::from_str(include_str!("../spec/openapi.json")).expect("openapi.json"))
    }

    /// Der Eintrag zu Methode und Pfad; prüft Pfad und Abfrage.
    fn vorgang(&self, methode: &str, ziel: &str) -> Result<&Value, String> {
        let (pfad, abfrage) = ziel.split_once('?').unwrap_or((ziel, ""));
        let teile: Vec<&str> = pfad.split('/').collect();
        let (_, eintrag) = self.0["paths"]
            .as_object()
            .expect("paths")
            .iter()
            .find(|(muster, _)| {
                let muster: Vec<&str> = muster.split('/').collect();
                muster.len() == teile.len()
                    && muster.iter().zip(&teile).all(|(soll, ist)| {
                        (soll.starts_with('{') && !ist.is_empty()) || soll == ist
                    })
            })
            .ok_or_else(|| format!("kein Pfad {pfad}"))?;
        let vorgang = eintrag
            .get(methode.to_lowercase())
            .ok_or_else(|| format!("{methode} gibt es für {pfad} nicht"))?;
        for paar in abfrage.split('&').filter(|paar| !paar.is_empty()) {
            let (name, wert) = paar.split_once('=').ok_or("Abfrage ohne Wert")?;
            let angabe = vorgang["parameters"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|angabe| angabe["in"] == "query" && angabe["name"] == name)
                .ok_or_else(|| format!("Abfrage {name} ist unbekannt"))?;
            let wert: Value = serde_json::from_str(wert).map_err(|_| "Abfrage ist kein JSON")?;
            self.passt(&angabe["schema"], &wert, name)?;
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
        let schema = &inhalt["content"]["application/json"]["schema"];
        self.passt(schema, &wert, "Körper")?;
        Ok(wert)
    }

    /// Damit auch die Attrappe nur sagt, was nanohive sagen darf.
    pub fn antwort(
        &self,
        methode: &str,
        ziel: &str,
        status: u16,
        koerper: &Value,
    ) -> Result<(), String> {
        let vorgang = self.vorgang(methode, ziel)?;
        let antwort = vorgang["responses"]
            .get(status.to_string())
            .ok_or_else(|| format!("antwortet nie {status}"))?;
        let schema = antwort["content"]
            .as_object()
            .and_then(|arten| arten.values().next())
            .ok_or("Antwort ohne Inhalt")?;
        self.passt(&schema["schema"], koerper, "Antwort")
    }

    fn passt(&self, schema: &Value, wert: &Value, wo: &str) -> Result<(), String> {
        let text = wert.as_str();
        for (regel, soll) in schema.as_object().expect("Schema") {
            let gut = match regel.as_str() {
                "description" => true,
                "$ref" => {
                    let zeiger = soll.as_str().unwrap().trim_start_matches('#');
                    self.passt(self.0.pointer(zeiger).expect("$ref"), wert, wo)?;
                    true
                }
                "anyOf" => soll
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|eines| self.passt(eines, wert, wo).is_ok()),
                "type" => match soll {
                    Value::Array(arten) => arten.iter().any(|art| ist(art, wert)),
                    art => ist(art, wert),
                },
                "enum" => soll.as_array().unwrap().contains(wert),
                "minimum" => wert
                    .as_i64()
                    .is_none_or(|ist| ist >= soll.as_i64().unwrap()),
                "pattern" => text.is_none_or(|text| muster(soll.as_str().unwrap(), text)),
                "format" => text.is_none_or(|text| match soll.as_str().unwrap() {
                    "date-time" => mail_proto::zeitpunkt::aus_rfc3339(text).is_some(),
                    "uuid" => ist_uuid(text),
                    andere => panic!("format {andere}"),
                }),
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
                        let schema = soll
                            .get(name)
                            .ok_or_else(|| format!("{wo}: {name} gibt es nicht"))?;
                        self.passt(schema, inhalt, name)?;
                    }
                    true
                }
                // Fremdes lehnt schon `properties` ab, überall.
                "additionalProperties" => {
                    assert_eq!(soll, false, "additionalProperties");
                    true
                }
                "items" => {
                    for inhalt in wert.as_array().into_iter().flatten() {
                        self.passt(soll, inhalt, wo)?;
                    }
                    true
                }
                andere => panic!("{andere} kann dieser Prüfer nicht"),
            };
            if !gut {
                return Err(format!("{wo} verletzt {regel}: {wert}"));
            }
        }
        Ok(())
    }
}

/// Setzt [`FREMD`] in jedes Objekt der Antwort.
pub fn mit_fremdem(wert: &mut Value) {
    match wert {
        Value::Object(felder) => {
            felder.values_mut().for_each(mit_fremdem);
            felder.insert(FREMD.into(), json!(["x"]));
        }
        Value::Array(liste) => liste.iter_mut().for_each(mit_fremdem),
        _ => {}
    }
}

fn ist(art: &Value, wert: &Value) -> bool {
    match art.as_str().expect("type") {
        "object" => wert.is_object(),
        "array" => wert.is_array(),
        "string" => wert.is_string(),
        "boolean" => wert.is_boolean(),
        "number" => wert.is_number(),
        "integer" => wert.is_i64() || wert.is_u64(),
        "null" => wert.is_null(),
        andere => panic!("type {andere}"),
    }
}

/// `^[A-Za-z0-9._-]{1,n}$` und die Prüfsumme, mehr Muster hat die Datei nicht.
fn muster(muster: &str, text: &str) -> bool {
    if muster == "^[0-9a-f]{64}$" {
        return text.len() == 64
            && text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    }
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

fn ist_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(stelle, b)| match stelle {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn der_pruefer_merkt_jeden_verstoss() {
        let vertrag = Vertrag::laden();
        let ziel = "/channel-actions/0191b2c3-0000-7000-8000-0000aabbccdd/decision";
        let pruefen = |ziel: &str, wert: Value| {
            let koerper = wert.to_string();
            vertrag.anfrage("POST", ziel, Some("application/json"), koerper.as_bytes())
        };
        pruefen(ziel, json!({ "approve": false, "digest": "x" })).unwrap();
        for falsch in [
            json!({ "digest": "x" }),
            json!({ "approve": false }),
            json!({ "approve": "nein", "digest": "x" }),
            json!({ "approve": false, "digest": "x", "grund": "y" }),
            json!([]),
        ] {
            assert!(pruefen(ziel, falsch.clone()).is_err(), "{falsch}");
        }
        assert!(pruefen("/anderswo", json!({})).is_err());
        assert!(vertrag.anfrage("POST", ziel, None, b"{}").is_err());
        assert!(vertrag.anfrage("GET", ziel, None, b"").is_err());
        assert!(vertrag.anfrage("GET", "/me", None, b"{}").is_err());
        assert!(
            vertrag
                .anfrage("GET", "/channel-actions?waiting=1", None, b"")
                .is_err()
        );
        assert!(
            vertrag
                .anfrage("GET", "/channel-actions?offen=true", None, b"")
                .is_err()
        );
        let ich = json!({ "key": "app", "person": null, "operator": false, "limited": true, "rights": ["read"] });
        vertrag.antwort("GET", "/me", 200, &ich).unwrap();
        for (feld, wert) in [
            ("key", json!("mit Leerzeichen")),
            ("person", json!(1)),
            ("rights", json!(["alles"])),
        ] {
            let mut falsch = ich.clone();
            falsch[feld] = wert;
            assert!(
                vertrag.antwort("GET", "/me", 200, &falsch).is_err(),
                "{feld}"
            );
        }
        assert!(vertrag.antwort("GET", "/me", 204, &ich).is_err());
    }
}
