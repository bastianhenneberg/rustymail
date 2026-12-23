//! `rustymail konto-einrichten <datei>`: ein Konto ohne Fenster anlegen.
//!
//! Dasselbe Ergebnis wie „+ Konto hinzufügen“, auf demselben Weg: Die Datei
//! füllt das [`Formular`], und danach laufen dieselben Aufrufe im Kern wie
//! beim Knopf „Speichern“ (`Postfach::einstellungen_speichern`). Gebraucht
//! werden nur das Datenverzeichnis und der Tresor des Systems, kein Display.
//!
//! Anders als im Formular ist die Prüfung der Verbindung hier Pflicht: Hier
//! sitzt niemand, der ein falsch geschriebenes Passwort gleich verbessert.
//! Scheitert sie, entsteht nichts.
//!
//! **Das Passwort steht nie in einer Ausgabe.** Meldungen über die Datei
//! nennen deshalb Zeilennummern, nie den Inhalt einer Zeile, und was sonst
//! hinausgeht (auch Antworten des Servers), läuft durch [`ohne_geheimnis`].

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use mail_core::{AuthMethod, Core, CoreConfig, Health, MailProtocol, SignatureKind, TlsMode};

use crate::{Formular, Kanalhoerer, Schluesselbund, datenverzeichnis};

pub(crate) const BEFEHL: &str = "konto-einrichten";

const SCHLUESSEL: [&str; 12] = [
    "adresse",
    "beschriftung",
    "absendername",
    "protokoll",
    "host",
    "port",
    "benutzer",
    "verschluesselung",
    "jmap_sitzung",
    "smtp_host",
    "smtp_port",
    "passwort",
];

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
    let ergebnis = formular_lesen(Path::new(&datei)).and_then(|formular| {
        let verzeichnis = datenverzeichnis();
        println!("Datenverzeichnis: {verzeichnis}");
        let kern = Core::new(
            CoreConfig {
                data_dir: verzeichnis,
            },
            Arc::new(Schluesselbund),
            Arc::new(Kanalhoerer(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .map_err(|fehler| fehler.to_string())?;
        laufzeit.block_on(einrichten(&kern, &formular))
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

fn formular_lesen(pfad: &Path) -> Result<Formular, String> {
    formular_aus(&geschuetzt_lesen(pfad)?)
}

/// Liest die Datei, wenn nur ihr Besitzer sie lesen kann. Geprüft wird die
/// geöffnete Datei, nicht der Pfad: Dazwischen könnte sie jemand tauschen.
pub(crate) fn geschuetzt_lesen(pfad: &Path) -> Result<String, String> {
    let mut datei = File::open(pfad)
        .map_err(|fehler| format!("{} ist nicht lesbar: {fehler}", pfad.display()))?;
    rechte_pruefen(&datei, pfad)?;
    let mut text = String::new();
    datei
        .read_to_string(&mut text)
        .map_err(|fehler| format!("{} ist nicht lesbar: {fehler}", pfad.display()))?;
    Ok(text)
}

#[cfg(unix)]
fn rechte_pruefen(datei: &File, pfad: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let angaben = datei
        .metadata()
        .map_err(|fehler| format!("{} ist nicht prüfbar: {fehler}", pfad.display()))?;
    if !angaben.is_file() {
        return Err(format!("{} ist keine Datei.", pfad.display()));
    }
    let rechte = angaben.permissions().mode() & 0o7777;
    if rechte != 0o600 {
        return Err(format!(
            "{} hat die Rechte {rechte:o}, verlangt sind 600 — darin steht ein Passwort.",
            pfad.display()
        ));
    }
    Ok(())
}

/// Ohne Unix-Rechte lässt sich nicht prüfen, wer mitliest — dann lieber gar
/// nicht als ungeprüft.
#[cfg(not(unix))]
fn rechte_pruefen(_datei: &File, _pfad: &Path) -> Result<(), String> {
    Err("Den Befehl gibt es nur unter Linux und macOS.".to_owned())
}

/// `schluessel=wert` je Zeile; Leerzeilen und Zeilen mit `#` zählen nicht.
/// Das Passwort gilt buchstäblich ab dem Gleichheitszeichen, auch mit
/// Leerzeichen am Rand. Meldungen nennen nie den Inhalt einer Zeile.
pub(crate) fn werte_lesen<'a>(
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

fn formular_aus(text: &str) -> Result<Formular, String> {
    let werte = werte_lesen(text, &SCHLUESSEL)?;
    let wert = |schluessel: &str| werte.get(schluessel).copied().unwrap_or_default();
    let fehlend: Vec<&str> = ["adresse", "protokoll", "host", "passwort"]
        .into_iter()
        .filter(|schluessel| wert(schluessel).trim().is_empty())
        .collect();
    if !fehlend.is_empty() {
        return Err(format!("In der Datei fehlt: {}.", fehlend.join(", ")));
    }

    let protokoll = match wert("protokoll").trim() {
        "imap" => MailProtocol::Imap,
        "jmap" => MailProtocol::Jmap,
        _ => return Err("protokoll muss imap oder jmap sein.".to_owned()),
    };
    let verschluesselung = match wert("verschluesselung").trim() {
        "" | "tls" => TlsMode::Tls,
        "starttls" => TlsMode::Starttls,
        _ => return Err("verschluesselung muss tls oder starttls sein.".to_owned()),
    };
    // Wie im Formular: Wer STARTTLS wählt, bekommt 143 vorgelegt.
    let port = match (wert("port").trim(), protokoll, verschluesselung) {
        ("", MailProtocol::Imap, TlsMode::Starttls) => "143",
        (port, ..) => port,
    };

    Ok(Formular {
        protokoll,
        verschluesselung,
        beschriftung: wert("beschriftung").to_owned(),
        absendername: wert("absendername").to_owned(),
        adresse: wert("adresse").to_owned(),
        host: wert("host").to_owned(),
        port: port.to_owned(),
        benutzer: wert("benutzer").to_owned(),
        passwort: wert("passwort").to_owned(),
        smtp_host: wert("smtp_host").to_owned(),
        smtp_port: wert("smtp_port").to_owned(),
        jmap_sitzung: wert("jmap_sitzung").to_owned(),
    })
}

/// Prüfen, anlegen, melden. Der Fehlertext ist frei vom Passwort.
async fn einrichten(kern: &Core, formular: &Formular) -> Result<String, String> {
    anlegen(kern, formular)
        .await
        .map_err(|grund| ohne_geheimnis(&grund, &formular.passwort))
}

async fn anlegen(kern: &Core, formular: &Formular) -> Result<String, String> {
    let text = |fehler: mail_core::CoreError| fehler.to_string();
    let entwurf = formular.zu_entwurf(AuthMethod::Password)?;
    let adresse = entwurf.address.clone();

    let gesucht = adresse.to_lowercase();
    if kern
        .accounts()
        .await
        .map_err(text)?
        .iter()
        .any(|konto| konto.address.trim().to_lowercase() == gesucht)
    {
        return Err(format!(
            "Das Konto {adresse} gibt es schon. Nichts geändert."
        ));
    }

    match kern
        .check_draft(entwurf.clone(), None)
        .await
        .map_err(text)?
    {
        Health::Good => {}
        Health::Degraded { reason: grund }
        | Health::Broken { reason: grund }
        | Health::LoginRequired { reason: grund } => {
            return Err(format!("{grund} — nichts angelegt."));
        }
        Health::Unknown => {
            return Err("Die Verbindung liess sich nicht prüfen — nichts angelegt.".to_owned());
        }
    }

    let id = kern.create_account(entwurf).await.map_err(text)?;
    // Ab hier gibt es das Konto. Was noch folgt, sind die Vorgaben, die das
    // Formular für ein neues Konto mitspeichert.
    let gesundheit = vorgaben_setzen(kern, &id).await.map_err(|fehler| {
        format!("Konto {adresse} ist angelegt ({id}), aber unvollständig: {fehler}")
    })?;
    if gesundheit != Health::Good {
        return Err(format!(
            "Konto {adresse} ist angelegt ({id}), die Verbindung mit dem gespeicherten \
             Passwort ging danach aber nicht."
        ));
    }
    Ok(format!(
        "Verbindung: ok\nKonto angelegt: {adresse} ({id})\n\
         Ein laufendes RustyMail zeigt es nach dem nächsten Start."
    ))
}

async fn vorgaben_setzen(kern: &Core, id: &str) -> mail_core::Result<Health> {
    kern.set_signature(id.to_owned(), None).await?;
    kern.set_signature_kind(id.to_owned(), SignatureKind::Text)
        .await?;
    kern.set_compose_format(id.to_owned(), true).await?;
    kern.check_connection(id.to_owned()).await
}

/// Der Riegel hinter allem anderen: Ein Server darf in seiner Absage
/// wiederholen, was man ihm geschickt hat.
pub(crate) fn ohne_geheimnis(text: &str, geheimnis: &str) -> String {
    if geheimnis.is_empty() {
        return text.to_owned();
    }
    text.replace(geheimnis, "•••")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use mail_core::Keyring;
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// Kommt sonst nirgends vor: Steht es in einer Meldung, ist es das Leck.
    const GEHEIM: &str = "Wm7-streng=geheim";

    const DATEI: &str = "\
        # Kommentar\n\
        adresse=probe@example.org\n\
        beschriftung = Probe \n\
        \n\
        protokoll=jmap\n\
        host=127.0.0.1\n\
        port=1\n\
        passwort=Wm7-streng=geheim\n";

    /// Ein eigenes Verzeichnis, das mit dem Test wieder geht.
    pub(crate) struct Wegwerf(pub(crate) PathBuf);

    impl Wegwerf {
        pub(crate) fn neu(name: &str) -> Self {
            let pfad =
                std::env::temp_dir().join(format!("rustymail-konto-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&pfad).expect("verzeichnis");
            Self(pfad)
        }
    }

    impl Drop for Wegwerf {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[derive(Default)]
    pub(crate) struct Taschentresor(pub(crate) Mutex<HashMap<String, String>>);

    impl Keyring for Taschentresor {
        fn read(&self, kennung: String) -> mail_core::Result<Option<String>> {
            Ok(self.0.lock().expect("sperre").get(&kennung).cloned())
        }

        fn write(&self, kennung: String, geheimnis: String) -> mail_core::Result<()> {
            self.0.lock().expect("sperre").insert(kennung, geheimnis);
            Ok(())
        }

        fn delete(&self, kennung: String) -> mail_core::Result<()> {
            self.0.lock().expect("sperre").remove(&kennung);
            Ok(())
        }
    }

    pub(crate) fn kern(verzeichnis: &Wegwerf, tresor: Arc<Taschentresor>) -> Arc<Core> {
        Core::new(
            CoreConfig {
                data_dir: verzeichnis.0.display().to_string(),
            },
            tresor,
            Arc::new(Kanalhoerer(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("Kern")
    }

    /// Die Meldung eines Fehlschlags — nachdem geprüft ist, dass sie nichts
    /// verrät. Auch kein Stück: „geheim“ allein wäre schon zu viel.
    fn absage<T>(ergebnis: Result<T, String>) -> String {
        let grund = ergebnis.err().expect("hätte scheitern müssen");
        for stueck in [GEHEIM, "Wm7", "streng", "geheim"] {
            assert!(!grund.contains(stueck), "Passwort in der Meldung: {grund}");
        }
        grund
    }

    #[cfg(unix)]
    #[test]
    fn nur_eine_datei_mit_600_wird_gelesen() {
        use std::os::unix::fs::PermissionsExt;

        let verzeichnis = Wegwerf::neu("rechte");
        let pfad = verzeichnis.0.join("konto");
        std::fs::write(&pfad, DATEI).expect("schreiben");
        for rechte in [0o644, 0o640, 0o604, 0o700, 0o400] {
            std::fs::set_permissions(&pfad, std::fs::Permissions::from_mode(rechte))
                .expect("rechte");
            let grund = absage(formular_lesen(&pfad));
            assert!(
                grund.contains(&format!("die Rechte {rechte:o}")),
                "{rechte:o}: {grund}"
            );
        }
        std::fs::set_permissions(&pfad, std::fs::Permissions::from_mode(0o600)).expect("rechte");
        assert_eq!(formular_lesen(&pfad).expect("lesbar").passwort, GEHEIM);

        absage(formular_lesen(&verzeichnis.0));
        absage(formular_lesen(&verzeichnis.0.join("gibt-es-nicht")));
    }

    #[test]
    fn die_datei_fuellt_das_formular() {
        let entwurf = formular_aus(DATEI)
            .expect("lesbar")
            .zu_entwurf(AuthMethod::Password)
            .expect("Entwurf");
        assert_eq!(entwurf.address, "probe@example.org");
        assert_eq!(entwurf.label, "Probe");
        assert_eq!(entwurf.protocol, MailProtocol::Jmap);
        assert_eq!(entwurf.connection.username, "probe@example.org");
        assert_eq!(entwurf.connection.port, 1);
        assert_eq!(entwurf.secret, GEHEIM);
    }

    #[test]
    fn ohne_port_gilt_der_uebliche_der_verschluesselung() {
        for (verschluesselung, port) in [("", 993), ("tls", 993), ("starttls", 143)] {
            let text = format!(
                "adresse=a@b.de\nprotokoll=imap\nhost=b.de\nverschluesselung={verschluesselung}\npasswort=x\n"
            );
            let entwurf = formular_aus(&text)
                .expect("lesbar")
                .zu_entwurf(AuthMethod::Password)
                .expect("Entwurf");
            assert_eq!(entwurf.connection.port, port, "{verschluesselung}");
        }
    }

    #[test]
    fn fehlende_felder_werden_alle_genannt() {
        assert_eq!(
            absage(formular_aus("beschriftung=x\npasswort=  \n")),
            "In der Datei fehlt: adresse, protokoll, host, passwort."
        );
        for feld in ["adresse", "protokoll", "host", "passwort"] {
            let ohne: String = DATEI
                .lines()
                .filter(|zeile| !zeile.starts_with(feld))
                .map(|zeile| format!("{zeile}\n"))
                .collect();
            assert_eq!(
                absage(formular_aus(&ohne)),
                format!("In der Datei fehlt: {feld}.")
            );
        }
    }

    /// Verrutscht das Passwort in eine falsche Zeile, darf die Meldung
    /// darüber es nicht zeigen.
    #[test]
    fn eine_kaputte_datei_verraet_das_passwort_nicht() {
        for zusatz in [
            "Wm7-streng",
            "Wm7-streng=geheim",
            "passwort=Wm7-streng=geheim",
            "verschluesselung=Wm7-streng=geheim",
        ] {
            absage(formular_aus(&format!("{DATEI}{zusatz}\n")));
        }
        absage(formular_aus(&DATEI.replace("=jmap", "=Wm7-streng=geheim")));
    }

    #[test]
    fn scheitert_die_verbindung_entsteht_nichts() {
        let verzeichnis = Wegwerf::neu("netz");
        let tresor = Arc::new(Taschentresor::default());
        let laufzeit = tokio::runtime::Runtime::new().expect("Laufzeit");
        let kern = kern(&verzeichnis, tresor.clone());

        let formular = formular_aus(DATEI).expect("lesbar");
        let grund = absage(laufzeit.block_on(einrichten(&kern, &formular)));
        assert!(grund.contains("nichts angelegt"), "{grund}");

        // Der Port trägt das Passwort: `zu_entwurf` nennt den Wert.
        let verrutscht =
            formular_aus(&DATEI.replace("port=1", &format!("port={GEHEIM}"))).expect("lesbar");
        let grund = absage(laufzeit.block_on(einrichten(&kern, &verrutscht)));
        assert!(grund.contains("kein Port"), "{grund}");

        assert!(
            laufzeit
                .block_on(kern.accounts())
                .expect("Konten")
                .is_empty()
        );
        assert!(tresor.0.lock().expect("sperre").is_empty());
    }

    #[test]
    fn ein_vorhandenes_konto_bleibt_wie_es_ist() {
        let verzeichnis = Wegwerf::neu("doppelt");
        let tresor = Arc::new(Taschentresor::default());
        let laufzeit = tokio::runtime::Runtime::new().expect("Laufzeit");
        let kern = kern(&verzeichnis, tresor.clone());

        let mut formular = formular_aus(DATEI).expect("lesbar");
        formular.adresse = "Probe@Example.org".to_owned();
        formular.passwort = "das alte".to_owned();
        let entwurf = formular.zu_entwurf(AuthMethod::Password).expect("Entwurf");
        laufzeit
            .block_on(kern.create_account(entwurf))
            .expect("anlegen");
        let vorher = tresor.0.lock().expect("sperre").clone();

        let neu = formular_aus(DATEI).expect("lesbar");
        let grund = absage(laufzeit.block_on(einrichten(&kern, &neu)));
        assert!(grund.contains("gibt es schon"), "{grund}");
        assert_eq!(*tresor.0.lock().expect("sperre"), vorher);
        assert_eq!(laufzeit.block_on(kern.accounts()).expect("Konten").len(), 1);
    }
}
