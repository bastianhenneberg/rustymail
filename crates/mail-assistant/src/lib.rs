//! What the mailbox assistant receives and what it returns.
//!
//! A mail (more precisely: a thread) goes in, a [`Suggestion`] in a fixed
//! shape comes out. This crate knows **no** model and no provider: it builds
//! the instructions ([`request`]), describes the required shape as a JSON
//! schema ([`schema`]) and validates every response ([`validate`]), no
//! matter where it comes from — Anthropic, a local Ollama or later a
//! nanohive server. How a source hands the schema to the model is up to
//! that source.
//!
//! No network, no core, no database: nanohive should be able to depend on it
//! the way it does on `mail-fetcher` today.
//!
//! What a mail cannot order the model to do: there are no tools and no
//! recipients in the shape. A folder only counts if it is in the list passed
//! in. An injected instruction produces at most a bad suggestion, and a
//! human sees that.

mod mail_kind;
mod markdown;
mod request;
mod schema;
mod shape;
mod validation;
mod year_archive;

pub use markdown::plain_text;
pub use request::{MAX_MAIL_TEXT_CHARS, MAX_OWN_TEXT_CHARS, Request, request};
pub use schema::{NO_FOLDER, schema};
pub use shape::{Action, ActionKind, Appointment, MailContent, Message, Suggestion, Task, Tone};
pub use validation::{MAX_REPLY_BYTES, MAX_SUMMARY_CHARS, ShapeError, sanitize, validate};
pub use request::year as utc_year;
pub use year_archive::{YearArchive, is_year_name};
