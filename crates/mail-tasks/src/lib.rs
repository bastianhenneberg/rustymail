//! The tasks of the Wabe for RustyMail.
//!
//! The Wabe is the one local store for tasks; RustyMail keeps none of its own.
//! This crate speaks to it over its socket (`docs/protocol.md` of the Wabe,
//! section "Records"). It draws nothing and knows neither GPUI nor `mail-core`.
//!
//! Every call blocks, with a time limit. The app calls from a thread of its
//! own, never from the one that draws.
//!
//! The socket path is always an argument. In a test build a path outside the
//! temporary directory is refused (`link::guard`): a test must never reach the
//! Wabe of the person who runs it.

#![forbid(unsafe_code)]

pub mod area;
#[cfg(unix)]
pub mod board;
pub mod capabilities;
#[cfg(all(unix, any(test, feature = "test-support")))]
pub mod fake;
#[cfg(unix)]
mod interim;
#[cfg(unix)]
pub mod labels;
#[cfg(unix)]
pub mod link;
#[cfg(unix)]
pub mod session;
#[cfg(unix)]
pub mod state;
#[cfg(unix)]
pub mod worker;

pub use area::{AreaFilter, Purpose};
#[cfg(unix)]
pub use board::{SpaceState, TaskBoard, TaskList};
pub use capabilities::Capabilities;
#[cfg(unix)]
pub use link::{EventStream, LinkError, Notice, WabeLink};
#[cfg(unix)]
pub use session::{TaskChange, TaskOrder, TaskSession};
#[cfg(unix)]
pub use state::TaskState;
#[cfg(unix)]
pub use wabe_core::records::{Part, TaskView};
#[cfg(unix)]
pub use worker::{Request, TaskWorker, Update};
