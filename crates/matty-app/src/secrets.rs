//! The session token, kept in the system's credential store: the macOS
//! Keychain, the Windows Credential Manager, or the Secret Service on Linux
//! (PLAN §6.6). Nothing under Matty's data folder holds it.
//!
//! The store can be missing, as on a Linux desktop without a Secret
//! Service; then Matty signs in each launch, as before. On the web the
//! token is kept in the page's `localStorage`.
//!
//! The store can also be slow, without a limit: a keyring still locked after
//! an automatic login asks for its password first, and a broken service
//! never answers. So a thread of its own talks to it, one request after the
//! other, and the window waits for an answer only as long as [`QUICK`].
//!
//! Builds with the `bench-session-file` feature (never a release) keep it
//! in the file `MATTY_BENCH_SESSION_FILE` names instead: bench/README.md.

use crate::settings::SavedAccount;
#[cfg(not(target_family = "wasm"))]
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};
#[cfg(not(target_family = "wasm"))]
use std::time::Duration;

/// The credential store's service name for Matty's items.
const SERVICE: &str = "Matty";

/// How long the window waits for the store. An unlocked one answers in a few
/// milliseconds, and its token then connects before the first frame.
#[cfg(not(target_family = "wasm"))]
const QUICK: Duration = Duration::from_millis(150);

/// What the store says of an account's token.
pub enum Saved {
    /// The token, or `None` without one.
    Now(Option<String>),
    /// The store is still busy, perhaps asking the user to unlock it.
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    Later(async_channel::Receiver<Option<String>>),
}

impl Saved {
    /// The token, however long the store takes.
    pub async fn wait(self) -> Option<String> {
        match self {
            Self::Now(token) => token,
            Self::Later(answer) => answer.recv().await.ok().flatten(),
        }
    }
}

/// The thread that talks to the store, in the order it was asked, so a
/// token saved after a delete stays.
#[cfg(not(target_family = "wasm"))]
struct Asker {
    jobs: std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>,
    /// The store kept someone waiting and has not answered since: nobody
    /// else waits for it.
    stuck: Arc<AtomicBool>,
}

#[cfg(not(target_family = "wasm"))]
impl Asker {
    fn start() -> Option<Self> {
        let (jobs, asked) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let stuck = Arc::new(AtomicBool::new(false));
        std::thread::Builder::new()
            .name("matty-secrets".into())
            .spawn({
                let stuck = stuck.clone();
                move || {
                    for job in asked {
                        job();
                        stuck.store(false, Ordering::Relaxed);
                    }
                }
            })
            .inspect_err(|error| tracing::error!(%error, "could not start the secrets thread"))
            .ok()?;
        Some(Self { jobs, stuck })
    }

    /// Runs `job` after those before it. Its answer, if it comes within
    /// `quick`, or where it will arrive.
    fn ask<R: Clone + Send + 'static>(
        &self,
        quick: Duration,
        job: impl FnOnce() -> R + Send + 'static,
    ) -> Result<R, async_channel::Receiver<R>> {
        let (now, soon) = std::sync::mpsc::channel();
        let (later, answer) = async_channel::bounded(1);
        let job = Box::new(move || {
            let result = job();
            let _ = later.try_send(result.clone());
            let _ = now.send(result);
        });
        if self.jobs.send(job).is_err() {
            return Err(answer);
        }
        if self.stuck.load(Ordering::Relaxed) {
            return soon.try_recv().map_err(|_| answer);
        }
        soon.recv_timeout(quick).map_err(|_| {
            self.stuck.store(true, Ordering::Relaxed);
            answer
        })
    }
}

/// [`Asker::ask`] of the app's one thread.
#[cfg(not(target_family = "wasm"))]
fn ask<R: Clone + Send + 'static>(
    job: impl FnOnce() -> R + Send + 'static,
) -> Result<R, async_channel::Receiver<R>> {
    static ASKER: OnceLock<Option<Asker>> = OnceLock::new();
    match ASKER.get_or_init(Asker::start) {
        Some(asker) => asker.ask(QUICK, job),
        None => Ok(job()),
    }
}

/// Keeps `token` for `account`, replacing any older one.
#[cfg(not(target_family = "wasm"))]
pub fn save(account: &SavedAccount, token: &str) {
    let (account, token) = (account.clone(), token.to_owned());
    let _ = ask(move || save_now(&account, &token));
}

/// The token saved for `account`, if there is one.
#[cfg(not(target_family = "wasm"))]
pub fn load(account: &SavedAccount) -> Saved {
    let account = account.clone();
    match ask(move || load_now(&account)) {
        Ok(token) => Saved::Now(token),
        Err(answer) => Saved::Later(answer),
    }
}

/// Forgets `account`'s token, on sign-out or when it expired.
#[cfg(not(target_family = "wasm"))]
pub fn delete(account: &SavedAccount) {
    let account = account.clone();
    let _ = ask(move || delete_now(&account));
}

/// One item per server and user.
#[cfg(not(target_family = "wasm"))]
fn entry(account: &SavedAccount) -> Option<keyring::Entry> {
    keyring::Entry::new(SERVICE, &account.keychain_key())
        .inspect_err(|error| tracing::info!(%error, "no credential store"))
        .ok()
}

#[cfg(not(target_family = "wasm"))]
fn save_now(account: &SavedAccount, token: &str) {
    #[cfg(feature = "bench-session-file")]
    if let Some(file) = bench_file::path() {
        return bench_file::set(&file, &account.keychain_key(), Some(token));
    }
    if let Some(entry) = entry(account)
        && let Err(error) = entry.set_password(token)
    {
        tracing::warn!(%error, "could not save the session");
    }
}

#[cfg(not(target_family = "wasm"))]
fn load_now(account: &SavedAccount) -> Option<String> {
    #[cfg(feature = "bench-session-file")]
    if let Some(file) = bench_file::path() {
        return bench_file::read(&file)
            .remove(&account.keychain_key())
            .filter(|token| !token.is_empty());
    }
    match entry(account)?.get_password() {
        Ok(token) if !token.is_empty() => Some(token),
        Ok(_) | Err(keyring::Error::NoEntry) => None,
        Err(error) => {
            tracing::warn!(%error, "could not read the saved session");
            None
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn delete_now(account: &SavedAccount) {
    #[cfg(feature = "bench-session-file")]
    if let Some(file) = bench_file::path() {
        return bench_file::set(&file, &account.keychain_key(), None);
    }
    match entry(account).map(|entry| entry.delete_credential()) {
        None | Some(Ok(()) | Err(keyring::Error::NoEntry)) => {}
        Some(Err(error)) => tracing::warn!(%error, "could not remove the saved session"),
    }
}

/// The benchmark's stand-in for the credential store. A build made on the
/// spot is signed ad hoc, so each one is a stranger to the keychain item the
/// last one wrote, and macOS stops the run to ask for a password.
#[cfg(all(feature = "bench-session-file", not(target_family = "wasm")))]
mod bench_file {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    pub fn path() -> Option<PathBuf> {
        std::env::var_os("MATTY_BENCH_SESSION_FILE")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    }

    pub fn read(file: &Path) -> BTreeMap<String, String> {
        std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn set(file: &Path, key: &str, token: Option<&str>) {
        let mut tokens = read(file);
        match token {
            Some(token) => tokens.insert(key.to_owned(), token.to_owned()),
            None => tokens.remove(key),
        };
        let written = serde_json::to_vec(&tokens)
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::write(file, bytes));
        if let Err(error) = written {
            tracing::warn!(%error, "could not write the bench session file");
        }
    }
}

/// The `localStorage` key for `account`'s token on the web.
#[cfg(target_family = "wasm")]
fn key(account: &SavedAccount) -> String {
    format!("{SERVICE} session {}", account.keychain_key())
}

/// Keeps `token` for `account`. The browser has no credential store, so on
/// the web it goes in this origin's `localStorage`.
#[cfg(target_family = "wasm")]
pub fn save(account: &SavedAccount, token: &str) {
    if let Err(error) = crate::web_storage::set(&key(account), token) {
        tracing::warn!(%error, "could not save the session");
    }
}

/// The token saved for `account`, if there is one.
#[cfg(target_family = "wasm")]
pub fn load(account: &SavedAccount) -> Saved {
    Saved::Now(
        crate::web_storage::get(&key(account))
            .ok()
            .filter(|token| !token.is_empty()),
    )
}

/// Forgets `account`'s token, on sign-out or when it expired.
#[cfg(target_family = "wasm")]
pub fn delete(account: &SavedAccount) {
    let _ = crate::web_storage::remove(&key(account));
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn a_store_that_waits_holds_up_nobody_and_keeps_the_order() {
        let asker = Asker::start().unwrap();
        assert_eq!(asker.ask(LONG, || 1).unwrap(), 1);

        let (unlock, locked) = std::sync::mpsc::channel::<()>();
        let first = asker.ask(Duration::ZERO, move || {
            locked.recv().unwrap();
            2
        });
        // With one request stuck, the next one doesn't wait at all.
        let asked = std::time::Instant::now();
        let second = asker.ask(LONG, || 3);
        assert!(asked.elapsed() < LONG);

        unlock.send(()).unwrap();
        assert_eq!(first.unwrap_err().recv_blocking(), Ok(2));
        assert_eq!(second.unwrap_err().recv_blocking(), Ok(3));
        // Unlocked, it is waited for again.
        while asker.stuck.load(Ordering::Relaxed) {
            std::thread::yield_now();
        }
        assert_eq!(asker.ask(LONG, || 4).unwrap(), 4);
    }
}
