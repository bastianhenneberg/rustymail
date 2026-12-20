//! Die Datei, aus der ein Konto entsteht: `schluessel=wert` je Zeile, dasselbe
//! Format wie bei `rustymail konto-einrichten`. Nur Konten mit Passwort; die
//! Browser-Anmeldung braucht einen Menschen am selben Rechner.
//!
//! **Meldungen nennen Zeilennummern, nie den Inhalt einer Zeile**: Verrutscht
//! das Passwort, stünde es sonst im Protokoll.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use mail_core::{Anmeldeart, Kontoentwurf, Protokoll, Verbindungsdaten, Verschluesselung};

/// `smtp_…` fehlt: Der Dienst sendet nie.
const KONTO: [&str; 10] = [
    "adresse",
    "beschriftung",
    "absendername",
    "protokoll",
    "host",
    "port",
    "benutzer",
    "verschluesselung",
    "jmap_sitzung",
    "passwort",
];
const PASSWORT: [&str; 2] = ["adresse", "passwort"];

/// Liest die Datei, wenn nur ihr Besitzer sie lesen kann. Geprüft wird die
/// geöffnete Datei, nicht der Pfad: Dazwischen könnte sie jemand tauschen.
pub fn geschuetzt_lesen(pfad: &Path) -> Result<String, String> {
    let unlesbar =
        |fehler: std::io::Error| format!("{} ist nicht lesbar: {fehler}", pfad.display());
    let mut datei = File::open(pfad).map_err(unlesbar)?;
    let angaben = datei.metadata().map_err(unlesbar)?;
    if !angaben.is_file() {
        return Err(format!("{} ist keine Datei.", pfad.display()));
    }
    if angaben.mode() & 0o077 != 0 {
        return Err(format!(
            "{} hat die Rechte {:o}, verlangt sind 600: Darin steht ein Passwort.",
            pfad.display(),
            angaben.mode() & 0o777
        ));
    }
    let mut text = String::new();
    datei.read_to_string(&mut text).map_err(unlesbar)?;
    Ok(text)
}

/// Leerzeilen und Zeilen mit `#` zählen nicht. Das Passwort gilt buchstäblich
/// ab dem Gleichheitszeichen, auch mit Leerzeichen am Rand.
fn werte<'a>(
    text: &'a str,
    erlaubt: &[&'static str],
) -> Result<HashMap<&'static str, &'a str>, String> {
    let mut werte = HashMap::new();
    for (nummer, zeile) in (1..).zip(text.lines()) {
        if zeile.trim().is_empty() || zeile.trim_start().starts_with('#') {
            continue;
        }
        let (schluessel, wert) = zeile
            .split_once('=')
            .ok_or_else(|| format!("Zeile {nummer}: erwartet ist schluessel=wert."))?;
        let schluessel = erlaubt
            .iter()
            .copied()
            .find(|bekannt| *bekannt == schluessel.trim())
            .ok_or_else(|| {
                format!(
                    "Zeile {nummer}: unbekannter Schlüssel. Es gibt: {}.",
                    erlaubt.join(", ")
                )
            })?;
        if werte.insert(schluessel, wert).is_some() {
            return Err(format!("Zeile {nummer}: „{schluessel}“ steht doppelt da."));
        }
    }
    Ok(werte)
}

fn pflicht(werte: &HashMap<&'static str, &str>, felder: &[&str]) -> Result<(), String> {
    let fehlend: Vec<&str> = felder
        .iter()
        .copied()
        .filter(|feld| werte.get(feld).is_none_or(|wert| wert.trim().is_empty()))
        .collect();
    if fehlend.is_empty() {
        Ok(())
    } else {
        Err(format!("In der Datei fehlt: {}.", fehlend.join(", ")))
    }
}

pub fn konto(text: &str) -> Result<Kontoentwurf, String> {
    let werte = werte(text, &KONTO)?;
    pflicht(&werte, &["adresse", "protokoll", "host", "passwort"])?;
    let wert = |feld: &str| werte.get(feld).map_or("", |wert| wert.trim());
    let wenn_da = |feld: &str| Some(wert(feld).to_owned()).filter(|wert| !wert.is_empty());

    let protokoll = match wert("protokoll") {
        "imap" => Protokoll::Imap,
        "jmap" => Protokoll::Jmap,
        _ => return Err("protokoll muss imap oder jmap sein.".into()),
    };
    let verschluesselung = match wert("verschluesselung") {
        "" | "tls" => Verschluesselung::Tls,
        "starttls" if protokoll == Protokoll::Imap => Verschluesselung::Starttls,
        "starttls" => return Err("starttls gibt es nur mit imap.".into()),
        _ => return Err("verschluesselung muss tls oder starttls sein.".into()),
    };
    let port = match (wert("port"), protokoll, verschluesselung) {
        ("", Protokoll::Jmap, _) => 443,
        ("", _, Verschluesselung::Starttls) => 143,
        ("", ..) => 993,
        (port, ..) => port
            .parse()
            .map_err(|_| "port muss eine Zahl bis 65535 sein.")?,
    };
    let adresse = wert("adresse").to_owned();
    if !adresse.contains('@') {
        return Err("adresse muss eine Mailadresse sein.".into());
    }
    Ok(Kontoentwurf {
        beschriftung: wert("beschriftung").to_owned(),
        absendername: wenn_da("absendername"),
        protokoll,
        verbindung: Verbindungsdaten {
            host: wert("host").to_owned(),
            port,
            benutzer: wenn_da("benutzer").unwrap_or_else(|| adresse.clone()),
            verschluesselung,
            jmap_sitzung: wenn_da("jmap_sitzung").filter(|_| protokoll == Protokoll::Jmap),
            anmeldeart: Anmeldeart::Passwort,
            anbieter: None,
            smtp_host: None,
            smtp_port: None,
        },
        geheimnis: werte
            .get("passwort")
            .copied()
            .unwrap_or_default()
            .to_owned(),
        adresse,
    })
}

/// Adresse und neues Passwort.
pub fn passwort(text: &str) -> Result<(String, String), String> {
    let werte = werte(text, &PASSWORT)?;
    pflicht(&werte, &PASSWORT)?;
    Ok((
        werte["adresse"].trim().to_owned(),
        werte["passwort"].to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    const DATEI: &str = "# Kommentar\nadresse=probe@example.org\nprotokoll = imap \n\n\
                         host=mail.example.org\npasswort= Wm7-streng=geheim \n";

    fn absage<T>(ergebnis: Result<T, String>) -> String {
        let grund = ergebnis.err().expect("hätte scheitern müssen");
        for stueck in ["Wm7", "streng", "geheim"] {
            assert!(!grund.contains(stueck), "Passwort in der Meldung: {grund}");
        }
        grund
    }

    #[test]
    fn die_datei_wird_zum_konto_mit_passwort() {
        let konto = konto(DATEI).unwrap();
        assert_eq!(konto.adresse, "probe@example.org");
        assert_eq!(konto.geheimnis, " Wm7-streng=geheim ");
        assert_eq!(konto.verbindung.benutzer, "probe@example.org");
        assert_eq!(konto.verbindung.port, 993);
        assert_eq!(konto.verbindung.anmeldeart, Anmeldeart::Passwort);
        for (zusatz, port) in [("verschluesselung=starttls", 143), ("port=4993", 4993)] {
            let konto = super::konto(&format!("{DATEI}{zusatz}\n")).unwrap();
            assert_eq!(konto.verbindung.port, port);
        }
    }

    #[test]
    fn keine_meldung_verraet_das_passwort() {
        for zusatz in [
            "Wm7-streng",
            "Wm7-streng=geheim",
            "passwort=Wm7-streng=geheim",
            "verschluesselung=Wm7-streng=geheim",
            "port=Wm7-streng=geheim",
        ] {
            absage(konto(&format!("{DATEI}{zusatz}\n")));
        }
        absage(konto(&DATEI.replace("= imap", "=Wm7-streng=geheim")));
        assert_eq!(
            absage(konto("beschriftung=x\npasswort=  \n")),
            "In der Datei fehlt: adresse, protokoll, host, passwort."
        );
    }

    #[test]
    fn nur_eine_datei_fuer_den_besitzer_wird_gelesen() {
        let ort = tempfile::tempdir().unwrap();
        let pfad = ort.path().join("konto");
        std::fs::write(&pfad, DATEI).unwrap();
        for rechte in [0o644, 0o640, 0o604] {
            std::fs::set_permissions(&pfad, std::fs::Permissions::from_mode(rechte)).unwrap();
            assert!(absage(geschuetzt_lesen(&pfad)).contains(&format!("{rechte:o}")));
        }
        std::fs::set_permissions(&pfad, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(geschuetzt_lesen(&pfad).unwrap(), DATEI);
        absage(geschuetzt_lesen(ort.path()));
    }
}
