//! The sync engine: merges REST responses and WebSocket events into the store
//! and publishes immutable snapshots and typed change sets for the views.
//!
//! It is the only writer to `matty-store` (PLAN §6.4). Plain Rust: this crate
//! must never depend on GPUI.
//!
//! The engine runs on its own thread with a single-threaded tokio runtime
//! (option A of PLAN §6.2). The app holds a [`SyncHandle`]: it sends
//! [`Command`]s and receives [`ChangeSet`]s over channels that work on any
//! executor, so the UI never touches the runtime, the database, or a lock the
//! sync thread holds.

pub mod acknowledgements;
mod apps;
pub mod attachments;
pub mod authors;
mod bookmarks;
mod bridge;
mod change;
mod commands;
pub mod deeplink;
pub mod dialogs;
mod download;
mod engine;
pub mod ephemeral;
mod events;
pub mod forward;
pub mod groups;
pub mod invites;
pub mod io;
pub mod joins;
pub mod links;
mod load;
pub mod mentions;
mod muted;
#[cfg(not(target_family = "wasm"))]
mod netwatch;
mod outbox;
mod presence;
mod priority;
mod request;
pub mod search_terms;
pub mod sections;
pub mod slash;
mod typing;
#[cfg(not(target_family = "wasm"))]
mod wake;
#[cfg(target_family = "wasm")]
mod web;

pub use apps::{AppAnswer, AppCommand, DIALOG_URL as APP_DIALOG_URL, DYNAMIC as APP_LOOKUP_SOURCE};
pub use bookmarks::{BookmarkCommand, MAX_BOOKMARK_NAME, MAX_BOOKMARKS, bookmark_link};
pub use bridge::{SyncHandle, spawn, spawn_at, spawn_demo};
pub use change::{
    Answered, Arrived, ChangeSet, CommandError, Connection, DownloadState, ImageSize, Integrations,
    LinkAnswer, LinkQuery, Listing, POSTS_WINDOW, Picture, Reacted, UploadState,
};
pub use commands::LISTING_PAGE;
pub use engine::Command;
/// Where an account's database lives.
pub use matty_store::default_path as database_path;
/// Deletes an account's database and media cache after sign out.
pub use matty_store::forget as forget_account;
/// Where an account's media cache lives.
pub use matty_store::media::default_dir as media_dir;
pub use matty_store::outbox::Outgoing;
/// Where an account's copies of files attached while offline live.
pub use matty_store::outbox::copies_dir as outbox_dir;
pub use matty_store::posts::ThreadSummary;
/// The snapshot types change sets carry, so the app needs no store crate.
pub use matty_store::sidebar::{
    SidebarChannel, SidebarSection, TeamWithUnreads, Unreads, total_unreads,
};
/// The key that names one account's files, and where those files live
/// for a saved key (#206).
pub use matty_store::{
    account_key, is_account_key, media::dir_for_key as media_dir_for_key,
    path_for_key as database_path_for_key,
};
pub use request::{GroupChange, IntegrationChange, Request};
