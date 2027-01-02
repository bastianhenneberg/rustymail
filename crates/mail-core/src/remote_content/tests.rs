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
    let dir = tempfile::tempdir().expect("directory");
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(Empty),
        Arc::new(Empty),
    )
    .expect("core");
    {
        let store = core.store().expect("store");
        for command in [
            "INSERT INTO accounts (id, label, address, protocol)
             VALUES ('k1', 'Ich', 'ich@beispiel.example', 'imap')",
            "INSERT INTO folders (id, account_id, path) VALUES ('k1/INBOX', 'k1', 'INBOX')",
        ] {
            store.connection().execute(command, []).expect(command);
        }
    }
    (core, dir)
}

/// Stores a mail with these header lines, as the sync would.
fn mail(core: &Core, id: &str, headers: &str) -> String {
    let mut store = core.store().expect("store");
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
            from_address: "shop@beispiel.example".into(),
            sent_at: 1,
            received_at: None,
            auto_submitted: None,
            size: 1,
            flags: String::new(),
            seen: true,
            flagged: false,
            has_attachment: false,
            recipients: None,
        }])
        .expect("message");
    let raw =
        format!("{headers}Subject: Angebote\r\n\r\n<img src=\"https://x.example/p.gif\">\r\n");
    store
        .write_body(&id, None, None, raw.as_bytes())
        .expect("body");
    id
}

async fn state(core: &Core, id: &str) -> RemoteContentPermission {
    let state = core.remote_content_state(vec![id.to_owned()]).await;
    state.expect("state").remove(0).permission
}

const FROM: &str = "From: Shop <shop@beispiel.example>\r\n";
const GENUINE: &str =
    "Authentication-Results: mx.ich.example; dkim=pass header.d=beispiel.example; dmarc=pass\r\n";
const FORGED: &str =
    "Authentication-Results: mx.ich.example; dkim=fail header.d=beispiel.example; dmarc=fail\r\n";

#[tokio::test]
async fn set_and_remove_permission() {
    let (core, _folder) = mailbox();
    let id = mail(&core, "1", &format!("{GENUINE}{FROM}"));
    assert_eq!(state(&core, &id).await, RemoteContentPermission::NotAllowed);

    let set = || core.set_remote_content("shop@beispiel.example".into());
    set().await.expect("set");
    set().await.expect("twice is once");
    assert_eq!(state(&core, &id).await, RemoteContentPermission::Allowed);
    assert_eq!(
        core.remote_content_permissions().await.expect("list"),
        ["shop@beispiel.example"]
    );

    core.remove_remote_content("shop@beispiel.example".into())
        .await
        .expect("remove");
    assert_eq!(state(&core, &id).await, RemoteContentPermission::NotAllowed);
    assert!(
        core.remote_content_permissions()
            .await
            .expect("list")
            .is_empty()
    );
}

#[tokio::test]
async fn upper_and_lower_case_is_the_same_sender() {
    let (core, _folder) = mailbox();
    let id = mail(&core, "1", "From: Shop <SHOP@Beispiel.example>\r\n");
    core.set_remote_content(" Shop@BEISPIEL.example ".into())
        .await
        .expect("set");
    let state = core
        .remote_content_state(vec![id])
        .await
        .expect("state")
        .remove(0);
    assert_eq!(state.sender, "shop@beispiel.example");
    assert_eq!(state.permission, RemoteContentPermission::Allowed);
    core.remove_remote_content("SHOP@beispiel.example".into())
        .await
        .expect("remove");
    assert!(
        core.remote_content_permissions()
            .await
            .expect("list")
            .is_empty()
    );
}

/// Per address, not per domain.
#[tokio::test]
async fn another_sender_of_the_same_domain_is_not_included() {
    let (core, _folder) = mailbox();
    let id = mail(
        &core,
        "1",
        &format!("{GENUINE}From: fremd@beispiel.example\r\n"),
    );
    core.set_remote_content("shop@beispiel.example".into())
        .await
        .expect("set");
    assert_eq!(state(&core, &id).await, RemoteContentPermission::NotAllowed);
}

/// The same address in "From", but the receiving server detected the
/// forgery: the permission does not apply to it.
#[tokio::test]
async fn a_forgery_does_not_load_despite_permission() {
    let (core, _folder) = mailbox();
    let real = mail(&core, "1", &format!("{GENUINE}{FROM}"));
    let forged = mail(&core, "2", &format!("{FORGED}{FROM}"));
    core.set_remote_content("shop@beispiel.example".into())
        .await
        .expect("set");
    assert_eq!(state(&core, &real).await, RemoteContentPermission::Allowed);
    assert_eq!(
        state(&core, &forged).await,
        RemoteContentPermission::Unverified
    );
}

/// Servers put their header on top. Whatever is below it was already in the
/// mail when it arrived — the forger wrote it himself.
#[tokio::test]
async fn only_the_topmost_header_counts() {
    let (core, _folder) = mailbox();
    core.set_remote_content("shop@beispiel.example".into())
        .await
        .expect("set");
    let brought_along = mail(&core, "1", &format!("{FORGED}{GENUINE}{FROM}"));
    assert_eq!(
        state(&core, &brought_along).await,
        RemoteContentPermission::Unverified
    );
    // The other way round: an earlier server was unhappy, the own one was not.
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
    core.set_remote_content("shop@beispiel.example".into())
        .await
        .expect("set");
    assert_eq!(state(&core, &id).await, RemoteContentPermission::Allowed);
}

/// Two senders in one "From" or two "From": at most one of them is verified.
#[tokio::test]
async fn without_a_unique_sender_there_is_nothing_to_allow() {
    let (core, _folder) = mailbox();
    core.set_remote_content("shop@beispiel.example".into())
        .await
        .expect("set");
    for (id, from) in [
        ("1", "From: shop@beispiel.example, boese@x.example\r\n"),
        (
            "2",
            "From: boese@x.example\r\nFrom: shop@beispiel.example\r\n",
        ),
        ("3", ""),
    ] {
        let id = mail(&core, id, from);
        let state = core
            .remote_content_state(vec![id])
            .await
            .expect("state")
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
        state.expect("state")[0].permission,
        RemoteContentPermission::NotAllowed
    );
}

#[tokio::test]
async fn only_one_address_is_allowed() {
    let (core, _folder) = mailbox();
    for none in ["", "  ", "beispiel.example", "@beispiel.example", "shop@"] {
        let result = core.set_remote_content(none.into()).await;
        assert!(
            matches!(result, Err(CoreError::InvalidInput { .. })),
            "{none:?}"
        );
    }
}

/// What the headers really look like: Stalwart, Gmail, Microsoft 365.
#[test]
fn real_spellings_are_read() {
    for header in [
        " mail.ich.example;\r\n\tdkim=pass header.d=beispiel.example header.s=202609e header.b=Ab/c=;\r\n\
         \tspf=pass (mail.ich.example: domain of a@b.example) smtp.mailfrom=a@b.example;\r\n\
         \tdmarc=pass header.from=beispiel.example policy.dmarc=none\r\n",
        " mx.google.com; dkim=pass header.i=@beispiel.example header.s=s1 header.b=\"x/y=\";\r\n spf=none",
        // Microsoft names no server, the first check comes right at the front.
        " dkim=pass (signature was verified) header.d=beispiel.example;dmarc=bestguesspass",
        " spf=fail smtp.mailfrom=b.example; dkim=none; dmarc=pass action=none header.from=beispiel.example",
        " mx 1; DKIM/1 = Pass (gut (sehr)) Header.D = Beispiel.EXAMPLE",
        // Two signatures, one of them broken in transit.
        " mx; dkim=fail header.d=versand.example; dkim=pass header.d=beispiel.example",
    ] {
        assert!(confirmed(header, "beispiel.example"), "{header}");
    }
    assert!(confirmed(
        "mx; dkim=pass header.d=beispiel.example",
        "news.beispiel.example"
    ));
}

#[test]
fn what_does_not_speak_for_the_domain_confirms_nothing() {
    for header in [
        "",
        "mx; none",
        "mx; dkim=none; dmarc=none",
        "mx; dkim=pass",
        "mx; spf=pass smtp.mailfrom=beispiel.example",
        // Validly signed, but by someone else.
        "mx; dkim=pass header.d=boese.example; dmarc=none",
        "mx; dkim=pass header.d=boesesbeispiel.example",
        "mx; dkim=pass header.d=fremd.beispiel.example",
        "mx; dkim=pass header.d=de",
        "mx; dmarc=pass header.from=boese.example",
        "mx; dkim=pass header.d=beispiel.example; dmarc=fail header.from=beispiel.example",
        // Text chosen by the sender in a comment and in quotes.
        "mx; spf=fail (helo x; dkim=pass header.d=beispiel.example) smtp.helo=x",
        "mx; spf=fail (a \\) ; dkim=pass header.d=beispiel.example) smtp.helo=x",
        "mx; spf=fail smtp.mailfrom=\"a; dkim=pass header.d=beispiel.example; b\"@x.example",
        "mx; dkim=fail reason=\"x header.d=beispiel.example\" header.d=beispiel.example",
        "mx; dkim=fail header.b=ab= dkim=pass header.d=beispiel.example",
    ] {
        assert!(!confirmed(header, "beispiel.example"), "{header}");
    }
}
