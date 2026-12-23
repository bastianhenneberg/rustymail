//! Der Kern des Mail-Clients: alles außer der Darstellung.
//!
//! Drei Oberflächen hängen daran — die Desktop-App (linkt diese Kiste
//! direkt), SwiftUI auf iOS und Compose auf Android (über `bindings/mail-ffi`).
//! Was hier liegt, muss auf allen drei gleich sein; was sich pro Plattform
//! unterscheidet, gehört in eine Hülle: Zugangsdaten (`Tresor`), die
//! Darstellung des Textkörpers, Benachrichtigungen, Dateiauswahl.
//!
//! Diese App steht für sich. Sie hat nichts mit `peppermint/mailbox` zu tun —
//! das Paket bleibt, wo es ist, und bedient die Online-Produkte weiter. Hier
//! gibt es keine Mitte, keine Zuweisung und keine Werkzeugleiste aus einem
//! fremden System.
//!
//! Diese Kiste baut ohne NDK, ohne Xcode und ohne JVM. Das ist Absicht und
//! soll so bleiben: Es ist der Unterschied zwischen „ich kann die Logik
//! prüfen" und „ich erfahre nach 15 Minuten Cloud-Build, ob sie stimmt".

pub mod account;
pub mod assistant;
pub mod attachment;
mod attachment_check;
mod backfill;
pub mod body;
pub mod compose;
pub mod compose_document;
pub mod core;
mod correspondents;
pub mod document;
pub mod draft;
pub mod drag;
pub mod error;
pub mod event;
pub mod info;
pub mod keyring;
pub mod login;
pub mod loopback;
mod new_mail;
pub mod registration;
pub mod remote_content;
pub mod search;
mod sender_avatar;
mod sending;
pub mod signature;
pub mod snooze;
mod sort_order;
mod sync;
pub mod thread;
mod watcher;

pub use account::{
    AccountChange, AccountSettings, AuthMethod, ConnectionSettings, MailProtocol, NewAccount,
    TlsMode,
};
pub use assistant::{
    AssistantAction, AssistantError, AssistantResult, AssistantSource, AssistantState,
    FolderSuggestion, OllamaAddressInfo, SubscriptionDetection, SubscriptionLogin,
    assistant_error_text,
};
#[cfg(feature = "test-support")]
pub use assistant::{TEST_BUILD_CLAUDE, TEST_BUILD_SEARCH_PATH};
pub use attachment::AttachmentContent;
pub use backfill::BackfillResult;
pub use compose::{
    ComposeKind, ComposeTemplate, DraftFile, MAX_ATTACHMENTS, OutgoingMail, Quote,
    addresses_as_field, guess_media_type, read_addresses,
};
pub use compose_document::{
    BlockKind, ComposeBlock, ComposeDocument, ComposeImage, EmbeddedImage, FontSize, InlineImage,
    Insertion, Run, TextAlign, TextStyle,
};
pub use core::{Core, CoreConfig};
pub use draft::{Draft, DraftContent};
pub use drag::{MoveReceipt, folder_for_role, folder_info_for_role};
pub use error::{CoreError, Result};
pub use event::{Event, EventListener, NewMessage};
pub use info::*;
pub use keyring::Keyring;
pub use login::{BrowserLogin, LoginResult};
pub use loopback::LoopbackListener;
pub use registration::Provider;
pub use remote_content::{RemoteContentPermission, RemoteContentState};
pub use sender_avatar::{SenderAvatar, sender_avatar};
#[cfg(feature = "test-support")]
pub use sending::{SendStage, schedule_crash};
pub use signature::{
    SIGNATURE_IMAGE_MAX, SIGNATURE_IMAGE_PIXELS_MAX, Signature, SignatureImage, SignatureKind,
};
pub use sort_order::{ListFilter, SortOrder};
pub use thread::QuoteFold;
pub use watcher::Watch;

/// Der feste Filter für jeden Logger einer Hülle — siehe
/// `mail_proto::protokoll`. Hier, damit keine Hülle mail-proto selbst kennen
/// muss.
pub use mail_proto::logging::{VERBOSE_TARGETS, log_allowed};

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();
