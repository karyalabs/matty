//! Opening a database: where it lives, connection settings and migration.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use matty_model::sidebar::{TeamWithUnreads, UnreadMode};
use rusqlite::config::DbConfig;
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};

use crate::Result;
use crate::migrations::{LATEST_VERSION, migrate_to};
use crate::sidebar::{MutedMentions, SidebarAndClosed};
use crate::sidebar_cache::SidebarCache;

/// How long a connection waits for another's write lock before failing.
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// How long to wait for another Matty that rebuilds the same damaged file. On
/// a slow disk that takes longer than any write, and without it there is no
/// cache to open.
const REBUILD_TIMEOUT: Duration = Duration::from_secs(30);

/// One account's cache: a SQLite connection with Matty's settings applied and
/// the schema at [`LATEST_VERSION`].
#[derive(Debug)]
pub struct Store {
    conn: Connection,
    sidebars: RefCell<SidebarCache>,
    /// Where it was opened; `None` in memory.
    path: Option<PathBuf>,
}

impl Store {
    /// Opens or creates the database at `path`, creating its folder, and
    /// migrates it to the latest schema.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut store = Self::setup(Connection::open(path)?, LATEST_VERSION)?;
        store.path = Some(path.to_owned());
        // Tidying up only: the store opens whatever comes of it.
        crate::outbox::drop_stray_copies(&store.conn, path, crate::outbox::STRAY_AFTER).ok();
        Ok(store)
    }

    /// Makes the database that takes the place of the damaged one at `path`,
    /// at [`rebuilding`], with what can still be read from it.
    fn rebuild_beside(path: &Path) -> Result<Carried> {
        let new = rebuilding(path);
        // What an earlier try did not finish.
        for suffix in SQLITE_FILES {
            gone(std::fs::remove_file(with_suffix(&new, suffix)))?;
        }
        let store = Self::setup(Connection::open(&new)?, LATEST_VERSION)?;
        let carried = salvage(&store.conn, path);
        // All of it into the one file, which is what moves.
        store
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        store.conn.close().map_err(|(_, error)| error)?;
        Ok(carried)
    }

    /// [`Store::open`], but a file that is not a database any more (see
    /// [`StoreError::is_damaged`](crate::StoreError::is_damaged)) is moved
    /// aside, the first to [`damaged_copy`], and a new one begun in its
    /// place, so that one bad file does not leave the account without a
    /// cache at every start. What only this computer has comes along when it
    /// can still be read: the messages waiting to be sent, the drafts, the
    /// reads made offline and the held deletes. Any other failure, such as a
    /// database another process holds, is returned and the file stays where
    /// it is.
    ///
    /// Two Mattys over one data folder can find the same damaged file at
    /// once, so the file is opened, judged and replaced under a lock that
    /// other processes see ([`RebuildLock`]): the one that waited finds the
    /// new database. Where the lock cannot be had, nothing is moved.
    ///
    /// Opening does not read every page. One that an earlier run found
    /// damaged on its way ([`Store::note_damage`]) is read whole here, and
    /// begun again only if that finds damage too.
    pub fn open_or_rebuild(path: &Path) -> Result<(Self, Option<Rebuilt>)> {
        let opened = Self::open_and_mend(path);
        // What was met here is dealt with.
        crate::take_damage_seen();
        opened
    }

    fn open_and_mend(path: &Path) -> Result<(Self, Option<Rebuilt>)> {
        // From before the first look: a connection that has the damaged
        // file open while another Matty moves it aside goes on to write the
        // new database's `-wal` file into the copy.
        let lock = if path.is_dir() {
            None
        } else {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            RebuildLock::take(path, BUSY_TIMEOUT).ok()
        };
        if lock.is_some() {
            finish_rebuild(path)?;
        }
        // Asked before this opens it: another Matty that has the file open
        // would go on to write what is typed there into the copy.
        let suspect = lock.is_some() && suspected(path).exists() && nobody_has_open(path);
        let opened = Self::open(path).and_then(|store| {
            probe(&store.conn)?;
            Ok(store)
        });
        let damage = match opened {
            Ok(store) if suspect => match read_whole(&store.conn) {
                Ok(Some(why)) => {
                    drop(store);
                    return Self::rebuild_open(path, why);
                }
                Ok(None) => {
                    // Else it is only read whole once more.
                    let _ = std::fs::remove_file(suspected(path));
                    return Ok((store, None));
                }
                // Not known, then: looked at again the next time.
                Err(_) => return Ok((store, None)),
            },
            Ok(store) => return Ok((store, None)),
            Err(error) if error.is_damaged() && lock.is_some() => error,
            Err(error) => {
                // Another Matty has the lock, and may be rebuilding it.
                if error.is_damaged()
                    && let Ok(lock) = RebuildLock::take(path, REBUILD_TIMEOUT)
                {
                    drop(lock);
                    return Self::open_and_mend(path);
                }
                return Err(error);
            }
        };
        // The new database is whole, with all that comes along, before the
        // damaged one moves: whenever Matty is killed, the next start finds
        // either the damaged file or the new one ([`finish_rebuild`]).
        let Ok(carried) = Self::rebuild_beside(path) else {
            return Err(damage);
        };
        let Ok(kept_as) = move_aside(path) else {
            return Err(damage);
        };
        Self::open_rebuilt(path, damage.to_string(), kept_as, carried)
    }

    /// Begins again a database that opens, and in which only some pages are
    /// damaged (`why`). It is still good for most things, so it is used as
    /// it is when it cannot be replaced, or when another Matty came to it in
    /// the meantime. The next start tries again.
    fn rebuild_open(path: &Path, why: String) -> Result<(Self, Option<Rebuilt>)> {
        let before = written(path);
        let carried = Self::rebuild_beside(path);
        let as_it_was = || before == written(path) && nobody_has_open(path);
        if let Ok(carried) = carried
            && as_it_was()
            && let Ok(kept_as) = move_aside(path)
        {
            return Self::open_rebuilt(path, why, kept_as, carried);
        }
        // Should the database ever go, this must not take its place.
        for suffix in SQLITE_FILES {
            let _ = std::fs::remove_file(with_suffix(&rebuilding(path), suffix));
        }
        Ok((Self::open(path)?, None))
    }

    /// Opens the database that took the place of the one now at `kept_as`.
    fn open_rebuilt(
        path: &Path,
        why: String,
        kept_as: PathBuf,
        carried: Carried,
    ) -> Result<(Self, Option<Rebuilt>)> {
        finish_rebuild(path)?;
        let _ = std::fs::remove_file(suspected(path));
        let rebuilt = Rebuilt {
            why,
            kept_as,
            sends: carried.sends,
            drafts: carried.drafts,
            marks: carried.marks,
        };
        Ok((Self::open(path)?, Some(rebuilt)))
    }

    /// Leaves a mark beside the database when something on this thread met
    /// damage in it since this was last asked, so that the next
    /// [`Store::open_or_rebuild`] reads it whole. Whether the mark is new.
    pub fn note_damage(&self) -> Result<bool> {
        if !crate::take_damage_seen() {
            return Ok(false);
        }
        let Some(path) = &self.path else {
            return Ok(false);
        };
        let mark = suspected(path);
        if mark.exists() {
            return Ok(false);
        }
        std::fs::write(mark, [])?;
        Ok(true)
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
        Ok(Self {
            conn,
            sidebars,
            path: None,
        })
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

/// The tables every sidebar is read from. A bad page in one of them leaves
/// the app without its channels at each start.
const SIDEBAR_TABLES: [&str; 7] = [
    "teams",
    "channels",
    "channel_members",
    "categories",
    "category_channels",
    "preferences",
    "users",
];

/// Looks for damage that opening does not meet: SQLite reads a table's pages
/// only when it is asked for the table. This reads the way to the first row of
/// every table and index, and all of [`SIDEBAR_TABLES`], which are small. A bad
/// page deep in a large table, such as `posts`, is not found.
///
/// The search index (`posts_search` and what SQLite keeps for it) is left out:
/// it holds nothing of its own, and a damaged one is taken off and built again
/// by itself, which must not cost the whole cache.
///
/// Only damage is an error. Whatever else keeps a table from being read is for
/// the one who reads it.
fn probe(conn: &Connection) -> Result<()> {
    let kept: Vec<(bool, String, String)> = conn
        .prepare(
            "SELECT type = 'table', name, tbl_name FROM sqlite_schema
             WHERE type IN ('table', 'index') AND rootpage > 0
                 AND name NOT LIKE 'posts~_search%' ESCAPE '~'
                 AND tbl_name NOT LIKE 'posts~_search%' ESCAPE '~'",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let name = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
    for (is_table, item, table) in kept {
        let read = if !is_table {
            // One over some of the rows cannot be asked for like this, and is
            // passed over.
            format!(
                "SELECT 1 FROM {} INDEXED BY {} LIMIT 1",
                name(&table),
                name(&item)
            )
        } else if SIDEBAR_TABLES.contains(&item.as_str()) {
            format!("SELECT count(*) FROM {} NOT INDEXED", name(&item))
        } else {
            format!("SELECT 1 FROM {} NOT INDEXED LIMIT 1", name(&item))
        };
        match conn
            .query_row(&read, [], |_| Ok(()))
            .map_err(crate::StoreError::from)
        {
            Err(error) if error.is_damaged() => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// Reads every page of every table and index, which takes seconds for a large
/// cache, and says what is wrong with one that is damaged. The search
/// index does not count, as in [`probe`]: it is taken off when nothing else is
/// wrong, and the engine builds it again.
fn read_whole(conn: &Connection) -> Result<Option<String>> {
    let check = |of: &str| -> Result<Vec<String>> {
        let said: rusqlite::Result<Vec<String>> = conn
            .prepare(&format!("PRAGMA integrity_check({of})"))
            .and_then(|mut check| check.query_map([], |row| row.get(0))?.collect());
        match said.map_err(crate::StoreError::from) {
            Err(error) if error.is_damaged() => Ok(vec![error.to_string()]),
            Err(error) => Err(error),
            // One answer can hold many lines, with a title.
            Ok(said) => Ok(said
                .iter()
                .flat_map(|said| said.lines())
                .filter(|line| *line != "ok" && !line.starts_with("***"))
                .map(str::to_owned)
                .collect()),
        }
    };
    // Pages that belong to nothing are lost room, which harms nothing.
    let harmful = |line: &String| !line.ends_with(": never used");
    let wrong = check("100000")?;
    if !wrong.iter().any(harmful) {
        return Ok(None);
    }
    // To take the index off is to write, which must not go by a damaged list of
    // free pages or of tables: what can be read now could not be then.
    let of_free_pages = |line: &String| line.to_ascii_lowercase().contains("freelist");
    let of_tables = check("sqlite_schema")?;
    let basic = wrong.into_iter().find(of_free_pages);
    if let Some(wrong) = basic.or_else(|| of_tables.into_iter().next()) {
        return Ok(Some(wrong));
    }
    // Not dropped: that frees its pages, and there is no telling now that they
    // are all its own.
    match crate::search_index::forget(conn) {
        Err(error) if error.is_damaged() => return Ok(Some(error.to_string())),
        forgotten => forgotten?,
    }
    Ok(check("100000")?.into_iter().find(harmful))
}

/// Whether no connection, here or in another process, has the database at
/// `path` open: one in WAL mode keeps a lock on the file while it does. Asking
/// writes nothing to the database or its `-wal` file.
fn nobody_has_open(path: &Path) -> bool {
    let ask = || -> rusqlite::Result<()> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        conn.busy_timeout(Duration::ZERO)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        conn.query_row("PRAGMA locking_mode = EXCLUSIVE", [], |_| Ok(()))?;
        conn.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))
    };
    ask().is_ok()
}

/// How long the database at `path` and its `-wal` file are and when they were
/// written, to see whether anyone did since.
fn written(path: &Path) -> [Option<(u64, std::time::SystemTime)>; 2] {
    ["", "-wal"].map(|suffix| {
        let file = std::fs::metadata(with_suffix(path, suffix)).ok()?;
        // An empty one comes and goes with each look.
        (file.len() > 0).then_some((file.len(), file.modified().ok()?))
    })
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
    /// Reads made offline and held deletes carried into the new database.
    pub marks: usize,
}

/// How many damaged files [`Store::open_or_rebuild`] keeps for one
/// database: the first, which is the likeliest to hold what was typed, and
/// the newest two. A disk that damages the file at every start cannot fill
/// itself with them.
const DAMAGED_COPIES: usize = 3;

/// Where [`Store::open_or_rebuild`] keeps the first damaged file it finds at
/// `database`: beside it, until sign out. Later ones are numbered.
pub fn damaged_copy(database: &Path) -> PathBuf {
    numbered_copy(database, 1)
}

/// The `number`th damaged copy of `database`, from 1.
fn numbered_copy(database: &Path, number: usize) -> PathBuf {
    match number {
        1 => with_suffix(database, ".damaged"),
        number => with_suffix(database, &format!(".damaged.{number}")),
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(suffix);
    PathBuf::from(path)
}

/// Where the database that takes a damaged one's place is made.
fn rebuilding(database: &Path) -> PathBuf {
    with_suffix(database, ".rebuilding")
}

/// The mark of [`Store::note_damage`].
fn suspected(database: &Path) -> PathBuf {
    with_suffix(database, ".suspect")
}

/// Moves a finished new database into the place the damaged one left. That
/// is empty only once the new one is whole, so this also ends a rebuild that
/// was killed in between.
fn finish_rebuild(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    gone(std::fs::rename(rebuilding(path), path))
}

/// The files SQLite keeps beside a database, and the database itself.
const SQLITE_FILES: [&str; 4] = ["", "-wal", "-shm", "-journal"];

/// `Ok` also when the file was not there.
fn gone(result: std::io::Result<()>) -> std::io::Result<()> {
    match result {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Held while [`Store::open_or_rebuild`] opens a database, and puts it aside
/// and begins again when it is damaged, so that two Mattys over one data
/// folder (a debug and a release build, say) do not both do that: the
/// second would put the first's new database aside as the damaged one, and
/// what was typed would be in neither.
///
/// It is the operating system's lock on a file beside the database, which
/// goes when the process does, however it ends. The file stays until sign
/// out: deleting it would let a third opener lock a new file of that name
/// while a second still waits on the old one.
struct RebuildLock(std::fs::File);

impl RebuildLock {
    fn path(database: &Path) -> PathBuf {
        with_suffix(database, ".rebuild-lock")
    }

    /// Waits for the lock, but not for good: another Matty that hangs must
    /// not keep this one from opening. An error then, and where there are no
    /// such locks, as on some network disks and in the browser.
    fn take(database: &Path, wait: Duration) -> std::io::Result<Self> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(Self::path(database))?;
        let deadline = web_time::Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self(file)),
                Err(std::fs::TryLockError::WouldBlock) if web_time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

impl Drop for RebuildLock {
    fn drop(&mut self) {
        // Closing the file lets go of it too.
        let _ = self.0.unlock();
    }
}

/// Moves the damaged database at `path` aside and returns where to. Never
/// onto a copy that is kept: when all [`DAMAGED_COPIES`] names are taken,
/// the oldest but the first makes room.
///
/// Its `-wal` file goes along first: it may hold what was written last, and
/// while it is gone and the main file still there, another Matty that opens
/// the database finds it as damaged as before and waits for the lock.
fn move_aside(path: &Path) -> std::io::Result<PathBuf> {
    // An empty one is only what opening the damaged file just left.
    let live = with_suffix(path, "-wal");
    if std::fs::metadata(&live).is_ok_and(|file| file.len() == 0) {
        std::fs::remove_file(&live)?;
    }
    let there = |number, suffix| with_suffix(&numbered_copy(path, number), suffix).exists();
    // A move that was killed halfway left the `-wal` file there alone.
    let begun = (1..=DAMAGED_COPIES)
        .find(|number| there(*number, "-wal") && !there(*number, ""))
        .filter(|_| !live.exists());
    let free = begun.or_else(|| {
        (1..=DAMAGED_COPIES)
            .find(|number| !SQLITE_FILES.iter().any(|suffix| there(*number, suffix)))
    });
    let number = match free {
        Some(number) => number,
        None => {
            for number in 2..DAMAGED_COPIES {
                let (older, newer) = (numbered_copy(path, number), numbered_copy(path, number + 1));
                for suffix in SQLITE_FILES {
                    gone(std::fs::remove_file(with_suffix(&older, suffix)))?;
                    let moved =
                        std::fs::rename(with_suffix(&newer, suffix), with_suffix(&older, suffix));
                    gone(moved)?;
                }
            }
            DAMAGED_COPIES
        }
    };
    let aside = numbered_copy(path, number);
    let live_aside = with_suffix(&aside, "-wal");
    gone(std::fs::rename(&live, &live_aside))?;
    // The index of the `-wal` file; SQLite writes it again.
    let moved = gone(std::fs::remove_file(with_suffix(path, "-shm")))
        .and_then(|()| std::fs::rename(path, &aside));
    if let Err(error) = moved {
        // As it was, then.
        let _ = std::fs::rename(&live_aside, &live);
        return Err(error);
    }
    Ok(aside)
}

/// How the key of every cursor begins that keeps something the server does
/// not have yet ([`crate::unsent`]).
const UNSENT: &str = "unsent_";

/// What [`salvage`] carried over.
#[derive(Default)]
struct Carried {
    sends: usize,
    drafts: usize,
    marks: usize,
}

/// `text` as a SQL string.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// `path` as a URI that opens the file for reading only.
fn read_only_uri(path: &Path) -> String {
    let mut uri = String::from("file:");
    for byte in path.to_string_lossy().bytes() {
        match byte {
            b'%' | b'?' | b'#' => uri.push_str(&format!("%{byte:02x}")),
            // SQLite takes these for the path's own on Windows.
            b'\\' => uri.push('/'),
            _ => uri.push(char::from(byte)),
        }
    }
    uri.push_str("?mode=ro");
    uri
}

/// Copies what only this computer has from the damaged database at `aside`
/// into `conn`: the messages waiting to be sent with their rows in the
/// channel, the drafts, and what is unsent among the sync cursors, such as reads
/// made offline and held deletes. Each kind by itself, so that one that cannot be read
/// does not keep the others back. The damaged file is only read: it may be
/// the one copy of something that could not be carried.
fn salvage(conn: &Connection, aside: &Path) -> Carried {
    let mut carried = Carried::default();
    let index = with_suffix(aside, "-shm");
    let indexed = index.exists();
    if conn
        .execute("ATTACH DATABASE ?1 AS damaged", [read_only_uri(aside)])
        .is_err()
    {
        return carried;
    }
    carried.sends = rescue(conn, "outbox", &["pending_post_id"], "1").unwrap_or(0);
    if carried.sends > 0 {
        // Each one's row in the channel.
        let shown = "id IN (SELECT pending_post_id FROM main.outbox)";
        let _ = rescue(conn, "posts", &["id"], shown);
    }
    carried.drafts = rescue(conn, "drafts", &["channel_id", "root_id"], "1").unwrap_or(0);
    let delete = crate::outbox::DELETE_PREFIX;
    let marks = format!(
        "substr(key, 1, {}) = {} OR substr(key, 1, {}) = {}",
        UNSENT.len(),
        quoted(UNSENT),
        delete.len(),
        quoted(delete)
    );
    carried.marks = rescue(conn, "sync_cursors", &["key"], &marks).unwrap_or(0);
    let _ = conn.execute("DETACH DATABASE damaged", []);
    // A file SQLite made to read the `-wal` file, not part of the copy. One
    // that was there may be in use.
    if !indexed {
        let _ = std::fs::remove_file(index);
    }
    carried
}

/// The rows [`rescue`] asks for one by one, by their number from 1, on top of
/// those an index knows of.
const ROWS_TRIED: i64 = 5_000;

/// Copies every row of `damaged.<table>` that matches `filter` and can still
/// be read into `table`, and says how many. `key` are the columns that tell two
/// rows apart; `filter` is over those.
///
/// A damaged page does not only end a read with an error. Rows that are out
/// of order make a search miss others, or go round in a circle. So no way
/// of reading is trusted to have found all: the table is read through from its
/// first row and from its last, and then asked for each row by number.
fn rescue(conn: &Connection, table: &str, key: &[&str], filter: &str) -> Result<usize> {
    // A database from an older Matty, damaged before it could be migrated, may
    // lack some columns. The new one has defaults for those.
    let theirs = columns(conn, table, "damaged")?;
    let (names, kinds): (Vec<_>, Vec<_>) = columns(conn, table, "main")?
        .into_iter()
        .filter(|(name, _)| theirs.iter().any(|(their, _)| their == name))
        .unzip();
    if !key.iter().all(|key| names.iter().any(|name| name == key)) {
        return Ok(0);
    }
    let key: Vec<usize> = names
        .iter()
        .enumerate()
        .filter(|(_, name)| key.contains(&name.as_str()))
        .map(|(at, _)| at)
        .collect();
    let mut found: Vec<Vec<Value>> = Vec::new();
    let mut seen = HashSet::new();
    let mut keep = |row: &rusqlite::Row<'_>| -> rusqlite::Result<()> {
        let row = (0..names.len())
            .map(|at| {
                Ok(match row.get_ref(at)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(number) => Value::Integer(number),
                    ValueRef::Real(number) => Value::Real(number),
                    ValueRef::Text(text) => Value::Text(String::from_utf8_lossy(text).into_owned()),
                    ValueRef::Blob(blob) => Value::Blob(blob.to_vec()),
                })
            })
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // From another table's page in the place of one of this.
        let foreign = row.iter().zip(&kinds).any(|(value, kind)| match value {
            Value::Integer(_) | Value::Real(_) | Value::Blob(_) => kind == "TEXT",
            Value::Text(_) => kind == "INTEGER",
            Value::Null => false,
        });
        if foreign {
            return Ok(());
        }
        if seen.insert(
            key.iter()
                .map(|at| format!("{:?}", row[*at]))
                .collect::<Vec<_>>(),
        ) {
            found.push(row);
        }
        Ok(())
    };
    let listed = names.join(", ");
    let rows = format!("SELECT {listed} FROM damaged.{table} NOT INDEXED WHERE ({filter})");
    for order in ["ASC", "DESC"] {
        // Up to the first page that cannot be read.
        let _ = conn
            .prepare(&format!("{rows} ORDER BY rowid {order}"))
            .and_then(|mut all| {
                let mut all = all.query([])?;
                while let Some(row) = all.next()? {
                    keep(row)?;
                }
                Ok(())
            });
    }
    let mut numbers: BTreeSet<i64> = (1..=ROWS_TRIED).collect();
    for order in ["ASC", "DESC"] {
        let first = names[key[0]].as_str();
        let _ = conn
            .prepare(&format!(
                "SELECT rowid FROM damaged.{table} INDEXED BY sqlite_autoindex_{table}_1
                 WHERE ({filter}) ORDER BY {first} {order}"
            ))
            .and_then(|mut all| {
                let mut all = all.query([])?;
                while let Some(row) = all.next()? {
                    numbers.insert(row.get(0)?);
                }
                Ok(())
            });
    }
    if let Ok(mut one) = conn.prepare(&format!("{rows} AND rowid = ?1")) {
        for number in numbers {
            let _ = one.query_row([number], &mut keep);
        }
    }
    // The order of sends is the order they go in. Their number means nothing
    // else, and a damaged one may be another's too.
    let seq = names
        .iter()
        .position(|name| table == "outbox" && name == "seq");
    if let Some(seq) = seq {
        found.sort_by_key(|row| match row[seq] {
            Value::Integer(number) => number,
            _ => i64::MAX,
        });
        for row in &mut found {
            row[seq] = Value::Null;
        }
    }
    let places = vec!["?"; names.len()].join(", ");
    let mut insert = conn.prepare(&format!(
        "INSERT OR IGNORE INTO main.{table} ({listed}) VALUES ({places})"
    ))?;
    let copied = found.into_iter().map(|row| {
        // One that the damage made something no column takes is left out.
        insert.execute(rusqlite::params_from_iter(row)).unwrap_or(0)
    });
    Ok(copied.sum())
}

/// The names and types of the columns of `table` in the database attached as
/// `schema`.
fn columns(conn: &Connection, table: &str, schema: &str) -> Result<Vec<(String, String)>> {
    Ok(conn
        .prepare("SELECT name, type FROM pragma_table_info(?1, ?2)")?
        .query_map([table, schema], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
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
/// `-wal` and `-shm` files, the damaged ones kept by
/// [`Store::open_or_rebuild`] with its lock file, and the media folder.
/// Files already gone are fine; the first other failure is returned after
/// trying the rest.
pub fn forget(database: &Path, media: Option<&Path>) -> std::io::Result<()> {
    let mut first = None;
    let mut note = |result: std::io::Result<()>| {
        if let Err(error) = gone(result) {
            first.get_or_insert(error);
        }
    };
    let copies = (1..=DAMAGED_COPIES)
        .map(|number| numbered_copy(database, number))
        .chain([rebuilding(database)]);
    for database in std::iter::once(database.to_owned()).chain(copies) {
        for suffix in SQLITE_FILES {
            note(std::fs::remove_file(with_suffix(&database, suffix)));
        }
    }
    note(std::fs::remove_file(RebuildLock::path(database)));
    note(std::fs::remove_file(suspected(database)));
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// The copy may be all that is left of what was typed. Reading it for
    /// what can be carried over must not write to it, nor fold its `-wal`
    /// file into it and delete that, as closing a database does.
    #[test]
    fn carrying_over_only_reads_the_damaged_copy() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("live.sqlite");
        let aside = dir.path().join("account.sqlite.damaged");
        let wal = |path: &Path| with_suffix(path, "-wal");
        let open = Store::open(&live).unwrap();
        crate::unsent::keep(open.conn(), crate::unsent::Read::Channel, "c1", 7).unwrap();
        // As a kill leaves them: the write is still in the `-wal` file.
        std::fs::copy(&live, &aside).unwrap();
        std::fs::copy(wal(&live), wal(&aside)).unwrap();
        drop(open);
        let before = (
            std::fs::read(&aside).unwrap(),
            std::fs::read(wal(&aside)).unwrap(),
        );
        assert!(!before.1.is_empty());

        let new = Store::open(&dir.path().join("account.sqlite")).unwrap();
        let carried = salvage(new.conn(), &aside);
        assert_eq!(carried.marks, 1);
        drop(new);
        let after = (
            std::fs::read(&aside).unwrap(),
            std::fs::read(wal(&aside)).unwrap(),
        );
        assert!(before == after, "the damaged copy was written to");
    }
}
