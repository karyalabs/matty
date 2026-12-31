//! Numbered SQL migrations, applied in order inside a transaction and recorded
//! in `schema_version`.

use rusqlite::{Connection, OptionalExtension as _, TransactionBehavior};

use crate::{Result, StoreError};

/// Every migration, in order. Migration `n` (1-based) moves the schema from
/// version `n - 1` to `n`. Never edit a migration once it has shipped; add a
/// new one.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_initial.sql"),
    include_str!("../migrations/0002_media.sql"),
    include_str!("../migrations/0003_post_threads.sql"),
    include_str!("../migrations/0004_outbox_local_files.sql"),
    include_str!("../migrations/0005_channel_bookmarks.sql"),
    include_str!("../migrations/0006_outbox_priority.sql"),
    include_str!("../migrations/0007_outbox_kind.sql"),
    include_str!("../migrations/0008_post_remote.sql"),
    include_str!("../migrations/0009_optimistic_posts.sql"),
    include_str!("../migrations/0010_perf_indexes.sql"),
    include_str!("../migrations/0011_pinned_index.sql"),
];

/// The schema every migration together leaves, for a new database: running
/// them one by one takes more than twice as long, and the web app starts
/// with an empty database at each launch. Written by the test
/// `a_new_database_gets_the_schema_the_migrations_leave`, which also fails
/// when a new migration is missing from it.
const SCHEMA: &str = include_str!("../migrations/schema.sql");

/// The schema version a fresh database migrates to.
pub const LATEST_VERSION: i64 = MIGRATIONS.len() as i64;

/// The schema version recorded in `conn`; 0 for an empty database.
pub fn schema_version(conn: &Connection) -> Result<i64> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_version')",
        [],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(0);
    }
    let version = conn
        .query_row("SELECT version FROM schema_version", [], |row| row.get(0))
        .optional()?;
    Ok(version.unwrap_or(0))
}

/// Fails with [`StoreError::MissingTable`] when a table of [`SCHEMA`] is not
/// in `conn`: the file says it is at the newest version, and every query on
/// that table would fail from here on.
fn has_every_table(conn: &Connection) -> Result<()> {
    let found: std::collections::HashSet<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for table in tables(SCHEMA) {
        if !found.contains(table) {
            return Err(StoreError::MissingTable(table.to_owned()));
        }
    }
    Ok(())
}

/// The names of the tables `schema` makes. A table a migration renamed has
/// its name in quotes there.
fn tables(schema: &str) -> impl Iterator<Item = &str> {
    schema
        .lines()
        .filter_map(|line| line.strip_prefix("CREATE TABLE "))
        .filter_map(|rest| match rest.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next(),
            None => rest.split([' ', '(']).next(),
        })
}

/// Brings `conn` up to `target`. All pending migrations run in one write
/// transaction, taken before the version is read, so two connections opening
/// the same new file cannot both apply them.
pub(crate) fn migrate_to(conn: &mut Connection, target: i64) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL) STRICT",
    )?;
    let current = schema_version(&tx)?;
    if current > LATEST_VERSION {
        return Err(StoreError::TooNew {
            found: current,
            supported: LATEST_VERSION,
        });
    }
    if current >= target {
        if current == LATEST_VERSION {
            has_every_table(&tx)?;
        }
        return Ok(());
    }
    if current == 0 && target == LATEST_VERSION {
        tx.execute_batch(SCHEMA)?;
    } else {
        for sql in &MIGRATIONS[current as usize..target as usize] {
            tx.execute_batch(sql)?;
        }
    }
    tx.execute("DELETE FROM schema_version", [])?;
    tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [target])?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read with its quotes, a renamed table would be missing from every
    /// healthy database, and each would be put aside at every start.
    #[test]
    fn a_renamed_table_is_known_by_its_name() {
        let schema = "CREATE TABLE posts (id TEXT);\nCREATE TABLE \"kept posts\" (id TEXT);\n\
                      CREATE TABLE \"drafts\"(id TEXT);\nCREATE INDEX i ON posts (id);";
        assert_eq!(
            tables(schema).collect::<Vec<_>>(),
            ["posts", "kept posts", "drafts"]
        );
        assert!(tables(SCHEMA).any(|table| table == "outbox"));
    }
}
