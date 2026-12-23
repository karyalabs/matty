//! The bridge between Matty's core and the Flutter phone app in
//! `apps/mobile`. How it works, and how to add to it: `docs/mobile.md`.
//!
//! - [`api`] is everything Dart sees. `scripts/mobile bridge` reads it and
//!   writes the Dart code in `apps/mobile/lib/src/rust` and `frb_generated`
//!   here. Only public types and functions belong there.
//! - `session` keeps the open workspace and turns what the sync engine
//!   reports into rows.
//! - `text` turns message Markdown into blocks and spans.

pub mod api;
mod session;
mod text;

#[cfg(test)]
mod tests;

// Written by `scripts/mobile bridge`, never by hand.
#[allow(clippy::all, clippy::unwrap_used, missing_docs, unsafe_code)]
#[rustfmt::skip]
mod frb_generated;
