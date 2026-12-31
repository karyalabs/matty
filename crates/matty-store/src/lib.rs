//! SQLite cache for Matty: schema, migrations and typed queries.
//!
//! Only the sync engine writes here, and the main thread never opens the
//! database (PLAN §6.2, §6.5). Plain Rust: this crate must never depend on GPUI.

pub mod bookmarks;
pub mod demo;
pub mod evict;
pub mod media;
mod migrations;
mod open;
pub mod outbox;
pub mod posts;
pub mod search_index;
pub mod sidebar;
mod sidebar_cache;
pub mod unsent;

pub use migrations::{LATEST_VERSION, schema_version};
pub use open::{BUSY_TIMEOUT, Store, account_key, forget, is_account_key, path_for_key};

/// Why the store could not be opened or used.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// SQLite reported an error.
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// The database directory could not be created.
    #[error("could not create the database folder: {0}")]
    Io(#[from] std::io::Error),
    /// The file was written by a newer Matty, whose schema this one cannot read.
    #[error("the database is at schema version {found}, newer than this Matty's {supported}")]
    TooNew {
        /// The version in the file.
        found: i64,
        /// The newest version this build knows.
        supported: i64,
    },
}

impl StoreError {
    /// Whether another connection held the database: trying again helps.
    pub fn is_locked(&self) -> bool {
        matches!(self, Self::Sqlite(rusqlite::Error::SqliteFailure(error, _))
            if matches!(error.code, rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked))
    }

    /// Whether the database, or a part of it, may be damaged. SQLite seldom
    /// says so outright: a full-text index whose own tables are wrong
    /// also fails a constraint, or gives the error for everything else.
    pub fn may_be_damage(&self) -> bool {
        matches!(self, Self::Sqlite(rusqlite::Error::SqliteFailure(error, _))
        if matches!(
            error.code,
            rusqlite::ErrorCode::DatabaseCorrupt
                | rusqlite::ErrorCode::ConstraintViolation
                | rusqlite::ErrorCode::Unknown
        ))
    }
}

/// Store results.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// Serializes a value the server sent so it can be read back later.
fn json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".to_owned())
}
