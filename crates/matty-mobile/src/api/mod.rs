//! What Dart sees: signing in to an [`account`], [`actions`] it can call, what
//! the user can change about themselves ([`you`]), slash [`commands`],
//! [`suggestions`] while they type, [`attachments`], what [`integrations`] ask,
//! and the [`rows`] it draws.

pub mod account;
pub mod actions;
pub mod attachments;
pub mod commands;
pub mod integrations;
pub mod rows;
pub mod suggestions;
pub mod you;
