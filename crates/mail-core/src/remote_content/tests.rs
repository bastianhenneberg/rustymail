use std::sync::Arc;

use super::*;
use crate::{CoreConfig, Event, EventListener, Keyring};

struct Empty;
impl Keyring for Empty {
    fn read(&self, _: String) -> Result<Option<String>> {
        Ok(None)
    }
    fn write(&self, _: String, _: String) -> Result<()> {
        Ok(())
    }
    fn delete(&self, _: String) -> Result<()> {
        Ok(())
    }
}
impl EventListener for Empty {
    fn on_event(&self, _: Event) {}
}

fn mailbox() -> (Arc<Core>, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(Empty),
        Arc::new(Empty),
    )
    .expect("Kern");
    {
        let store = core.store().expect("Speicher");
        for command in [
            "INSERT INTO konten (id, beschriftung, adresse, protokoll)
             VALUES ('k1', 'Ich', 'ich@beispiel.de', 'imap')",
            "INSERT INTO ordner (id, konto_id, pfad) VALUES ('k1/INBOX', 'k1', 'INBOX')",
        ] {
            store.connection().execute(command, []).expect(command);
        }
    }
    (core, dir)
}

/// Legt eine Mail mit diesen Kopfzeilen ab, wie der Abgleich es täte.
fn mail(core: &Core, id: &str, headers: &str) -> String {
    let mut store = core.store().expect("Speicher");
    let id = format!("k1/INBOX/{id}");
    store
        .write_messages(&[mail_store::MessageRow {
            id: id.clone(),
            account_id: "k1".into(),
            folder_id: "k1/INBOX".into(),
            server_id: id.clone(),
            message_id: None,
            thread_key: id.clone(),
            subject: "Angebote".into(),
            subject_normalized: "angebote".into(),
            from_name: None,
            from_address: "shop@beispiel.de".into(),
            sent_at: 1,
            size: 1,
            flags: String::new(),
            seen: true,
            flagged: false,
            has_attachment: false,
            recipients: None,
        }])
        .expect("Nachricht");
    let raw =
        format!("{headers}Subject: Angebote\r\n\r\n<img src=\"https://x.example/p.gif\">\r\n");
    store
        .write_body(&id, None, None, raw.as_bytes())
        .expect("Körper");
    id
}

async fn state(core: &Core, id: &str) -> RemoteContentPermission {
    let state = core.remote_content_state(vec![id.to_owned()]).await;
    state.expect("Stand").remove(0).permission
}

const FROM: &str = "From: Shop <shop@beispiel.de>\r\n";
const GENUINE: &str =
    "Authentication-Results: mx.ich.de; dkim=pass header.d=beispiel.de; dmarc=pass\r\n";
const FORGED: &str =
    "Authentication-Results: mx.ich.de; dkim=fail header.d=beispiel.de; dmarc=fail\r\n";

#[tokio::test]
async fn set_and_remove_permission() {
    let (core, _folder) = mailbox();
    let id = mail(&core, "1", &format!("{GENUINE}{FROM}"));
    assert_eq!(state(&core, &id).await, RemoteContentPermission::NotAllowed);

    let set = || core.set_remote_content("shop@beispiel.de".into());
    set().await.expect("setzen");
    set().await.expect("zweimal ist einmal");
    assert_eq!(state(&core, &id).await, RemoteContentPermission::Allowed);
    assert_eq!(
        core.remote_content_permissions().await.expect("Liste"),
        ["shop@beispiel.de"]
    );

    core.remove_remote_content("shop@beispiel.de".into())
        .await
        .expect("entfernen");
    assert_eq!(state(&core, &id).await, RemoteContentPermission::NotAllowed);
    assert!(
        core.remote_content_permissions()
            .await
            .expect("Liste")
            .is_empty()
    );
}

#[tokio::test]
async fn upper_and_lower_case_is_the_same_sender() {
    let (core, _folder) = mailbox();
    let id = mail(&core, "1", "From: Shop <SHOP@Beispiel.de>\r\n");
    core.set_remote_content(" Shop@BEISPIEL.de ".into())
        .await
        .expect("setzen");
    let state = core
        .remote_content_state(vec![id])
        .await
        .expect("Stand")
        .remove(0);
    assert_eq!(state.sender, "shop@beispiel.de");
    assert_eq!(state.permission, RemoteContentPermission::Allowed);
    core.remove_remote_content("SHOP@beispiel.de".into())
        .await
        .expect("entfernen");
    assert!(
        core.remote_content_permissions()
            .await
            .expect("Liste")
            .is_empty()
    );
}

/// Je Adresse, nicht je Domain.
#[tokio::test]
async fn another_sender_of_the_same_domain_is_not_included() {
    let (core, _folder) = mailbox();
    let id = mail(&core, "1", &format!("{GENUINE}From: fremd@beispiel.de\r\n"));
    core.set_remote_content("shop@beispiel.de".into())
        .await
        .expect("setzen");
    assert_eq!(state(&core, &id).await, RemoteContentPermission::NotAllowed);
}

/// Dieselbe Adresse im „Von", aber der Empfangsserver hat die Fälschung
/// erkannt: Die Freigabe gilt für sie nicht.
#[tokio::test]
async fn a_forgery_does_not_load_despite_permission() {
    let (core, _folder) = mailbox();
    let real = mail(&core, "1", &format!("{GENUINE}{FROM}"));
    let forged = mail(&core, "2", &format!("{FORGED}{FROM}"));
    core.set_remote_content("shop@beispiel.de".into())
        .await
        .expect("setzen");
    assert_eq!(state(&core, &real).await, RemoteContentPermission::Allowed);
    assert_eq!(
        state(&core, &forged).await,
        RemoteContentPermission::Unverified
    );
}

/// Server setzen ihren Kopf obenauf. Was darunter steht, stand schon in der
/// Mail, als sie ankam — der Fälscher hat es selbst geschrieben.
#[tokio::test]
async fn only_the_topmost_header_counts() {
    let (core, _folder) = mailbox();
    core.set_remote_content("shop@beispiel.de".into())
        .await
        .expect("setzen");
    let brought_along = mail(&core, "1", &format!("{FORGED}{GENUINE}{FROM}"));
    assert_eq!(
        state(&core, &brought_along).await,
        RemoteContentPermission::Unverified
    );
    // Umgekehrt: Ein früherer Server war unzufrieden, der eigene nicht.
    let forwarded = mail(&core, "2", &format!("{GENUINE}{FORGED}{FROM}"));
    assert_eq!(
        state(&core, &forwarded).await,
        RemoteContentPermission::Allowed
    );
}

#[tokio::test]
async fn without_the_header_the_address_alone_counts() {
    let (core, _folder) = mailbox();
    let id = mail(&core, "1", FROM);
    core.set_remote_content("shop@beispiel.de".into())
        .await
        .expect("setzen");
    assert_eq!(state(&core, &id).await, RemoteContentPermission::Allowed);
}

/// Zwei Absender in einem „Von" oder zwei „Von": Geprüft ist höchstens einer.
#[tokio::test]
async fn without_a_unique_sender_there_is_nothing_to_allow() {
    let (core, _folder) = mailbox();
    core.set_remote_content("shop@beispiel.de".into())
        .await
        .expect("setzen");
    for (id, from) in [
        ("1", "From: shop@beispiel.de, boese@x.example\r\n"),
        ("2", "From: boese@x.example\r\nFrom: shop@beispiel.de\r\n"),
        ("3", ""),
    ] {
        let id = mail(&core, id, from);
        let state = core
            .remote_content_state(vec![id])
            .await
            .expect("Stand")
            .remove(0);
        assert_eq!(state.sender, "", "{from}");
        assert_eq!(
            state.permission,
            RemoteContentPermission::NotAllowed,
            "{from}"
        );
    }
    let state = core
        .remote_content_state(vec!["gibt es nicht".into()])
        .await;
    assert_eq!(
        state.expect("Stand")[0].permission,
        RemoteContentPermission::NotAllowed
    );
}

#[tokio::test]
async fn only_one_address_is_allowed() {
    let (core, _folder) = mailbox();
    for none in ["", "  ", "beispiel.de", "@beispiel.de", "shop@"] {
        let result = core.set_remote_content(none.into()).await;
        assert!(
            matches!(result, Err(CoreError::InvalidInput { .. })),
            "{none:?}"
        );
    }
}

/// Wie die Köpfe wirklich aussehen: Stalwart, Gmail, Microsoft 365.
#[test]
fn real_spellings_are_read() {
    for header in [
        " mail.ich.de;\r\n\tdkim=pass header.d=beispiel.de header.s=202609e header.b=Ab/c=;\r\n\
         \tspf=pass (mail.ich.de: domain of a@b.de) smtp.mailfrom=a@b.de;\r\n\
         \tdmarc=pass header.from=beispiel.de policy.dmarc=none\r\n",
        " mx.google.com; dkim=pass header.i=@beispiel.de header.s=s1 header.b=\"x/y=\";\r\n spf=none",
        // Microsoft nennt keinen Server, die erste Prüfung steht ganz vorn.
        " dkim=pass (signature was verified) header.d=beispiel.de;dmarc=bestguesspass",
        " spf=fail smtp.mailfrom=b.de; dkim=none; dmarc=pass action=none header.from=beispiel.de",
        " mx 1; DKIM/1 = Pass (gut (sehr)) Header.D = Beispiel.DE",
        // Zwei Signaturen, eine davon unterwegs zerbrochen.
        " mx; dkim=fail header.d=versand.example; dkim=pass header.d=beispiel.de",
    ] {
        assert!(confirmed(header, "beispiel.de"), "{header}");
    }
    assert!(confirmed(
        "mx; dkim=pass header.d=beispiel.de",
        "news.beispiel.de"
    ));
}

#[test]
fn what_does_not_speak_for_the_domain_confirms_nothing() {
    for header in [
        "",
        "mx; none",
        "mx; dkim=none; dmarc=none",
        "mx; dkim=pass",
        "mx; spf=pass smtp.mailfrom=beispiel.de",
        // Gültig unterschrieben, aber von jemand anderem.
        "mx; dkim=pass header.d=boese.example; dmarc=none",
        "mx; dkim=pass header.d=boesesbeispiel.de",
        "mx; dkim=pass header.d=fremd.beispiel.de",
        "mx; dkim=pass header.d=de",
        "mx; dmarc=pass header.from=boese.example",
        "mx; dkim=pass header.d=beispiel.de; dmarc=fail header.from=beispiel.de",
        // Vom Absender bestimmter Text in Kommentar und Anführungszeichen.
        "mx; spf=fail (helo x; dkim=pass header.d=beispiel.de) smtp.helo=x",
        "mx; spf=fail (a \\) ; dkim=pass header.d=beispiel.de) smtp.helo=x",
        "mx; spf=fail smtp.mailfrom=\"a; dkim=pass header.d=beispiel.de; b\"@x.example",
        "mx; dkim=fail reason=\"x header.d=beispiel.de\" header.d=beispiel.de",
        "mx; dkim=fail header.b=ab= dkim=pass header.d=beispiel.de",
    ] {
        assert!(!confirmed(header, "beispiel.de"), "{header}");
    }
}
