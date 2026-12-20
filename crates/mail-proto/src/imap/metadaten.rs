//! IMAP METADATA (RFC 5464): kleine private Einträge am Konto, die kein
//! Mailprogramm als Ordner oder Nachricht zeigt.
//!
//! Von Hand geführt statt über `Session::get_metadata`: Das macht aus einem
//! `NO` eine leere Antwort, und „da steht nichts" ist hier etwas anderes als
//! „der Server sagt es gerade nicht".

use async_imap::imap_proto::{MailboxDatum, Response, ResponseCode, Status};

use super::{Sitzung, uebersetze, verbindung_weg};
use crate::{Ergebnis, Kontonotiz, Protokollfehler};

/// Privat: nur für dieses Konto sichtbar, aber auf jedem seiner Geräte.
fn eintrag(schluessel: &str) -> String {
    format!("/private/vendor/rustymail/{schluessel}")
}

/// `METADATA` gilt für Ordner und Server, `METADATA-SERVER` nur für den
/// Server. Gebraucht wird nur der (leerer Ordnername).
async fn kann(sitzung: &mut Sitzung) -> Ergebnis<bool> {
    let faehigkeiten = sitzung.capabilities().await.map_err(uebersetze)?;
    Ok(faehigkeiten.has_str("METADATA") || faehigkeiten.has_str("METADATA-SERVER"))
}

pub(super) async fn lesen(sitzung: &mut Sitzung, schluessel: &str) -> Ergebnis<Kontonotiz> {
    if !kann(sitzung).await? {
        return Ok(Kontonotiz::KannNicht);
    }
    let eintrag = eintrag(schluessel);
    let mut wert = None;
    let abgelehnt = ausfuehren(sitzung, &format!("GETMETADATA \"\" {eintrag}"), |antwort| {
        if let Response::MailboxData(MailboxDatum::MetadataSolicited { values, .. }) = antwort {
            for gelesen in values {
                if gelesen.entry.eq_ignore_ascii_case(&eintrag) {
                    wert = gelesen.value.clone();
                }
            }
        }
    })
    .await?;
    match abgelehnt {
        Some(ablehnung) => Err(ablehnung.fehler()),
        None => Ok(wert
            .filter(|wert| !wert.is_empty())
            .map_or(Kontonotiz::Leer, Kontonotiz::Wert)),
    }
}

/// `None` löscht. `false`: Der Server kann keine privaten Einträge.
pub(super) async fn schreiben(
    sitzung: &mut Sitzung,
    schluessel: &str,
    wert: Option<&str>,
) -> Ergebnis<bool> {
    if !kann(sitzung).await? {
        return Ok(false);
    }
    let wert = match wert {
        None => "NIL".to_owned(),
        // Nur, was in Anführungszeichen ohne Maskierung auskommt: Die
        // Bibliothek nimmt Maskierungen beim Lesen nicht zurück.
        Some(wert)
            if wert
                .bytes()
                .all(|b| (b' '..=b'~').contains(&b) && !matches!(b, b'"' | b'\\')) =>
        {
            format!("\"{wert}\"")
        }
        Some(_) => {
            return Err(Protokollfehler::Unerwartet(
                "unzulässige Zeichen in einem METADATA-Wert".to_owned(),
            ));
        }
    };
    let befehl = format!("SETMETADATA \"\" ({} {wert})", eintrag(schluessel));
    match ausfuehren(sitzung, &befehl, |_| {}).await? {
        None => Ok(true),
        Some(ablehnung) if ablehnung.nicht_privat => Ok(false),
        Some(ablehnung) => Err(ablehnung.fehler()),
    }
}

struct Ablehnung {
    grund: String,
    /// `NO [METADATA NOPRIVATE]`: Private Einträge gibt es hier nicht.
    nicht_privat: bool,
}

impl Ablehnung {
    fn fehler(self) -> Protokollfehler {
        Protokollfehler::Unerwartet(format!("METADATA abgelehnt: {}", self.grund))
    }
}

/// Schickt einen Befehl und liest bis zu seiner Schlusszeile. Außen ein
/// Verbindungsfehler; innen die Ablehnung, wenn der Server `NO`/`BAD` sagt.
async fn ausfuehren(
    sitzung: &mut Sitzung,
    befehl: &str,
    mut hoeren: impl FnMut(&Response<'_>),
) -> Ergebnis<Option<Ablehnung>> {
    let marke = sitzung.run_command(befehl).await.map_err(uebersetze)?;
    loop {
        let antwort = sitzung
            .read_response()
            .await
            .map_err(|fehler| Protokollfehler::NichtErreichbar(fehler.to_string()))?
            .ok_or_else(verbindung_weg)?;
        match antwort.parsed() {
            Response::Done {
                tag,
                status,
                outcome,
            } if *tag == marke => {
                return Ok((*status != Status::Ok).then(|| Ablehnung {
                    grund: outcome
                        .information
                        .as_deref()
                        .unwrap_or_default()
                        .to_owned(),
                    nicht_privat: matches!(outcome.code, Some(ResponseCode::MetadataNoPrivate)),
                }));
            }
            andere => hoeren(andere),
        }
    }
}
