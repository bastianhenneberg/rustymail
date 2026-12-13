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

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::zeitpunkt;
use crate::{Ergebnis, Flagge, Kontobackend, Kopfzeilen, Ordner, Protokollfehler, Seite};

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
}

const LESEN: &[&str] = &["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"];
const SENDEN: &[&str] = &[
    "urn:ietf:params:jmap:core",
    "urn:ietf:params:jmap:mail",
    "urn:ietf:params:jmap:submission",
];

pub struct JmapBackend {
    /// Grundadresse des Servers, z. B. `https://mail.beispiel.de`.
    basis: String,
    benutzer: String,
    geheimnis: String,
    klient: reqwest::Client,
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
            klient: reqwest::Client::new(),
            sitzung: tokio::sync::OnceCell::new(),
        }
    }

    async fn sitzung(&self) -> Ergebnis<&Sitzung> {
        self.sitzung
            .get_or_try_init(|| async {
                let adresse = format!("{}/.well-known/jmap", self.basis);
                let antwort = self
                    .klient
                    .get(&adresse)
                    .basic_auth(&self.benutzer, Some(&self.geheimnis))
                    .send()
                    .await
                    .map_err(|fehler| {
                        Protokollfehler::NichtErreichbar(format!("{adresse}: {fehler}"))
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

                Ok(Sitzung {
                    api_adresse,
                    download_vorlage,
                    upload_vorlage,
                    konto_id,
                    kann_senden,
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
            .klient
            .post(&sitzung.api_adresse)
            .basic_auth(&self.benutzer, Some(&self.geheimnis))
            .json(&rumpf)
            .send()
            .await
            .map_err(|fehler| Protokollfehler::NichtErreichbar(fehler.to_string()))?;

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
            .klient
            .post(&adresse)
            .basic_auth(&self.benutzer, Some(&self.geheimnis))
            .header(reqwest::header::CONTENT_TYPE, "message/rfc822")
            .body(roh.to_vec())
            .send()
            .await
            .map_err(|fehler| Protokollfehler::NichtErreichbar(fehler.to_string()))?;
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
                    "properties": [
                        "id", "blobId", "subject", "from", "receivedAt", "sentAt",
                        "size", "keywords", "messageId", "inReplyTo", "references"
                    ]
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
        })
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

        let sitzung = self.sitzung().await?;
        let adresse = sitzung
            .download_vorlage
            .replace("{accountId}", &konto)
            .replace("{blobId}", blob_id)
            .replace("{name}", "nachricht.eml")
            .replace("{type}", "message/rfc822");

        let antwort = self
            .klient
            .get(&adresse)
            .basic_auth(&self.benutzer, Some(&self.geheimnis))
            .send()
            .await
            .map_err(|fehler| Protokollfehler::NichtErreichbar(fehler.to_string()))?;

        Ok(antwort
            .bytes()
            .await
            .map_err(|fehler| Protokollfehler::Unerwartet(fehler.to_string()))?
            .to_vec())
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

/// `Email/set` meldet Fehlschläge je Kennung in `notUpdated` — mit HTTP 200.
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
        von: eintrag
            .pointer("/from/0/email")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        gesendet_am: zeitpunkt::aus_rfc3339(zeitpunkt_text).unwrap_or(0),
        groesse: eintrag.get("size").and_then(Value::as_u64).unwrap_or(0) as u32,
        flaggen: eintrag
            .get("keywords")
            .and_then(Value::as_object)
            .map(|wörter| wörter.keys().map(|wort| aus_schluesselwort(wort)).collect())
            .unwrap_or_default(),
    })
}
