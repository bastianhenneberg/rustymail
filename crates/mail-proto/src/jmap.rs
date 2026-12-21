//! JMAP (RFC 8620/8621) — die zweite Erfüllung desselben Vertrags.
//!
//! Von Hand gesprochen statt über `jmap-client`: Dessen Vorgabe zieht
//! `aws-lc-rs` als Krypto-Anbieter, und rustls hätte damit zwei zur Auswahl.
//! Was ein Mail-Client braucht, sind ausserdem vier Methodenaufrufe —
//! `Mailbox/get`, `Email/query`, `Email/get`, `Email/set` — und die sind in
//! JSON überschaubarer als eine fremde API.
//!
//! **Die drei Stellen, an denen JMAP nicht „IMAP mit JSON" ist:**
//!
//! 1. **Keine UIDs.** `Email/id` ist eine Zeichenkette und gilt über Ordner
//!    hinweg. Deshalb heisst die Kennung im Vertrag `kennung: String` und
//!    nicht `uid: u32` — eine für JMAP erfundene Zahl wäre eine Lüge, die
//!    beim zweiten Abgleich auffliegt.
//! 2. **Ordner sind Zugehörigkeiten.** Eine Nachricht kann in mehreren
//!    `mailboxIds` liegen. „Verschieben" heisst hier: die Menge ersetzen.
//! 3. **Der Server kennt Gespräche selbst** (`threadId`). Die eigene
//!    Zusammenfassung über References bleibt trotzdem — für IMAP, und damit
//!    beide Seiten zum selben Ergebnis kommen.

use std::collections::HashSet;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::anhang;
use crate::zeitpunkt;
use crate::{
    Aenderungen, Anschrift, Ergebnis, Flagge, Fundlage, Fundort, Klingel, Kontobackend, Kopfzeilen, Meldung,
    Kennungsliste, Nachschub, Ordner,
    Protokollfehler, Rohfund, Seite, Serverfund, Serversuche, Stand, was_fehlt,
};

/// Was aus dem Sitzungsdokument gebraucht wird.
#[derive(Debug, Clone)]
struct Sitzung {
    api_adresse: String,
    download_vorlage: String,
    upload_vorlage: String,
    konto_id: String,
    /// Ob der Server Senden über JMAP anbietet. Nicht jeder tut es —
    /// manche lesen nur und erwarten SMTP für den Versand.
    kann_senden: bool,
    /// `eventSourceUrl` (RFC 8620 §7.3): die Vorlage für den Push-Strom.
    /// Ohne sie bleibt nur der Takt.
    ereignis_vorlage: Option<String>,
}

/// Was eine Zeile der Gesprächsliste von einer Email braucht.
const KOPF_EIGENSCHAFTEN: &[&str] = &[
    "id",
    "blobId",
    "subject",
    "from",
    "to",
    "cc",
    "receivedAt",
    "sentAt",
    "size",
    "keywords",
    "messageId",
    "inReplyTo",
    "references",
];

/// Höchstens so viele Runden `Email/changes` (je bis zu 500 Änderungen) —
/// danach ist der volle Abgleich billiger als das Nachlaufen.
const AENDERUNGEN_RUNDEN: usize = 4;

/// Mehr geänderte Emails als das holt der Änderungsweg nicht einzeln: Viele
/// Server begrenzen `Email/get` (`maxObjectsInGet`, oft 500).
const AENDERUNGEN_HOECHSTENS: usize = 500;

/// So viele Emails je `Email/get`: Das muss jeder Server können (RFC 8620,
/// Abschnitt 2, empfiehlt mindestens 500 für `maxObjectsInGet`).
const JE_ANFRAGE: usize = 500;

/// So oft fängt `kennungen` von vorn an, wenn die Mail, an der es
/// weiterblättert, gerade verschwindet.
const KENNUNGEN_VERSUCHE: usize = 5;

const LESEN: &[&str] = &["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"];
const SENDEN: &[&str] = &[
    "urn:ietf:params:jmap:core",
    "urn:ietf:params:jmap:mail",
    "urn:ietf:params:jmap:submission",
];

/// So viele der neuesten Nachrichten sieht `nach_message_id` an.
const NACH_MESSAGE_ID_HOECHSTENS: usize = 200;

pub struct JmapBackend {
    /// Grundadresse des Servers, z. B. `https://mail.beispiel.de`.
    basis: String,
    benutzer: String,
    geheimnis: String,
    /// Scheitert der Bau (TLS nicht einrichtbar), meldet das der erste
    /// Aufruf — `neu` bleibt unfehlbar wie bei IMAP.
    klient: Result<reqwest::Client, String>,
    sitzung: tokio::sync::OnceCell<Sitzung>,
}

impl JmapBackend {
    pub fn neu(basis: String, benutzer: String, geheimnis: String) -> Self {
        // Muss VOR dem Bau des HTTP-Klienten passieren: reqwest greift beim
        // ersten Aufruf auf den Anbieter des Prozesses zu.
        crate::tls::anbieter_sicherstellen();
        Self {
            basis: basis.trim_end_matches('/').to_owned(),
            benutzer,
            geheimnis,
            klient: crate::tls::http_klient(
                crate::tls::Vertrauen::Plattform,
                reqwest::Client::builder(),
            ),
            sitzung: tokio::sync::OnceCell::new(),
        }
    }

    fn klient(&self) -> Ergebnis<&reqwest::Client> {
        self.klient
            .as_ref()
            .map_err(|grund| Protokollfehler::NichtErreichbar(grund.clone()))
    }

    async fn sitzung(&self) -> Ergebnis<&Sitzung> {
        self.sitzung
            .get_or_try_init(|| async {
                let adresse = format!("{}/.well-known/jmap", self.basis);
                let antwort = self
                    .klient()?
                    .get(&adresse)
                    .basic_auth(&self.benutzer, Some(&self.geheimnis))
                    .send()
                    .await
                    .map_err(|fehler| {
                        Protokollfehler::NichtErreichbar(format!(
                            "{adresse}: {}",
                            crate::tls::mit_ursachen(&fehler)
                        ))
                    })?;

                if antwort.status() == reqwest::StatusCode::UNAUTHORIZED {
                    return Err(Protokollfehler::AnmeldungAbgelehnt(
                        "JMAP-Sitzung abgelehnt".to_owned(),
                    ));
                }

                let dokument: Value = antwort.json().await.map_err(|fehler| {
                    Protokollfehler::Unerwartet(format!("Sitzungsdokument: {fehler}"))
                })?;

                // Das Konto für Mail steht in `primaryAccounts` — NICHT
                // einfach das erste aus `accounts`: Dort stehen auch geteilte
                // Postfächer und Kalender-Konten.
                let konto_id = dokument
                    .pointer("/primaryAccounts/urn:ietf:params:jmap:mail")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        Protokollfehler::Unerwartet(
                            "kein Mail-Konto im Sitzungsdokument".to_owned(),
                        )
                    })?
                    .to_owned();

                let api_adresse = self.vervollstaendigen(
                    dokument
                        .get("apiUrl")
                        .and_then(Value::as_str)
                        .unwrap_or("/jmap/"),
                );
                let download_vorlage = self.vervollstaendigen(
                    dokument
                        .get("downloadUrl")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                );

                let upload_vorlage = self.vervollstaendigen(
                    dokument
                        .get("uploadUrl")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                );
                let kann_senden = dokument
                    .pointer("/capabilities/urn:ietf:params:jmap:submission")
                    .is_some();
                let ereignis_vorlage = dokument
                    .get("eventSourceUrl")
                    .and_then(Value::as_str)
                    .filter(|vorlage| !vorlage.is_empty())
                    .map(|vorlage| self.vervollstaendigen(vorlage));

                Ok(Sitzung {
                    api_adresse,
                    download_vorlage,
                    upload_vorlage,
                    konto_id,
                    kann_senden,
                    ereignis_vorlage,
                })
            })
            .await
    }

    /// Die Adressen im Sitzungsdokument dürfen relativ sein.
    fn vervollstaendigen(&self, adresse: &str) -> String {
        if adresse.starts_with("http://") || adresse.starts_with("https://") {
            adresse.to_owned()
        } else {
            format!("{}{}", self.basis, adresse)
        }
    }

    /// Ein Methodenaufruf, eine Antwort.
    async fn aufrufen(&self, methode: &str, argumente: Value) -> Ergebnis<Value> {
        self.aufrufen_mit(LESEN, methode, argumente).await
    }

    /// Wie `aufrufen`, mit eigener Liste der benutzten Fähigkeiten. Die
    /// Senden-Fähigkeit steht nicht in jedem Aufruf: Ein Server, der sie
    /// nicht kennt, lehnt sonst auch das Lesen ab.
    async fn aufrufen_mit(
        &self,
        benutzt: &[&str],
        methode: &str,
        argumente: Value,
    ) -> Ergebnis<Value> {
        let sitzung = self.sitzung().await?;

        let rumpf = json!({
            "using": benutzt,
            "methodCalls": [[methode, argumente, "0"]]
        });

        let antwort = self
            .klient()?
            .post(&sitzung.api_adresse)
            .basic_auth(&self.benutzer, Some(&self.geheimnis))
            .json(&rumpf)
            .send()
            .await
            .map_err(|fehler| {
                Protokollfehler::NichtErreichbar(crate::tls::mit_ursachen(&fehler))
            })?;

        if antwort.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(Protokollfehler::AnmeldungAbgelehnt(
                "JMAP-Aufruf abgelehnt".to_owned(),
            ));
        }

        let dokument: Value = antwort
            .json()
            .await
            .map_err(|fehler| Protokollfehler::Unerwartet(fehler.to_string()))?;

        let erster = dokument
            .pointer("/methodResponses/0")
            .ok_or_else(|| Protokollfehler::Unerwartet(format!("keine Antwort auf {methode}")))?;

        // Ein Fehler kommt als eigene „Methode" zurück, nicht als
        // HTTP-Status. Wer nur den Status prüft, hält eine Fehlermeldung für
        // ein Ergebnis und arbeitet mit einer leeren Liste weiter.
        let name = erster.get(0).and_then(Value::as_str).unwrap_or_default();
        if name == "error" {
            let art = erster
                .pointer("/1/type")
                .and_then(Value::as_str)
                .unwrap_or("unbekannt");
            return Err(Protokollfehler::Unerwartet(format!("{methode}: {art}")));
        }

        erster
            .get(1)
            .cloned()
            .ok_or_else(|| Protokollfehler::Unerwartet(format!("leere Antwort auf {methode}")))
    }

    async fn konto_id(&self) -> Ergebnis<String> {
        Ok(self.sitzung().await?.konto_id.clone())
    }

    /// Lädt eine Rohfassung hoch und gibt die Blob-Kennung zurück.
    async fn hochladen(&self, roh: &[u8]) -> Ergebnis<String> {
        let sitzung = self.sitzung().await?;
        if sitzung.upload_vorlage.is_empty() {
            return Err(Protokollfehler::Unerwartet(
                "Server nennt keine Adresse zum Hochladen".to_owned(),
            ));
        }
        let adresse = sitzung
            .upload_vorlage
            .replace("{accountId}", &sitzung.konto_id);
        let antwort = self
            .klient()?
            .post(&adresse)
            .basic_auth(&self.benutzer, Some(&self.geheimnis))
            .header(reqwest::header::CONTENT_TYPE, "message/rfc822")
            .body(roh.to_vec())
            .send()
            .await
            .map_err(|fehler| {
                Protokollfehler::NichtErreichbar(crate::tls::mit_ursachen(&fehler))
            })?;
        if !antwort.status().is_success() {
            return Err(Protokollfehler::Unerwartet(format!(
                "Hochladen abgelehnt: {}",
                antwort.status()
            )));
        }
        let dokument: Value = antwort
            .json()
            .await
            .map_err(|fehler| Protokollfehler::Unerwartet(fehler.to_string()))?;
        dokument
            .get("blobId")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| Protokollfehler::Unerwartet("Hochladen ohne blobId".to_owned()))
    }

    /// Legt eine hochgeladene Nachricht in einen Ordner und gibt ihre
    /// Kennung zurück.
    async fn einlegen(
        &self,
        ordner: &str,
        roh: &[u8],
        empfangen_am: i64,
        schluesselwoerter: &[String],
    ) -> Ergebnis<String> {
        let konto = self.konto_id().await?;
        let blob = self.hochladen(roh).await?;
        let woerter: serde_json::Map<String, Value> = schluesselwoerter
            .iter()
            .map(|wort| (wort.clone(), json!(true)))
            .collect();
        let antwort = self
            .aufrufen(
                "Email/import",
                json!({
                    "accountId": konto,
                    "emails": { "neu": {
                        "blobId": blob,
                        "mailboxIds": { ordner: true },
                        "keywords": woerter,
                        // Das Datum MUSS mit, aus demselben Grund wie bei IMAP
                        // APPEND: sonst trägt die Kopie den Zeitpunkt des
                        // Einlegens.
                        "receivedAt": zeitpunkt::als_rfc3339(empfangen_am),
                    }}
                }),
            )
            .await?;
        if let Some(fehler) = antwort.pointer("/notCreated/neu") {
            return Err(Protokollfehler::Unerwartet(format!(
                "Email/import abgelehnt: {}",
                fehler
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("unbekannt")
            )));
        }
        antwort
            .pointer("/created/neu/id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| Protokollfehler::Unerwartet("Email/import ohne Kennung".to_owned()))
    }

    /// Der `state` der Email-Objekte, ohne eine einzige zu holen.
    async fn email_zustand(&self, konto: &str) -> Ergebnis<Option<String>> {
        let leer = self
            .aufrufen("Email/get", json!({ "accountId": konto, "ids": [] }))
            .await?;
        Ok(leer.get("state").and_then(Value::as_str).map(str::to_owned))
    }

    /// Alle angelegten oder geänderten Emails des Kontos seit `zustand`.
    /// `None`: Der Server reicht nicht so weit zurück, oder es ist so viel,
    /// dass ganz durchzublättern billiger ist.
    async fn geaendert_seit(&self, konto: &str, zustand: &str) -> Ergebnis<Option<Geaendert>> {
        let mut seit = zustand.to_owned();
        let mut kennungen: Vec<String> = Vec::new();
        for _ in 0..AENDERUNGEN_RUNDEN {
            let antwort = match self
                .aufrufen(
                    "Email/changes",
                    json!({ "accountId": konto, "sinceState": seit, "maxChanges": 500 }),
                )
                .await
            {
                Err(Protokollfehler::Unerwartet(text))
                    if text.ends_with("cannotCalculateChanges") =>
                {
                    return Ok(None);
                }
                antwort => antwort?,
            };
            for feld in ["created", "updated"] {
                kennungen.extend(
                    liste(&antwort, feld)?
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned),
                );
            }
            seit = antwort
                .get("newState")
                .and_then(Value::as_str)
                .ok_or_else(|| Protokollfehler::Unerwartet("Email/changes ohne newState".into()))?
                .to_owned();
            if antwort.get("hasMoreChanges").and_then(Value::as_bool) != Some(true) {
                kennungen.sort();
                kennungen.dedup();
                return Ok(Some(Geaendert {
                    kennungen,
                    zustand: seit,
                }));
            }
        }
        Ok(None)
    }

    /// Lädt eine Rohfassung herunter.
    async fn blob_laden(&self, konto: &str, blob_id: &str) -> Ergebnis<Vec<u8>> {
        let adresse = self
            .sitzung()
            .await?
            .download_vorlage
            .replace("{accountId}", konto)
            .replace("{blobId}", blob_id)
            .replace("{name}", "nachricht.eml")
            .replace("{type}", "message/rfc822");
        let antwort = self
            .klient()?
            .get(&adresse)
            .basic_auth(&self.benutzer, Some(&self.geheimnis))
            .send()
            .await
            .map_err(|fehler| {
                Protokollfehler::NichtErreichbar(crate::tls::mit_ursachen(&fehler))
            })?;
        // Ohne diese Frage gilt die Fehlerseite des Servers als Mail.
        let status = antwort.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(Protokollfehler::AnmeldungAbgelehnt(
                "Herunterladen abgelehnt".to_owned(),
            ));
        }
        if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(Protokollfehler::NichtErreichbar(format!(
                "Herunterladen: {status}"
            )));
        }
        if !status.is_success() {
            return Err(Protokollfehler::Unerwartet(format!(
                "Herunterladen: {status}"
            )));
        }
        Ok(antwort
            .bytes()
            .await
            .map_err(|fehler| Protokollfehler::NichtErreichbar(fehler.to_string()))?
            .to_vec())
    }

    /// Die Kennung des Ordners mit einer Rolle (`drafts`, `sent` …).
    async fn ordner_mit_rolle(&self, rolle: &str) -> Ergebnis<Option<String>> {
        Ok(self
            .ordner()
            .await?
            .into_iter()
            .find(|ordner| ordner.rolle.as_deref() == Some(rolle))
            .map(|ordner| ordner.pfad))
    }

    /// Die Identität, unter der gesendet wird: die mit der Absenderadresse,
    /// sonst die erste. Ohne Identität nimmt der Server keine Einlieferung an.
    async fn identitaet(&self, absender: &str) -> Ergebnis<String> {
        let konto = self.konto_id().await?;
        let antwort = self
            .aufrufen_mit(
                SENDEN,
                "Identity/get",
                json!({ "accountId": konto, "ids": null }),
            )
            .await?;
        let liste = antwort
            .get("list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let passend = liste.iter().find(|identitaet| {
            identitaet
                .get("email")
                .and_then(Value::as_str)
                .is_some_and(|adresse| adresse.eq_ignore_ascii_case(absender))
        });
        passend
            .or_else(|| liste.first())
            .and_then(|identitaet| identitaet.get("id"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                Protokollfehler::Unerwartet("der Server kennt keine Absender-Identität".to_owned())
            })
    }
}

#[async_trait]
impl Kontobackend for JmapBackend {
    async fn ordner(&self) -> Ergebnis<Vec<Ordner>> {
        let konto = self.konto_id().await?;
        let antwort = self
            .aufrufen(
                "Mailbox/get",
                json!({
                    "accountId": konto,
                    "ids": null,
                    "properties": ["id", "name", "role", "totalEmails", "unreadEmails"]
                }),
            )
            .await?;

        let liste = antwort
            .get("list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        Ok(liste
            .into_iter()
            .filter_map(|eintrag| {
                let id = eintrag.get("id")?.as_str()?.to_owned();
                let name = eintrag
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                Some(Ordner {
                    // Der Pfad ist die Mailbox-Id: Sie bleibt gleich, wenn
                    // jemand den Ordner umbenennt. Der Name ist nur zum
                    // Anzeigen da.
                    pfad: id,
                    name,
                    trenner: '/',
                    gesamt: eintrag
                        .get("totalEmails")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32,
                    ungelesen: eintrag
                        .get("unreadEmails")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32,
                    // JMAP-Rollen heissen wie die SPECIAL-USE-Merkmale,
                    // nur klein — „sent", „drafts", „trash", „junk".
                    rolle: eintrag
                        .get("role")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    uidvalidity: None,
                    highestmodseq: None,
                })
            })
            .collect())
    }

    async fn kopfzeilen(&self, pfad: &str, marke: Option<&str>, anzahl: u32) -> Ergebnis<Seite> {
        let konto = self.konto_id().await?;
        let beginn: u64 = marke.and_then(|wert| wert.parse().ok()).unwrap_or(0);

        // Den `state` VOR dem Lesen nehmen. Was zwischen ihm und der Abfrage
        // geschieht, meldet `Email/changes` beim nächsten Mal noch einmal —
        // doppelt eingeordnet schadet nicht, verschluckt schon.
        let stand = match marke {
            Some(_) => None,
            None => {
                let leer = self
                    .aufrufen("Email/get", json!({ "accountId": konto, "ids": [] }))
                    .await?;
                Some(Stand {
                    zustand: leer.get("state").and_then(Value::as_str).map(str::to_owned),
                    ..Stand::default()
                })
            }
        };

        let gefunden = self
            .aufrufen(
                "Email/query",
                json!({
                    "accountId": konto,
                    "filter": { "inMailbox": pfad },
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                    "position": beginn,
                    "limit": anzahl,
                    "calculateTotal": true
                }),
            )
            .await?;

        let ids: Vec<Value> = gefunden
            .get("ids")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        if ids.is_empty() {
            return Ok(Seite {
                kopfzeilen: Vec::new(),
                weiter_ab: None,
                uidvalidity: None,
                stand,
            });
        }

        let gesamt = gefunden.get("total").and_then(Value::as_u64).unwrap_or(0);
        let gelesen = beginn + ids.len() as u64;
        let weiter_ab = (gelesen < gesamt).then(|| gelesen.to_string());

        let nachrichten = self
            .aufrufen(
                "Email/get",
                json!({
                    "accountId": konto,
                    "ids": ids,
                    "properties": KOPF_EIGENSCHAFTEN
                }),
            )
            .await?;

        let liste = nachrichten
            .get("list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        Ok(Seite {
            kopfzeilen: liste.iter().filter_map(als_kopfzeilen).collect(),
            weiter_ab,
            uidvalidity: None,
            stand,
        })
    }

    /// Nur die Kennungen, neueste zuerst, so weit, bis genug fehlt. Gefragt
    /// wird gleich nach einer mehr, als bekannt sind und geholt werden
    /// sollen: Ohne Lücken reicht damit eine Anfrage. Gibt der Server weniger
    /// heraus, geht es dahinter weiter.
    async fn fehlende(
        &self,
        pfad: &str,
        bekannte: &HashSet<String>,
        nochmal: &HashSet<String>,
        anzahl: u32,
    ) -> Ergebnis<Nachschub> {
        let konto = self.konto_id().await?;
        let mut kennungen: Vec<String> = Vec::new();
        let mut zustand: Option<Value> = None;
        let mut unveraendert = true;
        let (fehlt, vollstaendig) = loop {
            let gefunden = self
                .aufrufen(
                    "Email/query",
                    json!({
                        "accountId": konto,
                        "filter": { "inMailbox": pfad },
                        "sort": [{ "property": "receivedAt", "isAscending": false }],
                        "position": kennungen.len(),
                        "limit": bekannte.len() + anzahl as usize + 1
                    }),
                )
                .await?;
            // Ändert sich der Ordner zwischen zwei Anfragen, verschieben sich
            // die Stellen, und eine Mail kann dazwischen durchrutschen.
            let jetzt = gefunden.get("queryState").cloned();
            unveraendert &= zustand.is_none() || zustand == jetzt;
            zustand = jetzt;

            let vorher = kennungen.len();
            kennungen.extend(
                gefunden
                    .get("ids")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned),
            );
            let (fehlt, alle) =
                was_fehlt(kennungen.iter().cloned(), bekannte, nochmal, anzahl);
            // Am Ende ist erst, wer eine leere Seite bekommt: Wie viele der
            // Server höchstens herausgibt, muss er nicht sagen.
            if !alle || kennungen.len() == vorher {
                break (fehlt, alle);
            }
        };

        let mut kopfzeilen = Vec::new();
        if !fehlt.is_empty() {
            let nachrichten = self
                .aufrufen(
                    "Email/get",
                    json!({
                        "accountId": konto,
                        "ids": fehlt,
                        "properties": KOPF_EIGENSCHAFTEN
                    }),
                )
                .await?;
            kopfzeilen.extend(
                nachrichten
                    .get("list")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(als_kopfzeilen),
            );
        }
        Ok(Nachschub {
            kopfzeilen,
            vollstaendig: vollstaendig && unveraendert,
            uidvalidity: None,
        })
    }

    /// Blättert mit `anchor` statt nach Stelle: Verschwindet unterwegs eine
    /// Mail, rücken die Stellen auf, und eine andere rutschte ungesehen durch.
    async fn kennungen(&self, pfad: &str) -> Ergebnis<Kennungsliste> {
        let konto = self.konto_id().await?;
        // Vor dem Blättern: Was währenddessen kommt, meldet `neue_kennungen`.
        let marke = self.email_zustand(&konto).await?;
        'von_vorn: for _ in 0..KENNUNGEN_VERSUCHE {
            let mut kennungen: Vec<String> = Vec::new();
            let mut gesehen: HashSet<String> = HashSet::new();
            loop {
                let mut frage = json!({
                    "accountId": konto,
                    "filter": { "inMailbox": pfad },
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                    "limit": JE_ANFRAGE
                });
                if let Some(letzte) = kennungen.last() {
                    frage["anchor"] = json!(letzte);
                    frage["anchorOffset"] = json!(1);
                }
                let seite = match self.aufrufen("Email/query", frage).await {
                    Err(Protokollfehler::Unerwartet(text)) if text.ends_with("anchorNotFound") => {
                        continue 'von_vorn;
                    }
                    antwort => liste(&antwort?, "ids")?,
                };
                // Am Ende ist erst, wer eine leere Seite bekommt: Wie viele
                // der Server höchstens herausgibt, muss er nicht sagen.
                if seite.is_empty() {
                    kennungen.reverse();
                    return Ok(Kennungsliste {
                        kennungen,
                        uidvalidity: None,
                        marke,
                    });
                }
                let vorher = kennungen.len();
                for id in seite.iter().filter_map(Value::as_str) {
                    if gesehen.insert(id.to_owned()) {
                        kennungen.push(id.to_owned());
                    }
                }
                if kennungen.len() == vorher {
                    return Err(Protokollfehler::Unerwartet(
                        "Der Server blättert nicht weiter".to_owned(),
                    ));
                }
            }
        }
        Err(Protokollfehler::Unerwartet(
            "Der Ordner ändert sich zu schnell zum Durchblättern".to_owned(),
        ))
    }

    /// `Email/changes` gilt für das ganze Konto: Welche der geänderten Emails
    /// im Ordner liegen, sagt erst `Email/get`. Ohne Änderung bleibt es bei
    /// einer Anfrage.
    async fn neue_kennungen(
        &self,
        pfad: &str,
        _uidvalidity: Option<u32>,
        marke: &str,
    ) -> Ergebnis<Option<Kennungsliste>> {
        let konto = self.konto_id().await?;
        let Some(geaendert) = self.geaendert_seit(&konto, marke).await? else {
            return Ok(None);
        };
        let mut im_ordner: Vec<(i64, String)> = Vec::new();
        for teil in geaendert.kennungen.chunks(JE_ANFRAGE) {
            let antwort = self
                .aufrufen(
                    "Email/get",
                    json!({
                        "accountId": konto,
                        "ids": teil,
                        "properties": ["id", "mailboxIds", "receivedAt"]
                    }),
                )
                .await?;
            for eintrag in liste(&antwort, "list")? {
                if !liegt_in(&eintrag, pfad) {
                    continue;
                }
                if let Some(id) = eintrag.get("id").and_then(Value::as_str) {
                    let empfangen = eintrag
                        .get("receivedAt")
                        .and_then(Value::as_str)
                        .and_then(zeitpunkt::aus_rfc3339)
                        .unwrap_or(0);
                    im_ordner.push((empfangen, id.to_owned()));
                }
            }
        }
        im_ordner.sort();
        Ok(Some(Kennungsliste {
            kennungen: im_ordner.into_iter().map(|(_, id)| id).collect(),
            uidvalidity: None,
            marke: Some(geaendert.zustand),
        }))
    }

    async fn kopfzeilen_von(
        &self,
        _pfad: &str,
        _uidvalidity: Option<u32>,
        kennungen: &[String],
    ) -> Ergebnis<Option<Vec<Kopfzeilen>>> {
        let konto = self.konto_id().await?;
        let mut kopfzeilen = Vec::new();
        for teil in kennungen.chunks(JE_ANFRAGE) {
            let antwort = self
                .aufrufen(
                    "Email/get",
                    json!({
                        "accountId": konto,
                        "ids": teil,
                        "properties": KOPF_EIGENSCHAFTEN
                    }),
                )
                .await?;
            kopfzeilen.extend(liste(&antwort, "list")?.iter().filter_map(als_kopfzeilen));
        }
        Ok(Some(kopfzeilen))
    }

    async fn rohfassung_von(&self, pfad: &str, fundort: &Fundort) -> Ergebnis<Rohfund> {
        let konto = self.konto_id().await?;
        let antwort = self
            .aufrufen(
                "Email/get",
                json!({
                    "accountId": konto,
                    "ids": [fundort.kennung],
                    "properties": ["id", "blobId", "mailboxIds"]
                }),
            )
            .await?;
        let gefunden = liste(&antwort, "list")?;
        let Some(eintrag) = gefunden.first().filter(|eintrag| liegt_in(eintrag, pfad)) else {
            return Ok(Rohfund::Weg);
        };
        let blob_id = eintrag
            .get("blobId")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                Protokollfehler::Unerwartet(format!("kein Blob zu {}", fundort.kennung))
            })?;
        Ok(Rohfund::Da(self.blob_laden(&konto, blob_id).await?))
    }

    async fn mit_anhang(&self, _pfad: &str, kennungen: &[String]) -> Ergebnis<Vec<(String, bool)>> {
        let konto = self.konto_id().await?;
        let nachrichten = self
            .aufrufen(
                "Email/get",
                json!({
                    "accountId": konto,
                    "ids": kennungen,
                    "properties": ["id", "bodyStructure"],
                    "bodyProperties": anhang::JMAP_TEIL
                }),
            )
            .await?;
        Ok(nachrichten
            .get("list")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|eintrag| {
                let kennung = eintrag.get("id")?.as_str()?.to_owned();
                Some((kennung, anhang::in_jmap(eintrag.get("bodyStructure")?)))
            })
            .collect())
    }

    /// Der Änderungsweg für JMAP: `Email/changes` seit dem gemerkten `state`.
    ///
    /// `Email/changes` gilt für das ganze Konto, nicht für eine Mailbox.
    /// Deshalb holt `Email/get` die geänderten Emails mit `mailboxIds`: Liegt
    /// eine noch in diesem Ordner, wird sie (mit ihren Flaggen) neu
    /// eingeordnet; liegt sie nicht mehr darin, ist sie hier entfernt.
    /// `Email/queryChanges` wäre ordnerbezogen, meldet aber keine
    /// Flaggenänderungen — `keywords` ist weder Filter noch Sortierung.
    async fn aenderungen(
        &self,
        pfad: &str,
        stand: &Stand,
        _bekannte: &[String],
    ) -> Ergebnis<Option<Aenderungen>> {
        let Some(mut seit) = stand.zustand.clone() else {
            return Ok(None);
        };
        let konto = self.konto_id().await?;

        let mut geaendert: Vec<String> = Vec::new();
        let mut entfernt: Vec<String> = Vec::new();
        let mut runde = 0;
        loop {
            if runde == AENDERUNGEN_RUNDEN {
                return Ok(None);
            }
            runde += 1;

            let antwort = match self
                .aufrufen(
                    "Email/changes",
                    json!({ "accountId": konto, "sinceState": seit, "maxChanges": 500 }),
                )
                .await
            {
                Ok(antwort) => antwort,
                // Der Server führt das Protokoll nicht so weit zurück (oder
                // gar nicht). Kein Fehler — nur kein Abkürzungsweg.
                Err(Protokollfehler::Unerwartet(text))
                    if text.ends_with("cannotCalculateChanges") =>
                {
                    return Ok(None);
                }
                Err(fehler) => return Err(fehler),
            };

            let kennungen = |feld: &str| -> Vec<String> {
                antwort
                    .get(feld)
                    .and_then(Value::as_array)
                    .map(|liste| {
                        liste
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default()
            };
            geaendert.extend(kennungen("created"));
            geaendert.extend(kennungen("updated"));
            entfernt.extend(kennungen("destroyed"));

            seit = antwort
                .get("newState")
                .and_then(Value::as_str)
                .ok_or_else(|| Protokollfehler::Unerwartet("Email/changes ohne newState".into()))?
                .to_owned();

            let mehr = antwort
                .get("hasMoreChanges")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !mehr {
                break;
            }
        }

        geaendert.sort();
        geaendert.dedup();
        if geaendert.len() > AENDERUNGEN_HOECHSTENS {
            return Ok(None);
        }

        let mut kopfzeilen = Vec::new();
        if !geaendert.is_empty() {
            let mut eigenschaften = KOPF_EIGENSCHAFTEN.to_vec();
            eigenschaften.push("mailboxIds");
            let nachrichten = self
                .aufrufen(
                    "Email/get",
                    json!({
                        "accountId": konto,
                        "ids": geaendert,
                        "properties": eigenschaften
                    }),
                )
                .await?;

            for eintrag in nachrichten
                .get("list")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let im_ordner = eintrag
                    .pointer(&format!("/mailboxIds/{}", json_zeiger(pfad)))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if im_ordner {
                    kopfzeilen.extend(als_kopfzeilen(eintrag));
                } else if let Some(id) = eintrag.get("id").and_then(Value::as_str) {
                    entfernt.push(id.to_owned());
                }
            }
            // Zwischen `changes` und `get` gelöscht.
            for id in nachrichten
                .get("notFound")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                entfernt.push(id.to_owned());
            }
        }

        Ok(Some(Aenderungen {
            kopfzeilen,
            flaggen: Vec::new(),
            entfernt,
            stand: Stand {
                zustand: Some(seit),
                ..Stand::default()
            },
        }))
    }

    async fn rohfassung(&self, _pfad: &str, kennung: &str) -> Ergebnis<Vec<u8>> {
        let konto = self.konto_id().await?;
        let nachricht = self
            .aufrufen(
                "Email/get",
                json!({ "accountId": konto, "ids": [kennung], "properties": ["blobId"] }),
            )
            .await?;

        let blob_id = nachricht
            .pointer("/list/0/blobId")
            .and_then(Value::as_str)
            .ok_or_else(|| Protokollfehler::Unerwartet(format!("kein Blob zu {kennung}")))?;

        self.blob_laden(&konto, blob_id).await
    }

    async fn flaggen_setzen(
        &self,
        _pfad: &str,
        kennung: &str,
        setzen: &[Flagge],
        loeschen: &[Flagge],
    ) -> Ergebnis<()> {
        let konto = self.konto_id().await?;

        // JMAP setzt einzelne Schlüsselwörter über Pfadangaben:
        // `keywords/$seen: true` statt einer ganzen Menge. Das ist die
        // Form, die nebenläufige Änderungen anderer Geräte nicht wegwirft.
        let mut aenderungen = serde_json::Map::new();
        for flagge in setzen {
            aenderungen.insert(
                format!("keywords/{}", als_schluesselwort(flagge)),
                json!(true),
            );
        }
        for flagge in loeschen {
            aenderungen.insert(
                format!("keywords/{}", als_schluesselwort(flagge)),
                Value::Null,
            );
        }

        let antwort = self
            .aufrufen(
                "Email/set",
                json!({ "accountId": konto, "update": { kennung: aenderungen } }),
            )
            .await?;

        pruefe_nicht_geaendert(&antwort, kennung)
    }

    async fn verschieben(&self, _von: &str, kennung: &str, nach: &str) -> Ergebnis<()> {
        let konto = self.konto_id().await?;

        // Die Zugehörigkeit wird ERSETZT, nicht verschoben: Eine Nachricht
        // kann in JMAP in mehreren Ordnern liegen, und „eine Zugehörigkeit
        // weg, eine dazu" wäre bei einer Wiederholung nicht dasselbe.
        let antwort = self
            .aufrufen(
                "Email/set",
                json!({
                    "accountId": konto,
                    "update": { kennung: { "mailboxIds": { nach: true } } }
                }),
            )
            .await?;

        pruefe_nicht_geaendert(&antwort, kennung)
    }

    async fn anhaengen(
        &self,
        pfad: &str,
        roh: &[u8],
        empfangen_am: i64,
        flaggen: &[Flagge],
    ) -> Ergebnis<()> {
        let woerter: Vec<String> = flaggen.iter().map(als_schluesselwort).collect();
        self.einlegen(pfad, roh, empfangen_am, &woerter)
            .await
            .map(|_| ())
    }

    /// JMAP nennt die Kennung gleich beim Einlegen — kein Suchen nötig.
    async fn anhaengen_und_finden(
        &self,
        pfad: &str,
        roh: &[u8],
        empfangen_am: i64,
        flaggen: &[Flagge],
        _message_id: &str,
    ) -> Ergebnis<Option<Fundort>> {
        let woerter: Vec<String> = flaggen.iter().map(als_schluesselwort).collect();
        let kennung = self.einlegen(pfad, roh, empfangen_am, &woerter).await?;
        Ok(Some(Fundort {
            kennung,
            uidvalidity: None,
        }))
    }

    /// Über die neuesten Nachrichten des Ordners und nicht über den Filter
    /// `header`: Den muss ein Server nicht können (RFC 8621 §4.4.1). Gesucht
    /// wird nur eine eben erst eingelegte Nachricht. Hat der Ordner mehr als
    /// `NACH_MESSAGE_ID_HOECHSTENS`, ist „nicht gefunden" unklar.
    async fn nach_message_id(&self, pfad: &str, message_id: &str) -> Ergebnis<Fundlage> {
        let konto = self.konto_id().await?;
        let treffer = self
            .aufrufen(
                "Email/query",
                json!({
                    "accountId": konto,
                    "filter": { "inMailbox": pfad },
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                    "limit": NACH_MESSAGE_ID_HOECHSTENS
                }),
            )
            .await?;
        let kennungen = treffer.get("ids").cloned().unwrap_or_else(|| json!([]));
        let gesehen = kennungen.as_array().map_or(0, Vec::len);
        let ganz = gesehen < NACH_MESSAGE_ID_HOECHSTENS;
        if gesehen == 0 {
            return Ok(Fundlage::NichtDa);
        }
        let nachrichten = self
            .aufrufen(
                "Email/get",
                json!({ "accountId": konto, "ids": kennungen, "properties": ["id", "messageId"] }),
            )
            .await?;
        let fundorte: Vec<Fundort> = nachrichten
            .get("list")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|eintrag| {
                eintrag
                    .get("messageId")
                    .and_then(Value::as_array)
                    .is_some_and(|liste| liste.iter().any(|id| id == message_id))
            })
            .filter_map(|eintrag| eintrag.get("id").and_then(Value::as_str))
            .map(|kennung| Fundort {
                kennung: kennung.to_owned(),
                uidvalidity: None,
            })
            .collect();
        Ok(if fundorte.is_empty() && !ganz {
            Fundlage::Unklar
        } else {
            Fundlage::aus(fundorte)
        })
    }

    /// EIN `Email/query` über alle Mailboxen mit `filter.text`, dann
    /// `Email/get` mit `mailboxIds`: Eine Email gehört zu jedem ihrer
    /// Ordner, der in `pfade` steht. Mailboxen sucht JMAP nicht einzeln ab,
    /// abgelehnt werden kann deshalb nur alles oder nichts — dann ist es ein
    /// Fehler.
    async fn suchen(&self, pfade: &[String], abfrage: &str, anzahl: u32) -> Ergebnis<Serversuche> {
        let abfrage = abfrage.trim();
        if abfrage.is_empty() || pfade.is_empty() {
            return Ok(Serversuche::default());
        }
        let konto = self.konto_id().await?;
        let treffer = self
            .aufrufen(
                "Email/query",
                json!({
                    "accountId": konto,
                    "filter": { "text": abfrage },
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                    "limit": anzahl.max(1)
                }),
            )
            .await?;
        let kennungen = treffer.get("ids").cloned().unwrap_or_else(|| json!([]));
        if kennungen.as_array().is_none_or(Vec::is_empty) {
            return Ok(Serversuche::default());
        }

        let mut eigenschaften: Vec<&str> = KOPF_EIGENSCHAFTEN.to_vec();
        eigenschaften.push("mailboxIds");
        let nachrichten = self
            .aufrufen(
                "Email/get",
                json!({ "accountId": konto, "ids": kennungen, "properties": eigenschaften }),
            )
            .await?;

        let mut funde = Vec::new();
        for eintrag in nachrichten
            .get("list")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(kopfzeilen) = als_kopfzeilen(eintrag) else {
                continue;
            };
            let Some(ordner) = eintrag.get("mailboxIds").and_then(Value::as_object) else {
                continue;
            };
            for (pfad, drin) in ordner {
                if drin.as_bool() == Some(true) && pfade.iter().any(|gesucht| gesucht == pfad) {
                    funde.push(Serverfund {
                        pfad: pfad.clone(),
                        kopfzeilen: kopfzeilen.clone(),
                        uidvalidity: None,
                    });
                }
            }
        }
        Ok(Serversuche {
            funde,
            abgelehnt: Vec::new(),
        })
    }

    async fn endgueltig_loeschen(&self, _pfad: &str, fundort: &Fundort) -> Ergebnis<bool> {
        let konto = self.konto_id().await?;
        let antwort = self
            .aufrufen(
                "Email/set",
                json!({ "accountId": konto, "destroy": [fundort.kennung] }),
            )
            .await?;
        let fehler = antwort
            .get("notDestroyed")
            .and_then(|liste| liste.get(&fundort.kennung))
            .map(|fehler| {
                fehler
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("unbekannt")
                    .to_owned()
            });
        match fehler.as_deref() {
            // Schon weg ist auch weg.
            None | Some("notFound") => Ok(true),
            Some(art) => Err(Protokollfehler::Unerwartet(format!(
                "{} nicht gelöscht: {art}",
                fundort.kennung
            ))),
        }
    }

    async fn entwuerfe_ordner_anlegen(&self) -> Ergebnis<String> {
        let konto = self.konto_id().await?;
        let antwort = self
            .aufrufen(
                "Mailbox/set",
                json!({
                    "accountId": konto,
                    "create": { "neu": { "name": "Drafts", "role": "drafts" } }
                }),
            )
            .await?;
        antwort
            .pointer("/created/neu/id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                Protokollfehler::Unerwartet("Der Entwürfe-Ordner ließ sich nicht anlegen".to_owned())
            })
    }

    /// JMAP kennt keine PERMANENTFLAGS: Schlüsselwörter sind Teil des
    /// Protokolls (RFC 8621, 4.1.1), jede Mailbox trägt sie.
    async fn eigene_schluesselwoerter(&self, _pfad: &str) -> Ergebnis<bool> {
        Ok(true)
    }

    async fn ordner_sicherstellen(&self, name: &str) -> Ergebnis<String> {
        let konto = self.konto_id().await?;
        let liste = self
            .aufrufen(
                "Mailbox/get",
                json!({ "accountId": konto, "properties": ["id", "name", "parentId"] }),
            )
            .await?;
        let vorhanden = liste
            .get("list")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|ordner| {
                ordner.get("name").and_then(Value::as_str) == Some(name)
                    && ordner.get("parentId").is_none_or(Value::is_null)
            })
            .and_then(|ordner| ordner.get("id").and_then(Value::as_str));
        if let Some(id) = vorhanden {
            return Ok(id.to_owned());
        }
        let antwort = self
            .aufrufen(
                "Mailbox/set",
                json!({ "accountId": konto, "create": { "neu": { "name": name } } }),
            )
            .await?;
        antwort
            .pointer("/created/neu/id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                Protokollfehler::Unerwartet(format!("Der Ordner „{name}“ ließ sich nicht anlegen"))
            })
    }

    /// Senden heisst bei JMAP: die Nachricht erst als Entwurf einlegen, dann
    /// einliefern. Der Entwurf wird nach geglückter Einlieferung vom Server
    /// selbst gelöscht (`onSuccessDestroyEmail`) — die Kopie in „Gesendet"
    /// legt der Kern danach getrennt ab, mit Blindkopie-Zeile, die hier
    /// fehlen muss.
    async fn senden(&self, roh: &[u8], absender: &str, empfaenger: &[String]) -> Ergebnis<()> {
        if !self.sitzung().await?.kann_senden {
            return Err(Protokollfehler::Unerwartet(
                "dieser Server bietet Senden über JMAP nicht an".to_owned(),
            ));
        }
        let konto = self.konto_id().await?;
        let identitaet = self.identitaet(absender).await?;

        let ablage = match self.ordner_mit_rolle("drafts").await? {
            Some(ordner) => ordner,
            None => self.ordner_mit_rolle("sent").await?.ok_or_else(|| {
                Protokollfehler::Unerwartet(
                    "weder Entwürfe- noch Gesendet-Ordner zum Einliefern".to_owned(),
                )
            })?,
        };
        let jetzt = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|dauer| dauer.as_millis() as i64)
            .unwrap_or(0);
        let entwurf = self
            .einlegen(
                &ablage,
                roh,
                jetzt,
                &["$draft".to_owned(), "$seen".to_owned()],
            )
            .await?;

        let antwort = self
            .aufrufen_mit(
                SENDEN,
                "EmailSubmission/set",
                json!({
                    "accountId": konto,
                    "create": { "auftrag": {
                        "identityId": identitaet,
                        "emailId": entwurf,
                        // Der Umschlag ausdrücklich: Ohne ihn liest der
                        // Server die Empfänger aus den Kopfzeilen — und dort
                        // steht die Blindkopie nicht.
                        "envelope": {
                            "mailFrom": { "email": absender },
                            "rcptTo": empfaenger
                                .iter()
                                .map(|adresse| json!({ "email": adresse }))
                                .collect::<Vec<_>>(),
                        }
                    }},
                    "onSuccessDestroyEmail": ["#auftrag"]
                }),
            )
            .await;

        let fehler = match &antwort {
            Ok(antwort) => antwort.pointer("/notCreated/auftrag").map(|fehler| {
                let art = fehler
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("unbekannt");
                let beschreibung = fehler
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                Protokollfehler::Unerwartet(format!("Einlieferung abgelehnt: {art} {beschreibung}"))
            }),
            Err(_) => None,
        };
        if antwort.is_err() || fehler.is_some() {
            // Den Entwurf nicht liegen lassen: Sonst steht nach jedem
            // gescheiterten Versuch eine Kopie mehr in den Entwürfen.
            let _ = self
                .aufrufen(
                    "Email/set",
                    json!({ "accountId": konto, "destroy": [entwurf] }),
                )
                .await;
        }
        antwort?;
        match fehler {
            Some(fehler) => Err(fehler),
            None => Ok(()),
        }
    }

    async fn klingel(&self, _pfad: &str) -> Ergebnis<Option<Box<dyn Klingel>>> {
        let Some(vorlage) = self.sitzung().await?.ereignis_vorlage.clone() else {
            tracing::info!(basis = %self.basis, "JMAP-Server ohne eventSourceUrl — es bleibt der Takt");
            return Ok(None);
        };
        // Nur Email und Mailbox: Das sind die Typen, nach denen ein Abgleich
        // fragt. `closeafter=no` hält den Strom offen; `ping` lässt den
        // Server ein Lebenszeichen schicken, an dessen Ausbleiben eine tote
        // Verbindung zu erkennen ist.
        let adresse = vorlage
            .replace("{types}", "Email,Mailbox")
            .replace("{closeafter}", "no")
            .replace("{ping}", &PING.as_secs().to_string());
        let antwort = self
            .klient()?
            .get(&adresse)
            .basic_auth(&self.benutzer, Some(&self.geheimnis))
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .send()
            .await
            .map_err(|fehler| Protokollfehler::NichtErreichbar(format!("Push: {fehler}")))?;
        if antwort.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(Protokollfehler::AnmeldungAbgelehnt(
                "JMAP-Push abgelehnt".to_owned(),
            ));
        }
        if !antwort.status().is_success() {
            return Err(Protokollfehler::NichtErreichbar(format!(
                "Push: HTTP {}",
                antwort.status()
            )));
        }
        tracing::debug!(basis = %self.basis, "JMAP-Klingel steht");
        Ok(Some(Box::new(JmapKlingel {
            antwort,
            puffer: Vec::new(),
            lebenszeichen: tokio::time::Instant::now(),
        })))
    }

    async fn pruefen(&self) -> Ergebnis<()> {
        self.ordner().await?;
        // Kein Fehler, wenn der Server JMAP-Senden nicht anbietet: Dann
        // scheitert erst das Senden, mit einer klaren Meldung. Hier wird nur
        // protokolliert.
        if !self.sitzung().await?.kann_senden {
            tracing::warn!("JMAP-Server bietet kein Senden an");
        }
        Ok(())
    }
}

/// Wie oft der Server ein Lebenszeichen in den Push-Strom schreiben soll.
const PING: std::time::Duration = std::time::Duration::from_secs(30);

/// Kommt so lange gar nichts — nicht einmal ein Ping —, gilt der Strom als
/// tot. Zwei Pings und etwas Luft: Ein einzelner verspäteter soll nicht
/// gleich eine neue Verbindung kosten.
const STILLE_TOT: std::time::Duration = std::time::Duration::from_secs(75);

/// JMAP-Push über Server-Sent Events, von Hand gelesen: Das Format sind
/// Zeilen `event:` und `data:`, getrennt durch eine Leerzeile — dafür keine
/// eigene Abhängigkeit.
pub struct JmapKlingel {
    antwort: reqwest::Response,
    /// Was vom Strom gelesen, aber noch keine vollständige Nachricht ist.
    puffer: Vec<u8>,
    /// Wann zuletzt irgendetwas kam.
    lebenszeichen: tokio::time::Instant,
}

/// Eine vollständige SSE-Nachricht vorn aus dem Puffer, falls schon da.
/// Gibt den Ereignisnamen zurück (`message`, wenn keiner angegeben ist).
fn sse_nachricht(puffer: &mut Vec<u8>) -> Option<String> {
    let ende = puffer
        .windows(2)
        .position(|zwei| zwei == b"\n\n")
        .map(|stelle| (stelle, 2))
        .into_iter()
        .chain(
            puffer
                .windows(4)
                .position(|vier| vier == b"\r\n\r\n")
                .map(|stelle| (stelle, 4)),
        )
        .min_by_key(|(stelle, _)| *stelle)?;
    let nachricht: Vec<u8> = puffer.drain(..ende.0 + ende.1).collect();
    let text = String::from_utf8_lossy(&nachricht);
    let mut name = None;
    let mut daten = false;
    for zeile in text.lines() {
        if let Some(wert) = zeile.strip_prefix("event:") {
            name = Some(wert.trim().to_owned());
        } else if zeile.starts_with("data:") {
            daten = true;
        }
    }
    // Nur Kommentare (`: …`) oder leer: keine Nachricht, aber verbraucht.
    if name.is_none() && !daten {
        return Some(String::new());
    }
    Some(name.unwrap_or_else(|| "message".to_owned()))
}

#[async_trait]
impl Klingel for JmapKlingel {
    async fn warten(&mut self, hoechstens: std::time::Duration) -> Ergebnis<Meldung> {
        let ende = tokio::time::Instant::now() + hoechstens;
        loop {
            // Erst, was schon im Puffer liegt. Kamen mehrere Änderungen
            // auf einmal, läutet es EINMAL — ein Abgleich holt sie alle.
            let mut geaendert = false;
            while let Some(name) = sse_nachricht(&mut self.puffer) {
                // `state` ist die Zustandsänderung (RFC 8620 §7.3); ein
                // Server, der den Namen weglässt, schickt sie als `message`.
                // `ping` und Kommentare sind nur Lebenszeichen.
                if name == "state" || name == "message" {
                    geaendert = true;
                }
            }
            if geaendert {
                return Ok(Meldung::Geaendert);
            }

            let tot_ab = self.lebenszeichen + STILLE_TOT;
            let bis = ende.min(tot_ab);
            match tokio::time::timeout_at(bis, self.antwort.chunk()).await {
                Ok(Ok(Some(stueck))) => {
                    self.lebenszeichen = tokio::time::Instant::now();
                    self.puffer.extend_from_slice(&stueck);
                }
                Ok(Ok(None)) => {
                    return Err(Protokollfehler::NichtErreichbar(
                        "der Server hat den Push-Strom beendet".to_owned(),
                    ));
                }
                Ok(Err(fehler)) => {
                    return Err(Protokollfehler::NichtErreichbar(format!("Push: {fehler}")));
                }
                Err(_) if tokio::time::Instant::now() >= tot_ab => {
                    return Err(Protokollfehler::NichtErreichbar(
                        "Push-Strom ohne Lebenszeichen".to_owned(),
                    ));
                }
                Err(_) => return Ok(Meldung::Still),
            }
        }
    }
}

/// `Email/set` meldet Fehlschläge je Kennung in `notUpdated` — mit HTTP 200.
/// Ein Schlüssel als Teil eines JSON-Zeigers (RFC 6901): `~` und `/`
/// müssen maskiert werden. Mailbox-Ids sind meist harmlos, aber nicht
/// zugesichert.
/// Was `Email/changes` gemeldet hat.
struct Geaendert {
    kennungen: Vec<String>,
    /// Bis hierhin reicht es.
    zustand: String,
}

/// Ein Feld, das eine Liste sein MUSS. Fehlt es, ist das ein Fehler und keine
/// leere Liste.
fn liste(antwort: &Value, feld: &str) -> Ergebnis<Vec<Value>> {
    antwort
        .get(feld)
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| Protokollfehler::Unerwartet(format!("Antwort ohne `{feld}`")))
}

fn liegt_in(eintrag: &Value, pfad: &str) -> bool {
    eintrag
        .pointer(&format!("/mailboxIds/{}", json_zeiger(pfad)))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn json_zeiger(schluessel: &str) -> String {
    schluessel.replace('~', "~0").replace('/', "~1")
}

fn pruefe_nicht_geaendert(antwort: &Value, kennung: &str) -> Ergebnis<()> {
    if let Some(fehler) = antwort.pointer(&format!("/notUpdated/{kennung}")) {
        let art = fehler
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("unbekannt");
        return Err(Protokollfehler::Unerwartet(format!(
            "{kennung} nicht geändert: {art}"
        )));
    }
    Ok(())
}

fn als_schluesselwort(flagge: &Flagge) -> String {
    match flagge {
        Flagge::Gelesen => "$seen".to_owned(),
        Flagge::Markiert => "$flagged".to_owned(),
        Flagge::Beantwortet => "$answered".to_owned(),
        Flagge::Weitergeleitet => "$forwarded".to_owned(),
        Flagge::Entwurf => "$draft".to_owned(),
        Flagge::Geloescht => "$deleted".to_owned(),
        Flagge::Eigen(name) => name.to_lowercase(),
    }
}

fn aus_schluesselwort(wort: &str) -> Flagge {
    match wort {
        "$seen" => Flagge::Gelesen,
        "$flagged" => Flagge::Markiert,
        "$answered" => Flagge::Beantwortet,
        "$forwarded" => Flagge::Weitergeleitet,
        "$draft" => Flagge::Entwurf,
        "$deleted" => Flagge::Geloescht,
        sonstiges => Flagge::Eigen(sonstiges.to_owned()),
    }
}

fn als_kopfzeilen(eintrag: &Value) -> Option<Kopfzeilen> {
    let kennung = eintrag.get("id")?.as_str()?.to_owned();

    let zeitpunkt_text = eintrag
        .get("sentAt")
        .and_then(Value::as_str)
        .or_else(|| eintrag.get("receivedAt").and_then(Value::as_str))
        .unwrap_or_default();

    let einzelne_kennung = |feld: &str| -> Option<String> {
        eintrag
            .get(feld)
            .and_then(Value::as_array)
            .and_then(|liste| liste.first())
            .and_then(Value::as_str)
            .map(str::to_owned)
    };

    let anschriften = |feld: &str| -> Vec<Anschrift> {
        eintrag
            .get(feld)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|person| {
                Some(Anschrift {
                    name: person
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned),
                    adresse: person.get("email")?.as_str()?.to_owned(),
                })
            })
            .collect()
    };

    Some(Kopfzeilen {
        kennung,
        message_id: einzelne_kennung("messageId"),
        in_reply_to: einzelne_kennung("inReplyTo"),
        references: eintrag
            .get("references")
            .and_then(Value::as_array)
            .map(|liste| {
                liste
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        betreff: eintrag
            .get("subject")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        von_name: eintrag
            .pointer("/from/0/name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
        von: eintrag
            .pointer("/from/0/email")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        an: anschriften("to"),
        kopie: anschriften("cc"),
        gesendet_am: zeitpunkt::aus_rfc3339(zeitpunkt_text).unwrap_or(0),
        groesse: eintrag.get("size").and_then(Value::as_u64).unwrap_or(0) as u32,
        flaggen: eintrag
            .get("keywords")
            .and_then(Value::as_object)
            .map(|wörter| wörter.keys().map(|wort| aus_schluesselwort(wort)).collect())
            .unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    type Drehbuch = Arc<dyn Fn(&str, &Value) -> Value + Send + Sync>;

    /// Ein JMAP-Server zum Anfassen: beantwortet jeden Methodenaufruf mit dem,
    /// was das Drehbuch sagt, und schreibt mit, was gefragt wurde. Kein
    /// Stalwart nötig, und die Grenzfälle (`cannotCalculateChanges`,
    /// `hasMoreChanges`) lassen sich gezielt auslösen — was ein echter Server
    /// nur selten tut.
    async fn nachahmer(drehbuch: Drehbuch) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
        let horcher = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binden");
        let basis = format!("http://{}", horcher.local_addr().expect("Adresse"));
        let mitschrift = Arc::new(Mutex::new(Vec::new()));
        let protokoll = mitschrift.clone();
        let api = basis.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut strom, _)) = horcher.accept().await else {
                    return;
                };
                let mut puffer = Vec::new();
                let mut stueck = [0u8; 4096];
                // Kopf lesen, dann so viel Rumpf, wie Content-Length sagt.
                let (kopf_ende, laenge) = loop {
                    let n = strom.read(&mut stueck).await.unwrap_or(0);
                    if n == 0 {
                        break (None, 0);
                    }
                    puffer.extend_from_slice(&stueck[..n]);
                    if let Some(stelle) = puffer.windows(4).position(|w| w == b"\r\n\r\n") {
                        let kopf = String::from_utf8_lossy(&puffer[..stelle]).to_lowercase();
                        let laenge = kopf
                            .lines()
                            .find_map(|z| z.strip_prefix("content-length:"))
                            .and_then(|w| w.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        break (Some(stelle + 4), laenge);
                    }
                };
                let Some(kopf_ende) = kopf_ende else { continue };
                while puffer.len() < kopf_ende + laenge {
                    let n = strom.read(&mut stueck).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    puffer.extend_from_slice(&stueck[..n]);
                }

                let antwort = if puffer.starts_with(b"GET") {
                    json!({
                        "apiUrl": format!("{api}/api"),
                        "primaryAccounts": { "urn:ietf:params:jmap:mail": "konto1" }
                    })
                } else {
                    let rumpf: Value =
                        serde_json::from_slice(&puffer[kopf_ende..]).expect("JSON-Rumpf");
                    let methode = rumpf.pointer("/methodCalls/0/0").and_then(Value::as_str);
                    let argumente = rumpf.pointer("/methodCalls/0/1").cloned();
                    let (methode, argumente) = (
                        methode.unwrap_or_default().to_owned(),
                        argumente.unwrap_or_default(),
                    );
                    protokoll
                        .lock()
                        .unwrap()
                        .push((methode.clone(), argumente.clone()));
                    let ergebnis = drehbuch(&methode, &argumente);
                    let name = if ergebnis.get("type").is_some() {
                        "error".into()
                    } else {
                        methode
                    };
                    json!({ "methodResponses": [[name, ergebnis, "0"]] })
                };
                let text = antwort.to_string();
                let _ = strom
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
                            text.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        (basis, mitschrift)
    }

    fn email(id: &str, mailbox: &str) -> Value {
        json!({
            "id": id, "subject": format!("Betreff {id}"), "from": [{ "email": "a@b.de" }],
            "receivedAt": "2026-12-14T10:00:00Z", "size": 10,
            "keywords": { "$seen": true }, "mailboxIds": { mailbox: true }
        })
    }

    fn stand(zustand: &str) -> Stand {
        Stand {
            zustand: Some(zustand.into()),
            ..Stand::default()
        }
    }

    #[tokio::test]
    async fn loeschen_nimmt_schon_weg_als_erfolg_und_meldet_alles_andere() {
        let (basis, mitschrift) = nachahmer(Arc::new(|_, argumente| {
            match argumente.pointer("/destroy/0").and_then(Value::as_str) {
                Some("weg") => json!({ "notDestroyed": { "weg": { "type": "notFound" } } }),
                Some("gesperrt") => json!({ "notDestroyed": { "gesperrt": { "type": "forbidden" } } }),
                _ => json!({ "destroyed": ["da"] }),
            }
        }))
        .await;
        let backend = JmapBackend::neu(basis, "a".into(), "b".into());
        let ort = |kennung: &str| Fundort {
            kennung: kennung.to_owned(),
            uidvalidity: None,
        };
        assert!(backend.endgueltig_loeschen("d", &ort("da")).await.expect("da"));
        assert!(backend.endgueltig_loeschen("d", &ort("weg")).await.expect("weg"));
        assert!(backend.endgueltig_loeschen("d", &ort("gesperrt")).await.is_err());
        assert!(mitschrift.lock().unwrap().iter().all(|(m, _)| m == "Email/set"));
    }

    #[tokio::test]
    async fn die_serversuche_fragt_mit_text_wie_getippt_ueber_alle_mailboxen() {
        let (basis, mitschrift) = nachahmer(Arc::new(|methode, _| match methode {
            "Email/query" => json!({ "ids": ["e1", "e2"] }),
            _ => json!({ "list": [
                // In zwei gesuchten Mailboxen: zwei Funde.
                {
                    "id": "e1", "subject": "Grüße",
                    "from": [{ "name": "Eva Klein", "email": "a@b.de" }],
                    "to": [{ "name": "Max Muster", "email": "m@b.de" }, { "name": null, "email": "e@b.de" }],
                    "cc": null,
                    "receivedAt": "2026-12-14T10:00:00Z", "size": 10, "keywords": {},
                    "mailboxIds": { "eingang": true, "archiv": true }
                },
                // Nur in einer Mailbox, nach der niemand gefragt hat.
                email("e2", "fremd")
            ]}),
        }))
        .await;
        let backend = JmapBackend::neu(basis, "a".into(), "b".into());
        let ergebnis = backend
            .suchen(&["eingang".into(), "archiv".into()], "  Grüße Müller ", 25)
            .await
            .expect("suchen");

        let mitschrift = mitschrift.lock().unwrap();
        let (methode, anfrage) = &mitschrift[0];
        assert_eq!(methode, "Email/query");
        // Eingabe wie getippt (ohne Rand), keine Faltung, kein `inMailbox`.
        assert_eq!(anfrage["filter"], json!({ "text": "Grüße Müller" }));
        assert_eq!(anfrage["limit"], json!(25));
        assert_eq!(anfrage["sort"][0]["property"], json!("receivedAt"));
        let (methode, anfrage) = &mitschrift[1];
        assert_eq!(methode, "Email/get");
        assert_eq!(anfrage["ids"], json!(["e1", "e2"]));
        assert!(
            anfrage["properties"]
                .as_array()
                .expect("Eigenschaften")
                .contains(&json!("mailboxIds"))
        );

        let mut orte: Vec<(String, String)> = ergebnis
            .funde
            .iter()
            .map(|fund| (fund.pfad.clone(), fund.kopfzeilen.kennung.clone()))
            .collect();
        orte.sort();
        assert_eq!(
            orte,
            vec![
                ("archiv".to_owned(), "e1".to_owned()),
                ("eingang".to_owned(), "e1".to_owned())
            ]
        );
        let kopf = &ergebnis.funde[0].kopfzeilen;
        assert_eq!(kopf.betreff, "Grüße");
        assert_eq!(kopf.von_name.as_deref(), Some("Eva Klein"));
        assert_eq!(kopf.von, "a@b.de");
        let an: Vec<_> = kopf.an.iter().map(|p| (p.name.as_deref(), p.adresse.as_str())).collect();
        assert_eq!(an, [(Some("Max Muster"), "m@b.de"), (None, "e@b.de")]);
        assert_eq!(kopf.kopie, []);
        for feld in ["to", "cc"] {
            assert!(anfrage["properties"].as_array().expect("Liste").contains(&json!(feld)));
        }
        assert!(ergebnis.abgelehnt.is_empty());
    }

    #[tokio::test]
    async fn eine_leere_serversuche_fragt_nicht_erst() {
        let (basis, mitschrift) = nachahmer(Arc::new(|_, _| json!({ "ids": [] }))).await;
        let backend = JmapBackend::neu(basis, "a".into(), "b".into());
        let ergebnis = backend
            .suchen(&["eingang".into()], "   ", 25)
            .await
            .expect("leer");
        assert!(ergebnis.funde.is_empty());
        assert!(mitschrift.lock().unwrap().is_empty());
        // Kein Treffer: kein Email/get hinterher.
        let ergebnis = backend
            .suchen(&["eingang".into()], "nichts", 25)
            .await
            .expect("keins");
        assert!(ergebnis.funde.is_empty());
        let methoden: Vec<String> = mitschrift
            .lock()
            .unwrap()
            .iter()
            .map(|(m, _)| m.clone())
            .collect();
        assert_eq!(methoden, vec!["Email/query"]);
    }

    #[tokio::test]
    async fn die_message_id_findet_genau_ihre_nachricht() {
        let (basis, _) = nachahmer(Arc::new(|methode, _| match methode {
            "Email/query" => json!({ "ids": ["e1", "e2"] }),
            _ => json!({ "list": [
                { "id": "e1", "messageId": ["entwurf.a.1@rustymail"] },
                { "id": "e2", "messageId": null }
            ]}),
        }))
        .await;
        let backend = JmapBackend::neu(basis, "a".into(), "b".into());
        let treffer = backend
            .nach_message_id("d", "entwurf.a.1@rustymail")
            .await
            .expect("suchen")
            .fundorte();
        assert_eq!(treffer.len(), 1);
        assert_eq!(treffer[0].kennung, "e1");
    }

    #[tokio::test]
    async fn ohne_zustand_kein_aenderungsweg_und_keine_anfrage() {
        let (basis, mitschrift) = nachahmer(Arc::new(|_, _| json!({}))).await;
        let backend = JmapBackend::neu(basis, "u".into(), "p".into());
        let ergebnis = backend
            .aenderungen("m1", &Stand::default(), &[])
            .await
            .expect("Ergebnis");
        assert!(ergebnis.is_none());
        assert!(mitschrift.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn cannot_calculate_changes_heisst_voller_abgleich() {
        let (basis, _) = nachahmer(Arc::new(|methode, _| match methode {
            "Email/changes" => json!({ "type": "cannotCalculateChanges" }),
            _ => json!({}),
        }))
        .await;
        let backend = JmapBackend::neu(basis, "u".into(), "p".into());
        let ergebnis = backend
            .aenderungen("m1", &stand("s1"), &[])
            .await
            .expect("kein Fehler");
        assert!(ergebnis.is_none(), "muss auf den vollen Weg zurückfallen");
    }

    #[tokio::test]
    async fn ein_anderer_fehler_bleibt_ein_fehler() {
        let (basis, _) = nachahmer(Arc::new(|_, _| json!({ "type": "serverFail" }))).await;
        let backend = JmapBackend::neu(basis, "u".into(), "p".into());
        assert!(backend.aenderungen("m1", &stand("s1"), &[]).await.is_err());
    }

    #[tokio::test]
    async fn keine_aenderung_kostet_genau_einen_aufruf() {
        let (basis, mitschrift) = nachahmer(Arc::new(|_, _| {
            json!({ "newState": "s1", "hasMoreChanges": false,
                    "created": [], "updated": [], "destroyed": [] })
        }))
        .await;
        let backend = JmapBackend::neu(basis, "u".into(), "p".into());
        let ergebnis = backend
            .aenderungen("m1", &stand("s1"), &[])
            .await
            .expect("Ergebnis")
            .expect("Änderungsweg");
        assert!(ergebnis.kopfzeilen.is_empty() && ergebnis.entfernt.is_empty());
        assert_eq!(ergebnis.stand.zustand.as_deref(), Some("s1"));
        let aufrufe: Vec<String> = mitschrift
            .lock()
            .unwrap()
            .iter()
            .map(|(m, _)| m.clone())
            .collect();
        assert_eq!(aufrufe, vec!["Email/changes"]);
    }

    #[tokio::test]
    async fn aenderungen_ueber_mehrere_runden_nach_ordner_sortiert() {
        let (basis, mitschrift) = nachahmer(Arc::new(|methode, argumente| {
            match (methode, argumente.get("sinceState").and_then(Value::as_str)) {
                ("Email/changes", Some("s1")) => json!({
                    "newState": "s2", "hasMoreChanges": true,
                    "created": ["neu"], "updated": [], "destroyed": ["weg"]
                }),
                ("Email/changes", Some("s2")) => json!({
                    "newState": "s3", "hasMoreChanges": false,
                    "created": [], "updated": ["gelesen", "verschoben", "verschwunden"],
                    "destroyed": []
                }),
                ("Email/get", _) => json!({
                    "state": "s3",
                    "list": [email("neu", "m1"), email("gelesen", "m1"), email("verschoben", "m2")],
                    "notFound": ["verschwunden"]
                }),
                _ => json!({ "type": "unknownMethod" }),
            }
        }))
        .await;
        let backend = JmapBackend::neu(basis, "u".into(), "p".into());
        let ergebnis = backend
            .aenderungen("m1", &stand("s1"), &[])
            .await
            .expect("Ergebnis")
            .expect("Änderungsweg");

        let mut im_ordner: Vec<_> = ergebnis
            .kopfzeilen
            .iter()
            .map(|k| k.kennung.as_str())
            .collect();
        im_ordner.sort();
        assert_eq!(im_ordner, vec!["gelesen", "neu"]);
        assert!(
            ergebnis
                .kopfzeilen
                .iter()
                .all(|k| k.flaggen.contains(&Flagge::Gelesen))
        );
        let mut entfernt = ergebnis.entfernt.clone();
        entfernt.sort();
        assert_eq!(entfernt, vec!["verschoben", "verschwunden", "weg"]);
        assert_eq!(ergebnis.stand.zustand.as_deref(), Some("s3"));

        // Email/get fragt nur nach den Geänderten — und nach `mailboxIds`.
        let mitschrift = mitschrift.lock().unwrap();
        let (_, get) = mitschrift
            .iter()
            .find(|(m, _)| m == "Email/get")
            .expect("Email/get");
        assert_eq!(get["ids"].as_array().map(Vec::len), Some(4));
        assert!(
            get["properties"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p == "mailboxIds")
        );
    }

    #[tokio::test]
    async fn die_erste_seite_bringt_den_zustand_mit() {
        let (basis, mitschrift) = nachahmer(Arc::new(|methode, _| match methode {
            "Email/query" => json!({ "ids": ["e1"], "total": 1 }),
            "Email/get" => json!({ "state": "s9", "list": [email("e1", "m1")] }),
            _ => json!({ "type": "unknownMethod" }),
        }))
        .await;
        let backend = JmapBackend::neu(basis, "u".into(), "p".into());
        let seite = backend.kopfzeilen("m1", None, 50).await.expect("Seite");
        assert_eq!(seite.stand.and_then(|s| s.zustand).as_deref(), Some("s9"));

        // Der Zustand kommt VOR der Abfrage — sonst ginge verloren, was
        // dazwischen ankommt.
        let reihenfolge: Vec<String> = mitschrift
            .lock()
            .unwrap()
            .iter()
            .map(|(m, _)| m.clone())
            .collect();
        assert_eq!(reihenfolge, vec!["Email/get", "Email/query", "Email/get"]);

        let weitere = backend
            .kopfzeilen("m1", Some("1"), 50)
            .await
            .expect("Seite 2");
        assert!(
            weitere.stand.is_none(),
            "nur die erste Seite trägt einen Stand"
        );
    }

    /// Ein Server, der höchstens drei Kennungen je Anfrage herausgibt.
    async fn knauseriger_server(wackelt: bool) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
        nachahmer(Arc::new(move |methode, argumente| match methode {
            "Email/query" => {
                let ab = argumente["position"].as_u64().unwrap();
                let ids: Vec<String> = (ab..8).take(3).map(|n| format!("e{n}")).collect();
                let stand = if wackelt { format!("q{ab}") } else { "q".into() };
                json!({ "ids": ids, "queryState": stand })
            }
            _ => {
                let ids = argumente["ids"].as_array().unwrap();
                let liste: Vec<Value> = ids
                    .iter()
                    .map(|id| email(id.as_str().unwrap(), "m1"))
                    .collect();
                json!({ "list": liste })
            }
        }))
        .await
    }

    fn menge(kennungen: &[&str]) -> HashSet<String> {
        kennungen.iter().map(|id| (*id).to_owned()).collect()
    }

    async fn nachschub(basis: String, bekannte: &[&str], nochmal: &[&str]) -> (Vec<String>, bool) {
        let schub = JmapBackend::neu(basis, "u".into(), "p".into())
            .fehlende("m1", &menge(bekannte), &menge(nochmal), 2)
            .await
            .expect("Nachschub");
        let ids = schub.kopfzeilen.into_iter().map(|kopf| kopf.kennung);
        (ids.collect(), schub.vollstaendig)
    }

    #[tokio::test]
    async fn nachgeholt_werden_die_neuesten_fehlenden() {
        let (basis, mitschrift) = knauseriger_server(false).await;
        // e0 ist neu seit dem Abgleich und gehört ihm; e2 ist eine Lücke.
        let (ids, vollstaendig) = nachschub(basis.clone(), &["e1", "e3"], &[]).await;
        assert_eq!((ids, vollstaendig), (vec!["e2".into(), "e4".into()], false));
        // Nicht weiter gefragt als nötig.
        let anfragen = mitschrift.lock().unwrap().len();
        assert_eq!(anfragen, 3, "zwei Email/query und ein Email/get");

        let (ids, vollstaendig) =
            nachschub(basis.clone(), &["e1", "e2", "e3", "e4", "e5"], &[]).await;
        assert_eq!((ids, vollstaendig), (vec!["e6".into(), "e7".into()], true));
        let (ids, _) = nachschub(basis, &["e1", "e2"], &["e2"]).await;
        assert_eq!(ids, ["e2", "e3"]);
    }

    #[tokio::test]
    async fn ein_ordner_in_bewegung_gilt_nicht_als_vollstaendig() {
        let (basis, _) = knauseriger_server(true).await;
        let (ids, vollstaendig) = nachschub(basis, &["e1", "e2", "e3", "e4", "e5"], &[]).await;
        assert_eq!((ids, vollstaendig), (vec!["e6".into(), "e7".into()], false));
    }

    #[tokio::test]
    async fn der_aufbau_wird_ohne_die_mails_geholt() {
        let (basis, mitschrift) = nachahmer(Arc::new(|_, _| {
            json!({ "list": [
                { "id": "a", "bodyStructure": { "type": "multipart/mixed", "subParts": [
                    { "type": "text/plain" },
                    { "type": "application/pdf", "name": "a.pdf", "disposition": "attachment" }
                ] } },
                { "id": "b", "bodyStructure": { "type": "text/plain" } }
            ], "notFound": ["c"] })
        }))
        .await;
        let kennungen = ["a", "b", "c"].map(str::to_owned);
        let befunde = JmapBackend::neu(basis, "u".into(), "p".into())
            .mit_anhang("m1", &kennungen)
            .await
            .expect("Befunde");
        assert_eq!(befunde, [("a".to_owned(), true), ("b".to_owned(), false)]);
        let (methode, anfrage) = mitschrift.lock().unwrap()[0].clone();
        assert_eq!(methode, "Email/get");
        assert_eq!(anfrage["properties"], json!(["id", "bodyStructure"]));
        assert_eq!(anfrage["ids"], json!(["a", "b", "c"]));
    }

    /// Ein Server mit Push-Strom: `/.well-known/jmap` nennt eine
    /// `eventSourceUrl`, und was der Test in den Kanal legt, geht wörtlich in
    /// den offenen Strom. Fällt der Kanal, legt der Server auf.
    async fn push_nachahmer() -> (
        String,
        tokio::sync::mpsc::UnboundedSender<&'static str>,
        Arc<Mutex<Vec<String>>>,
    ) {
        let horcher = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binden");
        let basis = format!("http://{}", horcher.local_addr().expect("Adresse"));
        let (sender, empfaenger) = tokio::sync::mpsc::unbounded_channel::<&'static str>();
        let empfaenger = Arc::new(tokio::sync::Mutex::new(empfaenger));
        let anfragen = Arc::new(Mutex::new(Vec::new()));
        let mitschrift = anfragen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut strom, _)) = horcher.accept().await else {
                    return;
                };
                let mut puffer = Vec::new();
                let mut stueck = [0u8; 4096];
                while !puffer.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = strom.read(&mut stueck).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    puffer.extend_from_slice(&stueck[..n]);
                }
                let zeile = String::from_utf8_lossy(&puffer)
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                mitschrift.lock().unwrap().push(zeile.clone());
                if zeile.contains("/.well-known/jmap") {
                    let text = json!({
                        "apiUrl": "/api",
                        "eventSourceUrl": "/ereignisse?types={types}&closeafter={closeafter}&ping={ping}",
                        "primaryAccounts": { "urn:ietf:params:jmap:mail": "konto1" }
                    })
                    .to_string();
                    let _ = strom
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                                 Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
                                text.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                    continue;
                }
                let empfaenger = empfaenger.clone();
                tokio::spawn(async move {
                    let _ = strom
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                              Connection: close\r\n\r\n",
                        )
                        .await;
                    let mut empfaenger = empfaenger.lock().await;
                    while let Some(teil) = empfaenger.recv().await {
                        if strom.write_all(teil.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                });
            }
        });
        (basis, sender, anfragen)
    }

    #[tokio::test]
    async fn push_laeutet_bei_zustandsaenderung_und_nicht_beim_ping() {
        let (basis, strom, anfragen) = push_nachahmer().await;
        let backend = JmapBackend::neu(basis, "u".into(), "p".into());
        let mut klingel = backend
            .klingel("egal")
            .await
            .expect("Klingel")
            .expect("Server kann Push");

        strom
            .send("event: ping\ndata: {\"interval\":30}\n\n")
            .unwrap();
        let meldung = klingel
            .warten(std::time::Duration::from_millis(300))
            .await
            .expect("warten");
        assert_eq!(meldung, Meldung::Still, "ein Ping ist keine Änderung");

        // Zwei Änderungen in einem Stück, eine davon mit CRLF: läutet
        // einmal, nicht zweimal.
        strom
            .send(
                "event: state\ndata: {\"@type\":\"StateChange\",\"changed\":{\"konto1\":{\"Email\":\"s2\"}}}\n\n\
                 event: state\r\ndata: {\"@type\":\"StateChange\"}\r\n\r\n",
            )
            .unwrap();
        let start = std::time::Instant::now();
        let meldung = klingel
            .warten(std::time::Duration::from_secs(5))
            .await
            .expect("warten");
        assert_eq!(meldung, Meldung::Geaendert);
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
        let meldung = klingel
            .warten(std::time::Duration::from_millis(200))
            .await
            .expect("warten");
        assert_eq!(meldung, Meldung::Still, "beide Änderungen in einem Läuten");

        let ereignisse = anfragen
            .lock()
            .unwrap()
            .iter()
            .find(|z| z.contains("/ereignisse"))
            .cloned()
            .expect("Push-Strom angefragt");
        assert!(
            ereignisse.contains("types=Email,Mailbox&closeafter=no&ping=30"),
            "{ereignisse}"
        );
    }

    #[tokio::test]
    async fn ein_beendeter_push_strom_ist_ein_verbindungsfehler() {
        let (basis, strom, _) = push_nachahmer().await;
        let backend = JmapBackend::neu(basis, "u".into(), "p".into());
        let mut klingel = backend.klingel("egal").await.unwrap().unwrap();
        drop(strom);
        let fehler = klingel
            .warten(std::time::Duration::from_secs(5))
            .await
            .expect_err("Ende des Stroms");
        assert!(
            matches!(fehler, Protokollfehler::NichtErreichbar(_)),
            "{fehler:?}"
        );
    }

    #[tokio::test]
    async fn ohne_event_source_keine_klingel() {
        let (basis, _) = nachahmer(Arc::new(|_, _| json!({}))).await;
        let backend = JmapBackend::neu(basis, "u".into(), "p".into());
        assert!(
            backend
                .klingel("egal")
                .await
                .expect("kein Fehler")
                .is_none()
        );
    }
}
