//! Opening a database: where it lives, connection settings and migration.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use matty_model::sidebar::{TeamWithUnreads, UnreadMode};
use rusqlite::config::DbConfig;
use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::Result;
use crate::migrations::{LATEST_VERSION, migrate_to};
use crate::sidebar::{MutedMentions, SidebarAndClosed};
use crate::sidebar_cache::SidebarCache;

/// How long a connection waits for another's write lock before failing.
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// One account's cache: a SQLite connection with Matty's settings applied and
/// the schema at [`LATEST_VERSION`].
#[derive(Debug)]
pub struct Store {
    conn: Connection,
    sidebars: RefCell<SidebarCache>,
}

impl Store {
    /// Opens or creates the database at `path`, creating its folder, and
    /// migrates it to the latest schema.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let store = Self::setup(Connection::open(path)?, LATEST_VERSION)?;
        // Tidying up only: the store opens whatever comes of it.
        crate::outbox::drop_stray_copies(&store.conn, path, crate::outbox::STRAY_AFTER).ok();
        Ok(store)
    }

    /// [`Store::open`], but a file that is not a database any more (see
    /// [`StoreError::is_damaged`](crate::StoreError::is_damaged)) is moved to
    /// [`damaged_copy`] and a new one begun in its place, so that one bad
    /// file does not leave the account without a cache at every start. The
    /// messages waiting to be sent and the drafts come along when they can
    /// still be read. Any other failure, such as a database another process
    /// holds, is returned and the file stays where it is.
    pub fn open_or_rebuild(path: &Path) -> Result<(Self, Option<Rebuilt>)> {
        let damage = match Self::open(path) {
            Ok(store) => return Ok((store, None)),
            Err(error) if error.is_damaged() => error,
            Err(error) => return Err(error),
        };
        let kept_as = damaged_copy(path);
        if move_aside(path, &kept_as).is_err() {
            return Err(damage);
        }
        let store = Self::open(path)?;
        let (sends, drafts) = salvage(&store.conn, &kept_as).unwrap_or((0, 0));
        let rebuilt = Rebuilt {
            why: damage.to_string(),
            kept_as,
            sends,
            drafts,
        };
        Ok((store, Some(rebuilt)))
    }

    /// A private database in memory, for tests.
    pub fn open_in_memory() -> Result<Self> {
        Self::setup(Connection::open_in_memory()?, LATEST_VERSION)
    }

    /// A database in memory holding a copy of `snapshot`, the bytes of a
    /// database file, migrated to the latest schema. The web demo opens its
    /// sample workspace this way.
    pub fn open_snapshot(snapshot: &[u8]) -> Result<Self> {
        let mut bytes = snapshot.to_vec();
        // A WAL file's header (bytes 18 and 19 = 2) asks for a -wal file
        // that memory does not have; its pages are all in the main file
        // once closed, so read it as a rollback-journal one.
        if bytes.get(18..20) == Some(&[2, 2]) {
            bytes[18] = 1;
            bytes[19] = 1;
        }
        let mut conn = Connection::open_in_memory()?;
        conn.deserialize_read_exact(rusqlite::MAIN_DB, bytes.as_slice(), bytes.len(), false)?;
        Self::setup(conn, LATEST_VERSION)
    }

    /// Opens `path` migrated only to `version`, for upgrade tests.
    #[doc(hidden)]
    pub fn open_at_version(path: &Path, version: i64) -> Result<Self> {
        Self::setup(Connection::open(path)?, version)
    }

    fn setup(mut conn: Connection, version: i64) -> Result<Self> {
        // Set first, so a connection that finds the file locked waits.
        conn.busy_timeout(BUSY_TIMEOUT)?;
        // SQLite otherwise plans some statements around the values bound to
        // them, and compiles those again each time they leave the cache: about
        // thirty of ours, which come out the same either way. It has to be on
        // before the first is prepared.
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG, true)?;
        // WAL lets readers proceed while the sync engine writes. In-memory
        // databases answer "memory", which is fine.
        retry_busy(|| conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())))?;
        // Four megabytes of pages for each signed-in server. A page that is not
        // among them comes from the system's own file cache, so a larger one
        // mostly keeps a second copy.
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA synchronous = NORMAL;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -4000;",
        )?;
        migrate_to(&mut conn, version)?;
        // rusqlite keeps 16, and one new post runs more than that: each was
        // compiled again for the next post.
        conn.set_prepared_statement_cache_capacity(128);
        let sidebars = RefCell::new(SidebarCache::new(&mut conn)?);
        Ok(Self { conn, sidebars })
    }

    /// The underlying connection.
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// The underlying connection, for transactions.
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// What [`sidebar_and_closed`](crate::sidebar::sidebar_and_closed)
    /// answers, reading only the channels that changed since the last call.
    pub fn sidebar_and_closed(
        &self,
        team_id: &str,
        user_id: &str,
        mode: UnreadMode,
    ) -> Result<SidebarAndClosed> {
        let mut sidebars = self.sidebars.borrow_mut();
        sidebars.sidebar_and_closed(&self.conn, team_id, user_id, mode)
    }

    /// What [`teams_with_unreads`](crate::sidebar::teams_with_unreads)
    /// answers, read as [`Store::sidebar_and_closed`] is.
    pub fn teams_with_unreads(
        &self,
        user_id: &str,
        mode: UnreadMode,
    ) -> Result<Vec<TeamWithUnreads>> {
        let mut sidebars = self.sidebars.borrow_mut();
        sidebars.teams_with_unreads(&self.conn, user_id, mode)
    }

    /// The channels the user muted, by their membership or their category,
    /// that have unread mentions, read as [`Store::sidebar_and_closed`] is.
    pub fn muted_mentions(&self, user_id: &str, mode: UnreadMode) -> Result<Vec<MutedMentions>> {
        let mut sidebars = self.sidebars.borrow_mut();
        sidebars.muted_mentions(&self.conn, user_id, mode)
    }

    /// A transaction that takes the write lock as it begins, waiting up to
    /// [`BUSY_TIMEOUT`] for another connection to let go of it.
    ///
    /// rusqlite's default transaction asks for the lock only at its first
    /// write. If another connection wrote to the file after this one first
    /// read, SQLite answers that write with "database is locked" at once,
    /// without waiting, and the whole batch is lost. With two engines over
    /// one database, that dropped nearly every new post (#929).
    pub fn write(&mut self) -> Result<Transaction<'_>> {
        Ok(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?)
    }
}

/// What [`Store::open_or_rebuild`] did about a damaged file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rebuilt {
    /// Why the file would not open.
    pub why: String,
    /// Where the damaged file is now.
    pub kept_as: PathBuf,
    /// Messages waiting to be sent that were carried into the new database.
    pub sends: usize,
    /// Drafts carried into the new database.
    pub drafts: usize,
}

/// Where [`Store::open_or_rebuild`] keeps the damaged file it found at
/// `database`: beside it, one at a time, until sign out.
pub fn damaged_copy(database: &Path) -> PathBuf {
    with_suffix(database, ".damaged")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(suffix);
    PathBuf::from(path)
}

/// Moves the database at `path` to `aside`, with its `-wal` file: SQLite
/// would read one left behind into the new database. An older `aside` goes.
fn move_aside(path: &Path, aside: &Path) -> std::io::Result<()> {
    let gone = |result: std::io::Result<()>| match result {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    };
    for suffix in ["-wal", "-shm", "-journal"] {
        gone(std::fs::remove_file(with_suffix(aside, suffix)))?;
    }
    std::fs::rename(path, aside)?;
    let moved = gone(std::fs::rename(
        with_suffix(path, "-wal"),
        with_suffix(aside, "-wal"),
    ))
    .or_else(|_| gone(std::fs::remove_file(with_suffix(path, "-wal"))));
    // The index of the `-wal` file; SQLite writes it again.
    let moved = moved.and(gone(std::fs::remove_file(with_suffix(path, "-shm"))));
    if moved.is_err() {
        // Not with a stranger's `-wal`: as it was, then.
        let _ = std::fs::rename(aside, path);
    }
    moved
}

/// Copies what only this computer has, the messages waiting to be sent and
/// the drafts, from the damaged database at `aside` into `conn`; returns how
/// many of each. Whole or not at all, and only from a file of this schema.
fn salvage(conn: &Connection, aside: &Path) -> Result<(usize, usize)> {
    conn.execute(
        "ATTACH DATABASE ?1 AS damaged",
        [aside.to_string_lossy().as_ref()],
    )?;
    let copied = (|| -> Result<(usize, usize)> {
        let version: i64 =
            conn.query_row("SELECT version FROM damaged.schema_version", [], |row| {
                row.get(0)
            })?;
        if version != LATEST_VERSION {
            return Ok((0, 0));
        }
        let tx = conn.unchecked_transaction()?;
        let sends = copy_rows(&tx, "outbox", "1 ORDER BY seq")?;
        // Each one's row in the channel.
        copy_rows(
            &tx,
            "posts",
            "id IN (SELECT pending_post_id FROM damaged.outbox)",
        )?;
        let drafts = copy_rows(&tx, "drafts", "1")?;
        tx.commit()?;
        Ok((sends, drafts))
    })();
    let detached = conn.execute("DETACH DATABASE damaged", []);
    let copied = copied?;
    detached?;
    Ok(copied)
}

/// Copies the rows of `damaged.<table>` that match `filter` into `table`,
/// column by column; none when the two do not have the same columns.
fn copy_rows(conn: &Connection, table: &str, filter: &str) -> Result<usize> {
    let columns = |schema: &str| -> Result<Vec<String>> {
        Ok(conn
            .prepare("SELECT name FROM pragma_table_info(?1, ?2)")?
            .query_map([table, schema], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    };
    let names = columns("main")?;
    if names.is_empty() || names != columns("damaged")? {
        return Ok(0);
    }
    let names = names.join(", ");
    Ok(conn.execute(
        &format!(
            "INSERT OR IGNORE INTO main.{table} ({names})
             SELECT {names} FROM damaged.{table} WHERE {filter}"
        ),
        [],
    )?)
}

/// Runs `step` until it stops reporting SQLITE_BUSY, for at most
/// [`BUSY_TIMEOUT`]. Switching to WAL needs an exclusive lock and SQLite
/// answers it with BUSY at once, without calling the busy handler, when
/// another connection is opening or migrating the same new file.
fn retry_busy<T>(mut step: impl FnMut() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    let deadline = web_time::Instant::now() + BUSY_TIMEOUT;
    loop {
        match step() {
            Err(rusqlite::Error::SqliteFailure(error, _))
                if error.code == rusqlite::ErrorCode::DatabaseBusy
                    && web_time::Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            result => return result,
        }
    }
}

/// The name that keys one account's files: its database, media folder and
/// saved server entry (#206). It is the server's host, port and path made safe
/// for a file name, then the user id: `https://Chat.Example.com:8065/team/`
/// and user `abc` give `chat.example.com_8065_team-abc`.
pub fn account_key(server: &url::Url, user_id: &str) -> String {
    let mut place = server.host_str().unwrap_or("server").to_ascii_lowercase();
    if let Some(port) = server.port() {
        place.push('_');
        place.push_str(&port.to_string());
    }
    let path = server.path().trim_matches('/');
    if !path.is_empty() {
        place.push('_');
        place.push_str(path);
    }
    // Dots only ever come from the host, which cannot hold "..".
    let safe = |text: &str, keep: &[char]| -> String {
        text.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || keep.contains(&c) {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    let place = place.replace("..", "_");
    format!("{}-{}", safe(&place, &['.', '-']), safe(user_id, &[]))
}

/// Deletes an account's cache after sign out (#160): the database with its
/// `-wal` and `-shm` files, a damaged one kept by
/// [`Store::open_or_rebuild`], and the media folder. Files already gone are
/// fine; the first other failure is returned after trying the rest.
pub fn forget(database: &Path, media: Option<&Path>) -> std::io::Result<()> {
    let mut first = None;
    let mut note = |result: std::io::Result<()>| {
        if let Err(error) = result
            && error.kind() != std::io::ErrorKind::NotFound
        {
            first.get_or_insert(error);
        }
    };
    for database in [database, &damaged_copy(database)] {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            note(std::fs::remove_file(with_suffix(database, suffix)));
        }
    }
    if let Some(media) = media {
        note(std::fs::remove_dir_all(media));
    }
    first.map_or(Ok(()), Err)
}

/// Whether `key` could have come from [`account_key`]: letters, digits,
/// `.`, `-` and `_`, and never `..`. A key read back from a settings file
/// is checked before it names a file Matty may delete.
pub fn is_account_key(key: &str) -> bool {
    !key.is_empty()
        && !key.contains("..")
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Where the database for the account `key` lives:
/// `<app data>/Matty/accounts/<key>.sqlite`; `None` for a key [`account_key`] could not have made.
pub fn path_for_key(key: &str) -> Option<PathBuf> {
    if !is_account_key(key) {
        return None;
    }
    dirs::data_local_dir().map(|dir| {
        dir.join("Matty")
            .join("accounts")
            .join(format!("{key}.sqlite"))
    })
}
