//! `rustymail konto-passwort <datei>`: das Passwort eines bestehenden Kontos
//! erneuern, ohne Fenster.
//!
//! Derselbe Weg wie „Neues Passwort“ im Formular: `Kern::konto_bearbeiten`
//! mit einem Geheimnis und sonst unveränderten Angaben. Wie bei
//! [`konto_einrichten`](crate::konto_einrichten) ist die Prüfung der
//! Verbindung Pflicht: Meldet sich das Konto mit dem neuen Passwort nicht an,
//! bleibt das alte stehen. Und auch hier steht das Passwort in keiner Ausgabe.

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use mail_core::{Anmeldeart, Einrichtung, Gesundheit, Kern, Kontoaenderung, Kontoentwurf};

use crate::konto_einrichten::{geschuetzt_lesen, ohne_geheimnis, werte_lesen};
use crate::{Kanalhoerer, Schluesselbund, datenverzeichnis};

pub(crate) const BEFEHL: &str = "konto-passwort";

/// Ohne `Debug`: So kann niemand das Passwort nebenbei ausgeben.
struct Auftrag {
    adresse: String,
    passwort: String,
}

/// Der ganze Unterbefehl. `argumente` ist, was nach seinem Namen kommt.
pub(crate) fn ausfuehren(
    mut argumente: impl Iterator<Item = std::ffi::OsString>,
    laufzeit: &tokio::runtime::Runtime,
) -> ExitCode {
    let (Some(datei), None) = (argumente.next(), argumente.next()) else {
        eprintln!("Aufruf: rustymail {BEFEHL} <datei>");
        return ExitCode::from(2);
    };
    // Erst die Datei: Taugt sie nicht, wird die Datenbank gar nicht geöffnet.
    let ergebnis = geschuetzt_lesen(Path::new(&datei))
        .and_then(|text| auftrag_aus(&text))
        .and_then(|auftrag| {
            let verzeichnis = datenverzeichnis();
            println!("Datenverzeichnis: {verzeichnis}");
            let kern = Kern::neu(
                Einrichtung {
                    datenverzeichnis: verzeichnis,
                },
                Arc::new(Schluesselbund),
                Arc::new(Kanalhoerer(tokio::sync::mpsc::unbounded_channel().0)),
            )
            .map_err(|fehler| fehler.to_string())?;
            laufzeit.block_on(erneuern(&kern, &auftrag))
        });
    match ergebnis {
        Ok(meldung) => {
            println!("{meldung}");
            ExitCode::SUCCESS
        }
        Err(grund) => {
            eprintln!("Fehler: {grund}");
            ExitCode::FAILURE
        }
    }
}

fn auftrag_aus(text: &str) -> Result<Auftrag, String> {
    const SCHLUESSEL: [&str; 2] = ["adresse", "passwort"];
    let werte = werte_lesen(text, &SCHLUESSEL)?;
    let wert = |schluessel: &str| werte.get(schluessel).copied().unwrap_or_default();
    let fehlend: Vec<&str> = SCHLUESSEL
        .into_iter()
        .filter(|schluessel| wert(schluessel).trim().is_empty())
        .collect();
    if !fehlend.is_empty() {
        return Err(format!("In der Datei fehlt: {}.", fehlend.join(", ")));
    }
    Ok(Auftrag {
        adresse: wert("adresse").trim().to_owned(),
        passwort: wert("passwort").to_owned(),
    })
}

/// Prüfen, speichern, melden. Der Fehlertext ist frei vom Passwort.
async fn erneuern(kern: &Kern, auftrag: &Auftrag) -> Result<String, String> {
    setzen(kern, auftrag)
        .await
        .map_err(|grund| ohne_geheimnis(&grund, &auftrag.passwort))
}

async fn setzen(kern: &Kern, auftrag: &Auftrag) -> Result<String, String> {
    let text = |fehler: mail_core::Fehler| fehler.to_string();
    let gesucht = auftrag.adresse.to_lowercase();
    let konten = kern.konten().await.map_err(text)?;
    let mut treffer = konten
        .iter()
        .filter(|konto| konto.adresse.trim().to_lowercase() == gesucht);
    let id = match (treffer.next(), treffer.next()) {
        (Some(konto), None) => konto.id.clone(),
        (None, _) => {
            return Err(format!(
                "Ein Konto {} gibt es hier nicht. Nichts geändert.",
                auftrag.adresse
            ));
        }
        (Some(_), Some(_)) => {
            return Err(format!(
                "{} gibt es hier mehrfach. Nichts geändert.",
                auftrag.adresse
            ));
        }
    };

    let alt = kern.konto_einstellungen(id.clone()).await.map_err(text)?;
    if alt.verbindung.anbieter.is_some() || alt.verbindung.anmeldeart != Anmeldeart::Passwort {
        return Err(format!(
            "{} meldet sich nicht mit einem Passwort an. Nichts geändert.",
            alt.adresse
        ));
    }

    let entwurf = Kontoentwurf {
        beschriftung: alt.beschriftung.clone(),
        adresse: alt.adresse.clone(),
        absendername: alt.absendername.clone(),
        protokoll: alt.protokoll,
        verbindung: alt.verbindung.clone(),
        geheimnis: auftrag.passwort.clone(),
    };
    match kern.entwurf_pruefen(entwurf, None).await.map_err(text)? {
        Gesundheit::Gut => {}
        Gesundheit::Wacklig { grund }
        | Gesundheit::Kaputt { grund }
        | Gesundheit::AnmeldungNoetig { grund } => {
            return Err(format!("{grund} — nichts geändert."));
        }
        Gesundheit::Unbekannt => {
            return Err("Die Verbindung liess sich nicht prüfen — nichts geändert.".to_owned());
        }
    }

    let adresse = alt.adresse.clone();
    let aenderung = Kontoaenderung {
        beschriftung: alt.beschriftung,
        adresse: alt.adresse,
        absendername: alt.absendername,
        protokoll: alt.protokoll,
        verbindung: alt.verbindung,
        geheimnis: Some(auftrag.passwort.clone()),
    };
    kern.konto_bearbeiten(id.clone(), aenderung)
        .await
        .map_err(text)?;
    // Jetzt mit dem, was wirklich im Schlüsselbund steht.
    let gesundheit = kern
        .verbindung_pruefen(id.clone())
        .await
        .map_err(|fehler| format!("Das neue Passwort ist gespeichert, aber: {fehler}"))?;
    if gesundheit != Gesundheit::Gut {
        return Err(format!(
            "Das neue Passwort von {adresse} ist gespeichert, die Verbindung damit ging \
             danach aber nicht."
        ));
    }
    Ok(format!(
        "Verbindung: ok\nPasswort erneuert: {adresse} ({id})\n\
         Ein laufendes RustyMail nimmt es nach dem nächsten Start."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::konto_einrichten::tests::{Taschentresor, Wegwerf, kern};
    use mail_core::{Protokoll, Verbindungsdaten, Verschluesselung};

    /// Kommt sonst nirgends vor: Steht es in einer Meldung, ist es das Leck.
    const GEHEIM: &str = "Qx9-frisch=gesetzt";

    fn absage<T>(ergebnis: Result<T, String>) -> String {
        let grund = ergebnis.err().expect("hätte scheitern müssen");
        for stueck in [GEHEIM, "Qx9", "frisch"] {
            assert!(!grund.contains(stueck), "Passwort in der Meldung: {grund}");
        }
        grund
    }

    fn auftrag(adresse: &str) -> Auftrag {
        auftrag_aus(&format!("adresse={adresse}\npasswort={GEHEIM}\n")).expect("lesbar")
    }

    fn bestand(host: &str, port: u16, benutzer: &str, geheimnis: &str) -> Kontoentwurf {
        Kontoentwurf {
            beschriftung: "Probe".to_owned(),
            adresse: "probe@example.org".to_owned(),
            absendername: Some("Pia Probe".to_owned()),
            protokoll: Protokoll::Imap,
            verbindung: Verbindungsdaten {
                host: host.to_owned(),
                port,
                benutzer: benutzer.to_owned(),
                verschluesselung: Verschluesselung::Tls,
                jmap_sitzung: None,
                anmeldeart: Anmeldeart::Passwort,
                anbieter: None,
                smtp_host: Some("post.example.org".to_owned()),
                smtp_port: Some(465),
            },
            geheimnis: geheimnis.to_owned(),
        }
    }

    #[test]
    fn die_datei_braucht_genau_adresse_und_passwort() {
        let gelesen = auftrag("probe@example.org");
        assert_eq!(gelesen.adresse, "probe@example.org");
        assert_eq!(gelesen.passwort, GEHEIM);

        assert_eq!(
            absage(auftrag_aus("# nichts\n")),
            "In der Datei fehlt: adresse, passwort."
        );
        for text in [
            format!("passwort={GEHEIM}\n"),
            format!("adresse=a@b.de\nhost={GEHEIM}\npasswort=x\n"),
            format!("adresse=a@b.de\n{GEHEIM}\n"),
            format!("adresse=a@b.de\npasswort=x\npasswort={GEHEIM}\n"),
            "adresse=a@b.de\nQx9\n".to_owned(),
        ] {
            absage(auftrag_aus(&text));
        }
    }

    #[test]
    fn scheitert_die_anmeldung_bleibt_das_alte_passwort() {
        let verzeichnis = Wegwerf::neu("passwort-netz");
        let tresor = Arc::new(Taschentresor::default());
        let laufzeit = tokio::runtime::Runtime::new().expect("Laufzeit");
        let kern = kern(&verzeichnis, tresor.clone());
        laufzeit
            .block_on(kern.konto_anlegen(bestand("127.0.0.1", 1, "probe", "das alte")))
            .expect("anlegen");
        let vorher = tresor.0.lock().expect("sperre").clone();

        let grund = absage(laufzeit.block_on(erneuern(&kern, &auftrag("Probe@Example.org"))));
        assert!(grund.contains("nichts geändert"), "{grund}");
        assert_eq!(*tresor.0.lock().expect("sperre"), vorher);
    }

    #[test]
    fn ohne_eindeutiges_passwortkonto_aendert_sich_nichts() {
        let verzeichnis = Wegwerf::neu("passwort-wahl");
        let tresor = Arc::new(Taschentresor::default());
        let laufzeit = tokio::runtime::Runtime::new().expect("Laufzeit");
        let kern = kern(&verzeichnis, tresor.clone());

        let grund = absage(laufzeit.block_on(erneuern(&kern, &auftrag("probe@example.org"))));
        assert!(grund.contains("gibt es hier nicht"), "{grund}");
        assert!(laufzeit.block_on(kern.konten()).expect("Konten").is_empty());

        let mut token = bestand("127.0.0.1", 1, "probe", "ein Token");
        token.verbindung.anmeldeart = Anmeldeart::XOauth2;
        laufzeit.block_on(kern.konto_anlegen(token)).expect("eins");
        let vorher = tresor.0.lock().expect("sperre").clone();
        let grund = absage(laufzeit.block_on(erneuern(&kern, &auftrag("probe@example.org"))));
        assert!(grund.contains("nicht mit einem Passwort"), "{grund}");

        laufzeit
            .block_on(kern.konto_anlegen(bestand("127.0.0.1", 1, "probe", "das alte")))
            .expect("zwei");
        let grund = absage(laufzeit.block_on(erneuern(&kern, &auftrag("probe@example.org"))));
        assert!(grund.contains("mehrfach"), "{grund}");
        assert!(vorher.iter().all(|(kennung, geheimnis)| {
            tresor.0.lock().expect("sperre").get(kennung) == Some(geheimnis)
        }));
    }

    /// Der ganze Weg gegen einen eigenen GreenMail mit dem Benutzer
    /// `erneuert`, dessen Passwort [`GEHEIM`] ist. Die Ports
    /// stehen in `RUSTYMAIL_GREENMAIL_IMAPS` und `RUSTYMAIL_GREENMAIL_SMTPS`:
    /// Die Prüfung meldet sich auch beim Postausgang an.
    #[cfg(feature = "test-support")]
    #[test]
    #[ignore = "braucht einen GreenMail mit dem Benutzer erneuert"]
    fn das_neue_passwort_loest_das_alte_ab_und_sonst_nichts() {
        let port =
            |name: &str| -> u16 { std::env::var(name).expect("Port").parse().expect("Zahl") };
        let verzeichnis = Wegwerf::neu("passwort-echt");
        let tresor = Arc::new(Taschentresor::default());
        let laufzeit = tokio::runtime::Runtime::new().expect("Laufzeit");
        let kern = kern(&verzeichnis, tresor.clone());
        let mut entwurf = bestand(
            "localhost",
            port("RUSTYMAIL_GREENMAIL_IMAPS"),
            "erneuert",
            "das alte",
        );
        entwurf.verbindung.smtp_host = Some("localhost".to_owned());
        entwurf.verbindung.smtp_port = Some(port("RUSTYMAIL_GREENMAIL_SMTPS"));
        let id = laufzeit
            .block_on(kern.konto_anlegen(entwurf))
            .expect("anlegen");
        let einstellungen = || {
            let alle = laufzeit
                .block_on(kern.konto_einstellungen(id.clone()))
                .expect("Einstellungen");
            format!("{alle:?}")
        };
        let vorher = einstellungen();
        assert_ne!(
            laufzeit
                .block_on(kern.verbindung_pruefen(id.clone()))
                .expect("prüfbar"),
            Gesundheit::Gut,
            "das alte Passwort darf hier nicht gelten"
        );

        let mut falsch = auftrag("probe@example.org");
        falsch.passwort = format!("{GEHEIM}-daneben");
        let grund = absage(laufzeit.block_on(erneuern(&kern, &falsch)));
        assert!(grund.contains("nichts geändert"), "{grund}");
        let werte = |tresor: &Taschentresor| -> Vec<String> {
            tresor.0.lock().expect("sperre").values().cloned().collect()
        };
        assert_eq!(werte(&tresor), ["das alte"]);

        let meldung = laufzeit
            .block_on(erneuern(&kern, &auftrag("probe@example.org")))
            .expect("erneuert");
        assert!(meldung.contains("Passwort erneuert"), "{meldung}");
        assert!(!meldung.contains("Qx9"), "Passwort in der Meldung");
        assert_eq!(werte(&tresor), [GEHEIM]);
        assert_eq!(einstellungen(), vorher);
    }
}
