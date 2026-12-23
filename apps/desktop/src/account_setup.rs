//! `rustymail account-set_up <file>`: ein Konto ohne Fenster anlegen.
//!
//! Dasselbe Ergebnis wie „+ Konto hinzufügen“, auf demselben Weg: Die Datei
//! füllt das [`Form`], und danach laufen dieselben Aufrufe im Kern wie
//! beim Knopf „Speichern“ (`Mailbox::save_settings`). Gebraucht
//! werden nur das Datenverzeichnis und der Tresor des Systems, kein Display.
//!
//! Anders als im Formular ist die Prüfung der Verbindung hier Pflicht: Hier
//! sitzt niemand, der ein falsch geschriebenes Passwort gleich verbessert.
//! Scheitert sie, entsteht nichts.
//!
//! **Das Passwort steht nie in einer Ausgabe.** Meldungen über die Datei
//! nennen deshalb Zeilennummern, nie den Inhalt einer Zeile, und was sonst
//! hinausgeht (auch Antworten des Servers), läuft durch [`without_secret`].

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use mail_core::{AuthMethod, Core, CoreConfig, Health, MailProtocol, SignatureKind, TlsMode};

use crate::{ChannelListener, Form, SystemKeyring, data_dir};

pub(crate) const COMMAND: &str = "konto-einrichten";

const KEYS: [&str; 12] = [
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

/// Der ganze Unterbefehl. `args` ist, was nach seinem Namen kommt.
pub(crate) fn run(
    mut args: impl Iterator<Item = std::ffi::OsString>,
    runtime: &tokio::runtime::Runtime,
) -> ExitCode {
    let (Some(file), None) = (args.next(), args.next()) else {
        eprintln!("Aufruf: rustymail {COMMAND} <datei>");
        return ExitCode::from(2);
    };
    // Erst die Datei: Taugt sie nicht, wird die Datenbank gar nicht geöffnet.
    let result = read_form(Path::new(&file)).and_then(|form| {
        let dir = data_dir();
        println!("Datenverzeichnis: {dir}");
        let core = Core::new(
            CoreConfig { data_dir: dir },
            Arc::new(SystemKeyring),
            Arc::new(ChannelListener(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .map_err(|error| error.to_string())?;
        runtime.block_on(set_up(&core, &form))
    });
    match result {
        Ok(notice) => {
            println!("{notice}");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("Fehler: {reason}");
            ExitCode::FAILURE
        }
    }
}

fn read_form(path: &Path) -> Result<Form, String> {
    form_from(&read_protected(path)?)
}

/// Liest die Datei, wenn nur ihr Besitzer sie lesen kann. Geprüft wird die
/// geöffnete Datei, nicht der Pfad: Dazwischen könnte sie jemand tauschen.
pub(crate) fn read_protected(path: &Path) -> Result<String, String> {
    let mut file = File::open(path)
        .map_err(|error| format!("{} ist nicht lesbar: {error}", path.display()))?;
    check_permissions(&file, path)?;
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|error| format!("{} ist nicht lesbar: {error}", path.display()))?;
    Ok(text)
}

#[cfg(unix)]
fn check_permissions(file: &File, path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let details = file
        .metadata()
        .map_err(|error| format!("{} ist nicht prüfbar: {error}", path.display()))?;
    if !details.is_file() {
        return Err(format!("{} ist keine Datei.", path.display()));
    }
    let permissions = details.permissions().mode() & 0o7777;
    if permissions != 0o600 {
        return Err(format!(
            "{} hat die Rechte {permissions:o}, verlangt sind 600 — darin steht ein Passwort.",
            path.display()
        ));
    }
    Ok(())
}

/// Ohne Unix-Rechte lässt sich nicht prüfen, wer mitliest — dann lieber gar
/// nicht als ungeprüft.
#[cfg(not(unix))]
fn check_permissions(_file: &File, _path: &Path) -> Result<(), String> {
    Err("Den Befehl gibt es nur unter Linux und macOS.".to_owned())
}

/// `key=value` je Zeile; Leerzeilen und Zeilen mit `#` zählen nicht.
/// Das Passwort gilt buchstäblich ab dem Gleichheitszeichen, auch mit
/// Leerzeichen am Rand. Meldungen nennen nie den Inhalt einer Zeile.
pub(crate) fn read_values<'a>(
    text: &'a str,
    allowed: &[&'static str],
) -> Result<HashMap<&'static str, &'a str>, String> {
    let mut values = HashMap::new();
    for (index, line) in (1..).zip(text.lines()) {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("Zeile {index}: erwartet ist schluessel=wert."))?;
        let key = allowed
            .iter()
            .copied()
            .find(|known| *known == key.trim())
            .ok_or_else(|| {
                format!(
                    "Zeile {index}: unbekannter Schlüssel. Es gibt: {}.",
                    allowed.join(", ")
                )
            })?;
        if values.insert(key, value).is_some() {
            return Err(format!("Zeile {index}: „{key}“ steht doppelt da."));
        }
    }
    Ok(values)
}

fn form_from(text: &str) -> Result<Form, String> {
    let values = read_values(text, &KEYS)?;
    let value = |key: &str| values.get(key).copied().unwrap_or_default();
    let missing: Vec<&str> = ["adresse", "protokoll", "host", "passwort"]
        .into_iter()
        .filter(|key| value(key).trim().is_empty())
        .collect();
    if !missing.is_empty() {
        return Err(format!("In der Datei fehlt: {}.", missing.join(", ")));
    }

    let protocol = match value("protokoll").trim() {
        "imap" => MailProtocol::Imap,
        "jmap" => MailProtocol::Jmap,
        _ => return Err("protokoll muss imap oder jmap sein.".to_owned()),
    };
    let tls_mode = match value("verschluesselung").trim() {
        "" | "tls" => TlsMode::Tls,
        "starttls" => TlsMode::Starttls,
        _ => return Err("verschluesselung muss tls oder starttls sein.".to_owned()),
    };
    // Wie im Formular: Wer STARTTLS wählt, bekommt 143 vorgelegt.
    let port = match (value("port").trim(), protocol, tls_mode) {
        ("", MailProtocol::Imap, TlsMode::Starttls) => "143",
        (port, ..) => port,
    };

    Ok(Form {
        protocol,
        tls_mode,
        label: value("beschriftung").to_owned(),
        sender_name: value("absendername").to_owned(),
        address: value("adresse").to_owned(),
        host: value("host").to_owned(),
        port: port.to_owned(),
        username: value("benutzer").to_owned(),
        password: value("passwort").to_owned(),
        smtp_host: value("smtp_host").to_owned(),
        smtp_port: value("smtp_port").to_owned(),
        jmap_session: value("jmap_sitzung").to_owned(),
    })
}

/// Prüfen, anlegen, melden. Der Fehlertext ist frei vom Passwort.
async fn set_up(core: &Core, form: &Form) -> Result<String, String> {
    create(core, form)
        .await
        .map_err(|reason| without_secret(&reason, &form.password))
}

async fn create(core: &Core, form: &Form) -> Result<String, String> {
    let text = |error: mail_core::CoreError| error.to_string();
    let draft = form.to_draft(AuthMethod::Password)?;
    let address = draft.address.clone();

    let searched = address.to_lowercase();
    if core
        .accounts()
        .await
        .map_err(text)?
        .iter()
        .any(|account| account.address.trim().to_lowercase() == searched)
    {
        return Err(format!(
            "Das Konto {address} gibt es schon. Nichts geändert."
        ));
    }

    match core.check_draft(draft.clone(), None).await.map_err(text)? {
        Health::Good => {}
        Health::Degraded { reason }
        | Health::Broken { reason }
        | Health::LoginRequired { reason } => {
            return Err(format!("{reason} — nichts angelegt."));
        }
        Health::Unknown => {
            return Err("Die Verbindung liess sich nicht prüfen — nichts angelegt.".to_owned());
        }
    }

    let id = core.create_account(draft).await.map_err(text)?;
    // Ab hier gibt es das Konto. Was noch folgt, sind die Vorgaben, die das
    // Formular für ein neues Konto mitspeichert.
    let health = set_defaults(core, &id).await.map_err(|error| {
        format!("Konto {address} ist angelegt ({id}), aber unvollständig: {error}")
    })?;
    if health != Health::Good {
        return Err(format!(
            "Konto {address} ist angelegt ({id}), die Verbindung mit dem gespeicherten \
             Passwort ging danach aber nicht."
        ));
    }
    Ok(format!(
        "Verbindung: ok\nKonto angelegt: {address} ({id})\n\
         Ein laufendes RustyMail zeigt es nach dem nächsten Start."
    ))
}

async fn set_defaults(core: &Core, id: &str) -> mail_core::Result<Health> {
    core.set_signature(id.to_owned(), None).await?;
    core.set_signature_kind(id.to_owned(), SignatureKind::Text)
        .await?;
    core.set_compose_format(id.to_owned(), true).await?;
    core.check_connection(id.to_owned()).await
}

/// Der Riegel hinter allem anderen: Ein Server darf in seiner Absage
/// wiederholen, was man ihm geschickt hat.
pub(crate) fn without_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_owned();
    }
    text.replace(secret, "•••")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use mail_core::Keyring;
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// Kommt sonst nirgends vor: Steht es in einer Meldung, ist es das Leck.
    const SECRET: &str = "Wm7-streng=geheim";

    const FILE: &str = "\
        # Kommentar\n\
        adresse=probe@example.org\n\
        beschriftung = Probe \n\
        \n\
        protokoll=jmap\n\
        host=127.0.0.1\n\
        port=1\n\
        passwort=Wm7-streng=geheim\n";

    /// Ein eigenes Verzeichnis, das mit dem Test wieder geht.
    pub(crate) struct Disposable(pub(crate) PathBuf);

    impl Disposable {
        pub(crate) fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("rustymail-konto-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&path).expect("verzeichnis");
            Self(path)
        }
    }

    impl Drop for Disposable {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[derive(Default)]
    pub(crate) struct PocketKeyring(pub(crate) Mutex<HashMap<String, String>>);

    impl Keyring for PocketKeyring {
        fn read(&self, id: String) -> mail_core::Result<Option<String>> {
            Ok(self.0.lock().expect("sperre").get(&id).cloned())
        }

        fn write(&self, id: String, secret: String) -> mail_core::Result<()> {
            self.0.lock().expect("sperre").insert(id, secret);
            Ok(())
        }

        fn delete(&self, id: String) -> mail_core::Result<()> {
            self.0.lock().expect("sperre").remove(&id);
            Ok(())
        }
    }

    pub(crate) fn core(dir: &Disposable, keyring_store: Arc<PocketKeyring>) -> Arc<Core> {
        Core::new(
            CoreConfig {
                data_dir: dir.0.display().to_string(),
            },
            keyring_store,
            Arc::new(ChannelListener(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("Kern")
    }

    /// Die Meldung eines Fehlschlags — nachdem geprüft ist, dass sie nichts
    /// verrät. Auch kein Stück: „geheim“ allein wäre schon zu viel.
    fn refusal<T>(result: Result<T, String>) -> String {
        let reason = result.err().expect("hätte scheitern müssen");
        for piece in [SECRET, "Wm7", "streng", "geheim"] {
            assert!(!reason.contains(piece), "Passwort in der Meldung: {reason}");
        }
        reason
    }

    #[cfg(unix)]
    #[test]
    fn only_a_file_with_600_is_read() {
        use std::os::unix::fs::PermissionsExt;

        let dir = Disposable::new("rechte");
        let path = dir.0.join("konto");
        std::fs::write(&path, FILE).expect("schreiben");
        for permissions in [0o644, 0o640, 0o604, 0o700, 0o400] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(permissions))
                .expect("rechte");
            let reason = refusal(read_form(&path));
            assert!(
                reason.contains(&format!("die Rechte {permissions:o}")),
                "{permissions:o}: {reason}"
            );
        }
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("rechte");
        assert_eq!(read_form(&path).expect("lesbar").password, SECRET);

        refusal(read_form(&dir.0));
        refusal(read_form(&dir.0.join("gibt-es-nicht")));
    }

    #[test]
    fn the_file_fills_the_form() {
        let draft = form_from(FILE)
            .expect("lesbar")
            .to_draft(AuthMethod::Password)
            .expect("Entwurf");
        assert_eq!(draft.address, "probe@example.org");
        assert_eq!(draft.label, "Probe");
        assert_eq!(draft.protocol, MailProtocol::Jmap);
        assert_eq!(draft.connection.username, "probe@example.org");
        assert_eq!(draft.connection.port, 1);
        assert_eq!(draft.secret, SECRET);
    }

    #[test]
    fn without_port_the_usual_one_for_the_encryption_applies() {
        for (tls_mode, port) in [("", 993), ("tls", 993), ("starttls", 143)] {
            let text = format!(
                "adresse=a@b.de\nprotokoll=imap\nhost=b.de\nverschluesselung={tls_mode}\npasswort=x\n"
            );
            let draft = form_from(&text)
                .expect("lesbar")
                .to_draft(AuthMethod::Password)
                .expect("Entwurf");
            assert_eq!(draft.connection.port, port, "{tls_mode}");
        }
    }

    #[test]
    fn missing_fields_are_all_named() {
        assert_eq!(
            refusal(form_from("beschriftung=x\npasswort=  \n")),
            "In der Datei fehlt: adresse, protokoll, host, passwort."
        );
        for field in ["adresse", "protokoll", "host", "passwort"] {
            let without: String = FILE
                .lines()
                .filter(|line| !line.starts_with(field))
                .map(|line| format!("{line}\n"))
                .collect();
            assert_eq!(
                refusal(form_from(&without)),
                format!("In der Datei fehlt: {field}.")
            );
        }
    }

    /// Verrutscht das Passwort in eine falsche Zeile, darf die Meldung
    /// darüber es nicht zeigen.
    #[test]
    fn a_broken_file_does_not_reveal_the_password() {
        for extra in [
            "Wm7-streng",
            "Wm7-streng=geheim",
            "passwort=Wm7-streng=geheim",
            "verschluesselung=Wm7-streng=geheim",
        ] {
            refusal(form_from(&format!("{FILE}{extra}\n")));
        }
        refusal(form_from(&FILE.replace("=jmap", "=Wm7-streng=geheim")));
    }

    #[test]
    fn if_the_connection_fails_nothing_is_created() {
        let dir = Disposable::new("netz");
        let keyring_store = Arc::new(PocketKeyring::default());
        let runtime = tokio::runtime::Runtime::new().expect("Laufzeit");
        let core = core(&dir, keyring_store.clone());

        let form = form_from(FILE).expect("lesbar");
        let reason = refusal(runtime.block_on(set_up(&core, &form)));
        assert!(reason.contains("nichts angelegt"), "{reason}");

        // Der Port trägt das Passwort: `to_draft` nennt den Wert.
        let shifted =
            form_from(&FILE.replace("port=1", &format!("port={SECRET}"))).expect("lesbar");
        let reason = refusal(runtime.block_on(set_up(&core, &shifted)));
        assert!(reason.contains("kein Port"), "{reason}");

        assert!(
            runtime
                .block_on(core.accounts())
                .expect("Konten")
                .is_empty()
        );
        assert!(keyring_store.0.lock().expect("sperre").is_empty());
    }

    #[test]
    fn an_existing_account_stays_as_it_is() {
        let dir = Disposable::new("doppelt");
        let keyring_store = Arc::new(PocketKeyring::default());
        let runtime = tokio::runtime::Runtime::new().expect("Laufzeit");
        let core = core(&dir, keyring_store.clone());

        let mut form = form_from(FILE).expect("lesbar");
        form.address = "Probe@Example.org".to_owned();
        form.password = "das alte".to_owned();
        let draft = form.to_draft(AuthMethod::Password).expect("Entwurf");
        runtime
            .block_on(core.create_account(draft))
            .expect("anlegen");
        let before = keyring_store.0.lock().expect("sperre").clone();

        let new = form_from(FILE).expect("lesbar");
        let reason = refusal(runtime.block_on(set_up(&core, &new)));
        assert!(reason.contains("gibt es schon"), "{reason}");
        assert_eq!(*keyring_store.0.lock().expect("sperre"), before);
        assert_eq!(runtime.block_on(core.accounts()).expect("Konten").len(), 1);
    }
}
