//! `rustymail konto-passwort <datei>`: renew the password of an existing
//! account, without a window.
//!
//! The same way as "Neues Passwort" in the form: `Core::edit_account` with a
//! secret and otherwise unchanged details. As with
//! [`account_setup`](crate::account_setup), checking the connection is
//! mandatory: if the account does not log in with the new password, the old
//! one stays. And here too the password appears in no output.

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use mail_core::{AccountChange, AuthMethod, Core, CoreConfig, Health, NewAccount};

use crate::account_setup::{read_protected, read_values, without_secret};
use crate::{ChannelListener, SystemKeyring, data_dir};

pub(crate) const COMMAND: &str = "konto-passwort";

/// Without `Debug`: that way nobody can print the password in passing.
struct Job {
    address: String,
    password: String,
}

/// The whole subcommand. `args` is what comes after its name.
pub(crate) fn run(
    mut args: impl Iterator<Item = std::ffi::OsString>,
    runtime: &tokio::runtime::Runtime,
) -> ExitCode {
    let (Some(file), None) = (args.next(), args.next()) else {
        eprintln!("Aufruf: rustymail {COMMAND} <datei>");
        return ExitCode::from(2);
    };
    // The file first: if it is no good, the database is not even opened.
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

/// Check, save, report. The error text is free of the password.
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
    // Now with what is really in the keyring.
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

    /// Appears nowhere else: if it is in a notice, that is the leak.
    const SECRET: &str = "Qx9-frisch=gesetzt";

    fn refusal<T>(result: Result<T, String>) -> String {
        let reason = result.err().expect("should have failed");
        for piece in [SECRET, "Qx9", "frisch"] {
            assert!(!reason.contains(piece), "password in the notice: {reason}");
        }
        reason
    }

    fn job(address: &str) -> Job {
        job_from(&format!("adresse={address}\npasswort={SECRET}\n")).expect("readable")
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
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let core = core(&dir, keyring_store.clone());
        runtime
            .block_on(core.create_account(stock("127.0.0.1", 1, "probe", "das alte")))
            .expect("create");
        let before = keyring_store.0.lock().expect("lock").clone();

        let reason = refusal(runtime.block_on(renew(&core, &job("Probe@Example.org"))));
        assert!(reason.contains("nichts geändert"), "{reason}");
        assert_eq!(*keyring_store.0.lock().expect("lock"), before);
    }

    #[test]
    fn without_a_unique_password_account_nothing_changes() {
        let dir = Disposable::new("passwort-wahl");
        let keyring_store = Arc::new(PocketKeyring::default());
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let core = core(&dir, keyring_store.clone());

        let reason = refusal(runtime.block_on(renew(&core, &job("probe@example.org"))));
        assert!(reason.contains("gibt es hier nicht"), "{reason}");
        assert!(
            runtime
                .block_on(core.accounts())
                .expect("accounts")
                .is_empty()
        );

        let mut token = stock("127.0.0.1", 1, "probe", "ein Token");
        token.connection.auth_method = AuthMethod::XOauth2;
        runtime.block_on(core.create_account(token)).expect("one");
        let before = keyring_store.0.lock().expect("lock").clone();
        let reason = refusal(runtime.block_on(renew(&core, &job("probe@example.org"))));
        assert!(reason.contains("nicht mit einem Passwort"), "{reason}");

        runtime
            .block_on(core.create_account(stock("127.0.0.1", 1, "probe", "das alte")))
            .expect("two");
        let reason = refusal(runtime.block_on(renew(&core, &job("probe@example.org"))));
        assert!(reason.contains("mehrfach"), "{reason}");
        assert!(
            before.iter().all(|(id, secret)| {
                keyring_store.0.lock().expect("lock").get(id) == Some(secret)
            })
        );
    }

    /// The whole way against a GreenMail of its own with the user
    /// `erneuert`, whose password is [`SECRET`]. The ports are in
    /// `RUSTYMAIL_GREENMAIL_IMAPS` and `RUSTYMAIL_GREENMAIL_SMTPS`: the check
    /// also logs in to the outgoing server.
    #[cfg(feature = "test-support")]
    #[test]
    #[ignore = "needs a GreenMail with the user erneuert"]
    fn the_new_password_replaces_the_old_and_nothing_else() {
        let port =
            |name: &str| -> u16 { std::env::var(name).expect("port").parse().expect("number") };
        let dir = Disposable::new("passwort-echt");
        let keyring_store = Arc::new(PocketKeyring::default());
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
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
            .expect("create");
        let settings = || {
            let all = runtime
                .block_on(core.account_settings(id.clone()))
                .expect("settings");
            format!("{all:?}")
        };
        let before = settings();
        assert_ne!(
            runtime
                .block_on(core.check_connection(id.clone()))
                .expect("checkable"),
            mail_core::Health::Good,
            "the old password must not work here"
        );

        let mut wrong = job("probe@example.org");
        wrong.password = format!("{SECRET}-daneben");
        let reason = refusal(runtime.block_on(renew(&core, &wrong)));
        assert!(reason.contains("nichts geändert"), "{reason}");
        let values = |keyring_store: &PocketKeyring| -> Vec<String> {
            keyring_store
                .0
                .lock()
                .expect("lock")
                .values()
                .cloned()
                .collect()
        };
        assert_eq!(values(&keyring_store), ["das alte"]);

        let notice = runtime
            .block_on(renew(&core, &job("probe@example.org")))
            .expect("renewed");
        assert!(notice.contains("Passwort erneuert"), "{notice}");
        assert!(!notice.contains("Qx9"), "password in the notice");
        assert_eq!(values(&keyring_store), [SECRET]);
        assert_eq!(settings(), before);
    }
}
