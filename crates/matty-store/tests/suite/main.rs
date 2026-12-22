//! The store over real SQLite files.
//!
//! One binary for the crate, since each one links everything again. Add a
//! test file here and name it below; run one with
//! `cargo test -p matty-store --test suite <file>::`.
#![allow(clippy::unwrap_used)] // Test helpers unwrap like the tests do.

mod demo;
mod evict;
mod forget;
mod media;
mod posts;
mod schema;
mod sidebar;
mod upgrade;
mod write_lock;
