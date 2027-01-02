//! The core of the mail client: everything except rendering.
//!
//! Three front ends hang off it — the desktop app (links this crate
//! directly), SwiftUI on iOS and Compose on Android (via `bindings/mail-ffi`).
//! What lives here must be the same on all three; what differs per platform
//! belongs in a shell: credentials (`Keyring`), rendering of the message
//! body, notifications, file picking.
//!
//! This app stands on its own. It has nothing to do with `peppermint/mailbox` —
//! that package stays where it is and keeps serving the online products. Here
//! there is no middle column, no assignment and no toolbar from a
//! foreign system.
//!
//! This crate builds without NDK, without Xcode and without JVM. That is
//! deliberate and should stay so: it is the difference between "I can check
//! the logic" and "I find out after a 15-minute cloud build whether it is right".

pub mod account;
mod account_sync;
mod answered;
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
pub mod empty_trash;
pub mod error;
pub mod event;
mod fill_in;
mod gaps;
pub mod info;
mod job_queue;
pub mod keyring;
mod language;
pub mod login;
pub mod loopback;
mod new_mail;
pub mod push;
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
mod unread;
mod watcher;
mod year_folder;

pub use account::{
    AccountArea, AccountChange, AccountSettings, AuthMethod, ConnectionSettings, MailProtocol,
    NewAccount, TlsMode,
};
pub use assistant::{
    AssistantAction, AssistantError, AssistantResult, AssistantSource, AssistantState,
    FolderSuggestion, OllamaAddressInfo, SubscriptionDetection, SubscriptionLogin, Tone,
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
    BlockKind, ComposeBlock, ComposeDocument, ComposeImage, DiffKind, DiffPiece, EmbeddedImage,
    FontSize, InlineImage, Insertion, Run, TextAlign, TextStyle, text_diff,
};
pub use core::{Core, CoreConfig};
pub use draft::{Draft, DraftContent};
pub use drag::{MoveReceipt, PreviousSnooze, folder_for_role, folder_info_for_role};
pub use empty_trash::{EmptiedTrash, TrashContents};
pub use error::core_error_text;
pub use error::{CoreError, Result};
pub use event::{Event, EventListener, NewMessage, RefusedMoves};
pub use info::*;
pub use keyring::Keyring;
pub use language::{Language, language, set_language};
pub use login::{BrowserLogin, LoginResult};
pub use loopback::LoopbackListener;
pub use push::{PushOutcome, PushServer, PushTarget};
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
pub use year_folder::MessageYear;

/// The fixed filter for every logger of a shell — see
/// `mail_proto::logging`. Here, so that no shell has to know mail-proto
/// itself.
pub use mail_proto::logging::{VERBOSE_TARGETS, log_allowed};

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();
