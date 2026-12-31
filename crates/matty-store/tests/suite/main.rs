//! The store over real SQLite files.
//!
//! One binary for the crate, since each one links everything again. Add a
//! test file here and name it below; run one with
//! `cargo test -p matty-store --test suite <file>::`.
#![allow(clippy::unwrap_used)] // Test helpers unwrap like the tests do.

mod damaged;
mod demo;
mod evict;
mod forget;
mod media;
mod outbox;
mod posts;
mod schema;
mod search_index;
mod sidebar;
mod upgrade;
mod write_lock;

/// How many rows `table` has.
fn count(conn: &rusqlite::Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}
