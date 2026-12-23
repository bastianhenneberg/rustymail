//! HTML signature with logo, against a real server (#11448): insert → store
//! as a draft → open on a second device (signature not doubled) → send → the
//! inbox holds `multipart/mixed` with `alternative` + `related`, and the
//! `cid:` in the HTML matches the logo's Content-ID.
//!
//! User `anhaenge` in the GreenMail container (writes to itself). The raw
//! messages also land as .eml in `RUSTYMAIL_EML_ABLAGE`, if set — for the
//! counter-test in other programs.
//!
//! ```sh
//! RUSTYMAIL_EML_ABLAGE=/var/tmp/rm-signaturen-bilder \
//!   cargo test -p mail-core --test signature_against_greenmail -- --ignored --nocapture
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core::{
    ComposeKind, ConnectionSettings, Core, CoreConfig, DraftContent, DraftFile, Event,
    EventListener, FolderRole, Keyring, MailProtocol, NewAccount, Result, SignatureKind, TlsMode,
};
use mail_proto::AccountBackend;

const USERNAME: &str = "anhaenge";
const LOGO: &[u8] = include_bytes!("data/signature-logo.png");

/// This is how a signature comes out of a generator: table, inline styles, a
/// link — and here in addition what sanitizing has to remove.
const SIGNATURE: &str = r#"<table cellpadding="0" cellspacing="0" style="font-family:Arial,sans-serif;font-size:13px;color:#333">
<tr><td style="padding-bottom:6px"><b style="font-size:15px;color:#16a085">Bastian Henneberg</b><br>Peppermint Digital</td></tr>
<tr><td>Tel. 0421 123 456 · <a href="https://peppermint-digital.example" style="color:#16a085">peppermint-digital.example</a></td></tr>
</table><script>alert('x')</script><img src="https://fremd.invalid/zaehler.gif" onerror="stehlen()" width="1" height="1">"#;

#[derive(Default)]
struct PocketKeyring {
    content: Mutex<HashMap<String, String>>,
}

impl Keyring for PocketKeyring {
    fn read(&self, id: String) -> Result<Option<String>> {
        Ok(self.content.lock().unwrap().get(&id).cloned())
    }
    fn write(&self, id: String, secret: String) -> Result<()> {
        self.content.lock().unwrap().insert(id, secret);
        Ok(())
    }
    fn delete(&self, id: String) -> Result<()> {
        self.content.lock().unwrap().remove(&id);
        Ok(())
    }
}

struct Deaf;

impl EventListener for Deaf {
    fn on_event(&self, _event: Event) {}
}

struct Device {
    core: Arc<Core>,
    account_id: String,
    drafts: String,
    _dir: tempfile::TempDir,
}

async fn device() -> Device {
    let dir = tempfile::tempdir().expect("directory");
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Deaf),
    )
    .expect("core");
    let account_id = core
        .create_account(NewAccount {
            sender_name: Some("Bastian Henneberg".into()),
            label: "Signatur".into(),
            address: format!("{USERNAME}@localhost"),
            protocol: MailProtocol::Imap,
            connection: ConnectionSettings {
                host: "localhost".into(),
                port: 3993,
                username: USERNAME.into(),
                tls_mode: TlsMode::Tls,
                auth_method: mail_core::AuthMethod::Password,
                provider: None,
                jmap_session: None,
                smtp_host: Some("localhost".into()),
                smtp_port: Some(3465),
            },
            secret: "geheim".into(),
        })
        .await
        .expect("create");
    let drafts = core
        .folders(account_id.clone())
        .await
        .expect("folders")
        .into_iter()
        .find(|folder| folder.role == FolderRole::Drafts)
        .map(|folder| folder.id)
        .unwrap_or_else(|| format!("{account_id}/Drafts"));
    Device {
        core,
        account_id,
        drafts,
        _dir: dir,
    }
}

fn server() -> mail_proto::imap::ImapBackend {
    mail_proto::imap::ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".to_owned(),
        port: 3993,
        username: USERNAME.to_owned(),
        secret: "geheim".to_owned(),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

async fn at_server(path: &str, subject: &str) -> Vec<Vec<u8>> {
    let server = server();
    let page = server
        .headers(path, None, u32::MAX)
        .await
        .expect("contents");
    let mut found = Vec::new();
    for header in page.headers {
        if header.subject == subject {
            found.push(
                server
                    .raw_message(path, &header.id)
                    .await
                    .expect("raw message"),
            );
        }
    }
    found
}

fn save(name: &str, raw: &[u8]) {
    if let Ok(folder) = std::env::var("RUSTYMAIL_EML_ABLAGE") {
        std::fs::create_dir_all(&folder).expect("output folder");
        let path = std::path::Path::new(&folder).join(name);
        std::fs::write(&path, raw).expect("write");
        println!("abgelegt: {}", path.display());
    }
}

/// Checks the structure and returns the logo's Content-ID.
fn check_structure(raw: &[u8]) -> String {
    let source = String::from_utf8_lossy(raw);
    let position = |what: &str| {
        source
            .find(what)
            .unwrap_or_else(|| panic!("{what} missing:\n{source}"))
    };
    let order = [
        position("Content-Type: multipart/mixed"),
        position("Content-Type: multipart/alternative"),
        position("Content-Type: text/plain"),
        position("Content-Type: multipart/related"),
        position("Content-Type: text/html"),
        position("Content-Type: image/png"),
        position("Content-Type: application/pdf"),
    ];
    assert!(
        order.windows(2).all(|pair| pair[0] < pair[1]),
        "structure: {order:?}\n{source}"
    );

    let message = mail_parser::MessageParser::default()
        .parse(raw)
        .expect("parsable");
    let html = message.body_html(0).expect("HTML");
    let text = message.body_text(0).expect("Text");
    let logo = message
        .attachments()
        .find(|part| part.content_id().is_some())
        .expect("logo with Content-ID");
    assert_eq!(logo.decoded().as_ref(), LOGO, "logo byte-identical");
    let cid = logo
        .content_id()
        .expect("cid")
        .trim_matches(['<', '>'])
        .to_owned();
    assert!(
        html.contains(&format!("cid:{cid}")),
        "cid does not match: {html}"
    );
    // On narrow screens not wider than the mail (#11448).
    assert!(
        html.contains("max-width:100%;height:auto"),
        "logo without max-width: {html}"
    );
    for gone in ["<script", "alert(", "onerror", "fremd.invalid"] {
        assert!(!html.contains(gone), "{gone} in the HTML: {html}");
    }
    assert!(html.contains("Bastian Henneberg") && html.contains("Guten Tag,"));
    assert!(
        html.find("Guten Tag,").expect("Text") < html.find("Bastian Henneberg").expect("Sig"),
        "signature below the text"
    );
    assert!(
        text.contains("-- ") && text.contains("Bastian Henneberg"),
        "{text}"
    );
    assert!(!text.contains('<'), "text part without tags: {text}");
    let pdf = message
        .attachments()
        .find(|part| part.attachment_name() == Some("angebot.pdf"))
        .expect("PDF");
    assert!(!pdf.is_inline());
    cid
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `anhaenge`"]
async fn html_signature_with_logo_goes_as_draft_and_as_mail() {
    let computer = device().await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let subject = format!("Signatur mit Logo {now}");

    let signature = computer
        .core
        .set_html_signature(computer.account_id.clone(), SIGNATURE.into())
        .await
        .expect("HTML");
    assert_eq!(signature.kind, SignatureKind::Html);
    assert_eq!(signature.remote_images, 1, "the counter is remote");
    println!("Hinweise: {:?}", signature.hints);
    let signature = computer
        .core
        .insert_signature_image(
            computer.account_id.clone(),
            DraftFile {
                file_name: "peppermint-logo.png".into(),
                media_type: None,
                content: LOGO.to_vec(),
            },
        )
        .await
        .expect("Logo");
    // The person removes the counter by inserting the HTML without it —
    // "Bilder übernehmen" would fetch it, and it does not exist.
    let with_counter = signature.html.clone().expect("HTML");
    let start = with_counter
        .find(r#"<img src="https://fremd.invalid"#)
        .expect("counter");
    let end = start + with_counter[start..].find('>').expect("end") + 1;
    let without_counter = format!("{}{}", &with_counter[..start], &with_counter[end..]);
    let signature = computer
        .core
        .set_html_signature(computer.account_id.clone(), without_counter)
        .await
        .expect("HTML without counter");
    assert_eq!(signature.remote_images, 0, "{:?}", signature.html);
    assert_eq!(signature.images.len(), 1, "the logo stays");
    let adopted = computer
        .core
        .adopt_signature_images(computer.account_id.clone())
        .await
        .expect("nothing to fetch");
    assert_eq!(adopted.images.len(), 1);

    let template = computer
        .core
        .compose_template(computer.account_id.clone(), ComposeKind::New, None)
        .await
        .expect("template");
    assert!(template.html_signature);
    let content = DraftContent {
        account_id: computer.account_id.clone(),
        kind: ComposeKind::New,
        reference_local_id: None,
        to: format!("{USERNAME}@localhost"),
        cc: String::new(),
        bcc: String::new(),
        subject: subject.clone(),
        text: "Guten Tag,\n\nanbei das Angebot. Bei Fragen melden Sie sich gern.".into(),
        with_signature: true,
        document: None,
    };
    let id = template.draft_id.clone();
    computer
        .core
        .save_draft(id.clone(), 1, content.clone())
        .await
        .expect("save");
    computer
        .core
        .attach_to_draft(
            id.clone(),
            vec![DraftFile {
                file_name: "angebot.pdf".into(),
                media_type: None,
                content: b"%PDF-1.4\n% Angebot\n".to_vec(),
            }],
        )
        .await
        .expect("attach");
    computer
        .core
        .sync_drafts(computer.account_id.clone())
        .await
        .expect("store");

    // The draft at the server has the same shape as the mail.
    let drafts_path = computer
        .drafts
        .split_once('/')
        .map(|(_, path)| path.to_owned())
        .expect("path");
    let draft = at_server(&drafts_path, &subject).await;
    assert_eq!(draft.len(), 1);
    check_structure(&draft[0]);
    save("signatur-entwurf.eml", &draft[0]);

    // A second device opens it: text without signature, signature on, the
    // logo not an attachment.
    let phone = device().await;
    phone.core.sync(phone.drafts.clone()).await.expect("sync");
    let row = phone
        .core
        .drafts(phone.drafts.clone())
        .await
        .expect("list")
        .into_iter()
        .find(|row| row.subject == subject)
        .expect("draft on the phone");
    let pending = phone
        .core
        .open_draft(phone.drafts.clone(), row.thread_id)
        .await
        .expect("open");
    assert_eq!(pending.content.text.trim_end(), content.text);
    assert!(pending.content.with_signature);
    assert!(!pending.loses_formatting);
    assert_eq!(
        pending
            .attachments
            .iter()
            .map(|a| a.file_name.as_str())
            .collect::<Vec<_>>(),
        ["angebot.pdf"]
    );
    phone
        .core
        .discard_draft(pending.id)
        .await
        .expect("phone discards its copy");

    computer.core.send_draft(id).await.expect("send");
    let mut arrived = Vec::new();
    for _ in 0..40 {
        arrived = at_server("INBOX", &subject).await;
        if !arrived.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(arrived.len(), 1);
    let cid = check_structure(&arrived[0]);
    println!(
        "angekommen, Logo unter cid:{cid}, {} Bytes",
        arrived[0].len()
    );
    save("signatur-mail.eml", &arrived[0]);

    // The quick reply (`reply`, without a draft) carries the signature too,
    // with the logo as an inline image.
    let inbox = computer
        .core
        .folders(computer.account_id.clone())
        .await
        .expect("folders")
        .into_iter()
        .find(|folder| folder.role == FolderRole::Inbox)
        .expect("inbox")
        .id;
    computer.core.sync(inbox.clone()).await.expect("sync");
    let thread = computer
        .core
        .threads(inbox.clone(), None, 50)
        .await
        .expect("threads")
        .rows
        .into_iter()
        .find(|row| row.subject == subject)
        .expect("the thread");
    computer
        .core
        .reply(inbox, thread.thread_id, "Danke, ist angekommen.".into())
        .await
        .expect("reply");
    let reply_subject = format!("Re: {subject}");
    let mut response = Vec::new();
    for _ in 0..40 {
        response = at_server("INBOX", &reply_subject).await;
        if !response.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(response.len(), 1, "the reply");
    let source = String::from_utf8_lossy(&response[0]);
    assert!(source.contains("multipart/related"), "{source}");
    let message = mail_parser::MessageParser::default()
        .parse(&response[0])
        .expect("parsable");
    let html = message.body_html(0).expect("HTML");
    let own = html.find("Danke, ist angekommen.").expect("own text");
    let signature_text = html.find("Bastian Henneberg").expect("signature");
    // `reply` sends the text as it comes — without a quote.
    assert!(own < signature_text, "{html}");
    assert_eq!(html.matches("data-rustymail-signatur").count(), 1, "{html}");
    let logo = message
        .attachments()
        .find(|part| part.content_id().is_some())
        .expect("Logo");
    assert_eq!(logo.decoded().as_ref(), LOGO);
    save("signatur-schnellantwort.eml", &response[0]);
}
