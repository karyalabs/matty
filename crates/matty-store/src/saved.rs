//! The copy of an account's database that the web build keeps between
//! visits (docs/web.md). SQLite has no files in the browser, so the database
//! lives in the page's memory; the copy is what the next launch opens.

use crate::evict::{self, Keep};
use crate::media::MediaCache;
use crate::{Result, Store, StoreError};

/// Above this a copy is trimmed as it opens, so that the page's memory and
/// the copy stop growing with every visit.
pub const TRIM_ABOVE_BYTES: i64 = 32 * 1024 * 1024;

/// What trimming leaves.
const TRIM_TO_BYTES: i64 = 16 * 1024 * 1024;

/// Readies a database that came from a copy. A copy is a little older than
/// what the page last did, so it only speaks for what the server said:
/// messages, drafts and deletes that were waiting to go out are dropped,
/// since they may have gone, or been taken back, after it was made. The
/// pictures never were in it, so their index goes too.
///
/// Fails for a damaged copy, which is worth less than an empty start: the
/// server has everything. The check takes about 1 ms per MB.
pub fn settle(store: &mut Store, trim_above: i64) -> Result<()> {
    let found: String = store
        .conn()
        .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if found != "ok" {
        return Err(StoreError::Copy(found));
    }
    let tx = store.write()?;
    crate::outbox::clear(&tx)?;
    for (post_id, _) in crate::outbox::held_deletes(&tx)? {
        crate::outbox::release_delete(&tx, &post_id)?;
    }
    tx.execute_batch("DELETE FROM drafts; DELETE FROM media;")?;
    tx.commit()?;
    let media = MediaCache::in_memory();
    let conn = store.conn();
    if evict::usage(conn, &media)? > trim_above {
        evict::evict_to(
            conn,
            &media,
            trim_above.min(TRIM_TO_BYTES),
            &Keep::default(),
        )?;
        conn.execute_batch("VACUUM")?;
    }
    Ok(())
}

#[cfg(target_family = "wasm")]
pub use page::{changes, copy, open};

/// The database as the page's memory holds it, by name. SQLite has written
/// every finished transaction there, and nothing else runs on the page's
/// thread meanwhile, so what is read here is always whole.
#[cfg(target_family = "wasm")]
mod page {
    use rusqlite::Connection;
    use sqlite_wasm_rs::vfs::VfsFilesManager as _;
    use sqlite_wasm_rs::vfs::memvfs::{MemVfsError, MemVfsUtil};
    use sqlite_wasm_rs::vfs::transfer::{DbExport, DbTransfer as _, ExportSource};

    use crate::{Result, Store, StoreError};

    /// How much moves between the page and the app at a time, instead of
    /// a second whole database in the app's memory, which never shrinks.
    const PIECE: usize = 256 * 1024;

    #[expect(unsafe_code, reason = "the memory files have no safe entry")]
    fn files() -> std::result::Result<MemVfsUtil, MemVfsError> {
        // SAFETY: SQLite only ever runs on the page's one thread.
        unsafe { MemVfsUtil::get() }
    }

    fn failed(error: impl std::fmt::Display) -> StoreError {
        StoreError::Copy(error.to_string())
    }

    /// Opens the database `name`, which starts as a copy of `size` bytes
    /// that `read` hands over a piece at a time (from, into).
    pub fn open(name: &str, size: usize, mut read: impl FnMut(usize, &mut [u8])) -> Result<Store> {
        let files = files().map_err(failed)?;
        let mut import = files.begin_import(name, size as u64).map_err(failed)?;
        let mut piece = vec![0; PIECE];
        for from in (0..size).step_by(PIECE) {
            let piece = &mut piece[..PIECE.min(size - from)];
            read(from, piece);
            import.write(piece).map_err(failed)?;
        }
        import.finish().map_err(failed)?;
        let opened = Connection::open(name)
            .map_err(StoreError::from)
            .and_then(Store::from_connection)
            .and_then(|mut store| {
                super::settle(&mut store, super::TRIM_ABOVE_BYTES)?;
                Ok(store)
            });
        if opened.is_err() {
            // The next one to open this name starts empty.
            let _ = files.remove(name);
        }
        opened
    }

    fn export(name: &str) -> Result<DbExport<impl ExportSource<Error = MemVfsError>>> {
        files()
            .and_then(|files| files.begin_export(name))
            .map_err(failed)
    }

    /// SQLite's count of the transactions that changed the database.
    pub fn changes(name: &str) -> Result<u32> {
        let mut header = [0; 28];
        export(name)?.read(&mut header).map_err(failed)?;
        Ok(u32::from_be_bytes([
            header[24], header[25], header[26], header[27],
        ]))
    }

    /// Hands the database `name` over a piece at a time, once `start` has
    /// heard its size and wants it.
    pub fn copy<T>(
        name: &str,
        start: impl FnOnce(usize) -> Option<T>,
        mut write: impl FnMut(&T, usize, &[u8]),
    ) -> Result<Option<T>> {
        let mut export = export(name)?;
        let size = usize::try_from(export.size()).unwrap_or(usize::MAX);
        let Some(target) = start(size) else {
            return Ok(None);
        };
        let mut piece = vec![0; PIECE];
        let mut from = 0;
        while from < size {
            let read = export.read(&mut piece).map_err(failed)?;
            write(&target, from, &piece[..read]);
            from += read;
        }
        Ok(Some(target))
    }
}
