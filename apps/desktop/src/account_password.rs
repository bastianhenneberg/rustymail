//! `rustymail account-password <file>`: das Passwort eines bestehenden Kontos
//! erneuern, ohne Fenster.
//!
//! Derselbe Weg wie „Neues Passwort“ im Formular: `Core::konto_bearbeiten`
//! mit einem Geheimnis und sonst unveränderten Angaben. Wie bei
//! [`account_setup`](crate::konto_einrichten) ist die Prüfung der
//! Verbindung Pflicht: Meldet sich das Konto mit dem neuen Passwort nicht an,
//! bleibt das alte stehen. Und auch hier steht das Passwort in keiner Ausgabe.

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use mail_core::{AccountChange, AuthMethod, Core, CoreConfig, Health, NewAccount};

use crate::account_setup::{read_protected, read_values, without_secret};
use crate::{ChannelListener, SystemKeyring, data_dir};

pub(crate) const COMMAND: &str = "konto-passwort";

/// Ohne `Debug`: So kann niemand das Passwort nebenbei ausgeben.
struct Job {
    address: String,
    password: String,
}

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
    let result = read_protected(Path::new(&file))
        .and_then(|text| job_from(&text))
        .and_then(|job| {
            let dir = data_dir();
            println!("Datenverzeichnis: {dir}");
            let core = Core::new(
                CoreConfig { data_dir: dir },
                Arc::new(SystemKeyring),
                Arc::new(ChannelListener(tokio::sync::mpsc::unbounded_channel().0)),
            )
            .map_err(|error| error.to_string())?;
            runtime.block_on(renew(&core, &job))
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

fn job_from(text: &str) -> Result<Job, String> {
    const KEYS: [&str; 2] = ["adresse", "passwort"];
    let values = read_values(text, &KEYS)?;
    let value = |key: &str| values.get(key).copied().unwrap_or_default();
    let missing: Vec<&str> = KEYS
        .into_iter()
        .filter(|key| value(key).trim().is_empty())
        .collect();
    if !missing.is_empty() {
        return Err(format!("In der Datei fehlt: {}.", missing.join(", ")));
    }
    Ok(Job {
        address: value("adresse").trim().to_owned(),
        password: value("passwort").to_owned(),
    })
}

/// Prüfen, speichern, melden. Der Fehlertext ist frei vom Passwort.
async fn renew(core: &Core, job: &Job) -> Result<String, String> {
    set(core, job)
        .await
        .map_err(|reason| without_secret(&reason, &job.password))
}

async fn set(core: &Core, job: &Job) -> Result<String, String> {
    let text = |error: mail_core::CoreError| error.to_string();
    let searched = job.address.to_lowercase();
    let accounts = core.accounts().await.map_err(text)?;
    let mut hits = accounts
        .iter()
        .filter(|account| account.address.trim().to_lowercase() == searched);
    let id = match (hits.next(), hits.next()) {
        (Some(account), None) => account.id.clone(),
        (None, _) => {
            return Err(format!(
                "Ein Konto {} gibt es hier nicht. Nichts geändert.",
                job.address
            ));
        }
        (Some(_), Some(_)) => {
            return Err(format!(
                "{} gibt es hier mehrfach. Nichts geändert.",
                job.address
            ));
        }
    };

    let old_account = core.account_settings(id.clone()).await.map_err(text)?;
    if old_account.connection.provider.is_some()
        || old_account.connection.auth_method != AuthMethod::Password
    {
        return Err(format!(
            "{} meldet sich nicht mit einem Passwort an. Nichts geändert.",
            old_account.address
        ));
    }

    let draft = NewAccount {
        label: old_account.label.clone(),
        address: old_account.address.clone(),
        sender_name: old_account.sender_name.clone(),
        protocol: old_account.protocol,
        connection: old_account.connection.clone(),
        secret: job.password.clone(),
    };
    match core.check_draft(draft, None).await.map_err(text)? {
        Health::Good => {}
        Health::Degraded { reason }
        | Health::Broken { reason }
        | Health::LoginRequired { reason } => {
            return Err(format!("{reason} — nichts geändert."));
        }
        Health::Unknown => {
            return Err("Die Verbindung liess sich nicht prüfen — nichts geändert.".to_owned());
        }
    }

    let address = old_account.address.clone();
    let change = AccountChange {
        label: old_account.label,
        address: old_account.address,
        sender_name: old_account.sender_name,
        protocol: old_account.protocol,
        connection: old_account.connection,
        secret: Some(job.password.clone()),
    };
    core.edit_account(id.clone(), change).await.map_err(text)?;
    // Jetzt mit dem, was wirklich im Schlüsselbund steht.
    let health = core
        .check_connection(id.clone())
        .await
        .map_err(|error| format!("Das neue Passwort ist gespeichert, aber: {error}"))?;
    if health != Health::Good {
        return Err(format!(
            "Das neue Passwort von {address} ist gespeichert, die Verbindung damit ging \
             danach aber nicht."
        ));
    }
    Ok(format!(
        "Verbindung: ok\nPasswort erneuert: {address} ({id})\n\
         Ein laufendes RustyMail nimmt es nach dem nächsten Start."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account_setup::tests::{Disposable, PocketKeyring, core};
    use mail_core::{ConnectionSettings, MailProtocol, TlsMode};

    /// Kommt sonst nirgends vor: Steht es in einer Meldung, ist es das Leck.
    const SECRET: &str = "Qx9-frisch=gesetzt";

    fn refusal<T>(result: Result<T, String>) -> String {
        let reason = result.err().expect("hätte scheitern müssen");
        for piece in [SECRET, "Qx9", "frisch"] {
            assert!(!reason.contains(piece), "Passwort in der Meldung: {reason}");
        }
        reason
    }

    fn job(address: &str) -> Job {
        job_from(&format!("adresse={address}\npasswort={SECRET}\n")).expect("lesbar")
    }

    fn stock(host: &str, port: u16, username: &str, secret: &str) -> NewAccount {
        NewAccount {
            label: "Probe".to_owned(),
            address: "probe@example.org".to_owned(),
            sender_name: Some("Pia Probe".to_owned()),
            protocol: MailProtocol::Imap,
            connection: ConnectionSettings {
                host: host.to_owned(),
                port,
                username: username.to_owned(),
                tls_mode: TlsMode::Tls,
                jmap_session: None,
                auth_method: AuthMethod::Password,
                provider: None,
                smtp_host: Some("post.example.org".to_owned()),
                smtp_port: Some(465),
            },
            secret: secret.to_owned(),
        }
    }

    #[test]
    fn the_file_needs_exactly_address_and_password() {
        let seen = job("probe@example.org");
        assert_eq!(seen.address, "probe@example.org");
        assert_eq!(seen.password, SECRET);

        assert_eq!(
            refusal(job_from("# nichts\n")),
            "In der Datei fehlt: adresse, passwort."
        );
        for text in [
            format!("passwort={SECRET}\n"),
            format!("adresse=a@b.de\nhost={SECRET}\npasswort=x\n"),
            format!("adresse=a@b.de\n{SECRET}\n"),
            format!("adresse=a@b.de\npasswort=x\npasswort={SECRET}\n"),
            "adresse=a@b.de\nQx9\n".to_owned(),
        ] {
            refusal(job_from(&text));
        }
    }

    #[test]
    fn if_login_fails_the_old_password_stays() {
        let dir = Disposable::new("passwort-netz");
        let keyring_store = Arc::new(PocketKeyring::default());
        let runtime = tokio::runtime::Runtime::new().expect("Laufzeit");
        let core = core(&dir, keyring_store.clone());
        runtime
            .block_on(core.create_account(stock("127.0.0.1", 1, "probe", "das alte")))
            .expect("anlegen");
        let before = keyring_store.0.lock().expect("sperre").clone();

        let reason = refusal(runtime.block_on(renew(&core, &job("Probe@Example.org"))));
        assert!(reason.contains("nichts geändert"), "{reason}");
        assert_eq!(*keyring_store.0.lock().expect("sperre"), before);
    }

    #[test]
    fn without_a_unique_password_account_nothing_changes() {
        let dir = Disposable::new("passwort-wahl");
        let keyring_store = Arc::new(PocketKeyring::default());
        let runtime = tokio::runtime::Runtime::new().expect("Laufzeit");
        let core = core(&dir, keyring_store.clone());

        let reason = refusal(runtime.block_on(renew(&core, &job("probe@example.org"))));
        assert!(reason.contains("gibt es hier nicht"), "{reason}");
        assert!(
            runtime
                .block_on(core.accounts())
                .expect("Konten")
                .is_empty()
        );

        let mut token = stock("127.0.0.1", 1, "probe", "ein Token");
        token.connection.auth_method = AuthMethod::XOauth2;
        runtime.block_on(core.create_account(token)).expect("eins");
        let before = keyring_store.0.lock().expect("sperre").clone();
        let reason = refusal(runtime.block_on(renew(&core, &job("probe@example.org"))));
        assert!(reason.contains("nicht mit einem Passwort"), "{reason}");

        runtime
            .block_on(core.create_account(stock("127.0.0.1", 1, "probe", "das alte")))
            .expect("zwei");
        let reason = refusal(runtime.block_on(renew(&core, &job("probe@example.org"))));
        assert!(reason.contains("mehrfach"), "{reason}");
        assert!(before.iter().all(|(id, secret)| {
            keyring_store.0.lock().expect("sperre").get(id) == Some(secret)
        }));
    }

    /// Der ganze Weg gegen einen eigenen GreenMail mit dem Benutzer
    /// `erneuert`, dessen Passwort [`SECRET`] ist. Die Ports
    /// stehen in `RUSTYMAIL_GREENMAIL_IMAPS` und `RUSTYMAIL_GREENMAIL_SMTPS`:
    /// Die Prüfung meldet sich auch beim Postausgang an.
    #[cfg(feature = "test-support")]
    #[test]
    #[ignore = "braucht einen GreenMail mit dem Benutzer erneuert"]
    fn the_new_password_replaces_the_old_and_nothing_else() {
        let port =
            |name: &str| -> u16 { std::env::var(name).expect("Port").parse().expect("Zahl") };
        let dir = Disposable::new("passwort-echt");
        let keyring_store = Arc::new(PocketKeyring::default());
        let runtime = tokio::runtime::Runtime::new().expect("Laufzeit");
        let core = core(&dir, keyring_store.clone());
        let mut draft = stock(
            "localhost",
            port("RUSTYMAIL_GREENMAIL_IMAPS"),
            "erneuert",
            "das alte",
        );
        draft.connection.smtp_host = Some("localhost".to_owned());
        draft.connection.smtp_port = Some(port("RUSTYMAIL_GREENMAIL_SMTPS"));
        let id = runtime
            .block_on(core.create_account(draft))
            .expect("anlegen");
        let settings = || {
            let all = runtime
                .block_on(core.account_settings(id.clone()))
                .expect("Einstellungen");
            format!("{all:?}")
        };
        let before = settings();
        assert_ne!(
            runtime
                .block_on(core.check_connection(id.clone()))
                .expect("prüfbar"),
            mail_core::Health::Good,
            "das alte Passwort darf hier nicht gelten"
        );

        let mut wrong = job("probe@example.org");
        wrong.password = format!("{SECRET}-daneben");
        let reason = refusal(runtime.block_on(renew(&core, &wrong)));
        assert!(reason.contains("nichts geändert"), "{reason}");
        let values = |keyring_store: &PocketKeyring| -> Vec<String> {
            keyring_store
                .0
                .lock()
                .expect("sperre")
                .values()
                .cloned()
                .collect()
        };
        assert_eq!(values(&keyring_store), ["das alte"]);

        let notice = runtime
            .block_on(renew(&core, &job("probe@example.org")))
            .expect("erneuert");
        assert!(notice.contains("Passwort erneuert"), "{notice}");
        assert!(!notice.contains("Qx9"), "Passwort in der Meldung");
        assert_eq!(values(&keyring_store), [SECRET]);
        assert_eq!(settings(), before);
    }
}
