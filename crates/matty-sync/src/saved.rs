//! Keeping a copy of the database between visits, in the browser
//! (docs/web.md). The page has the storage (`mattySaved` in
//! `web/index.html`), which holds a copy only while the account's session
//! is saved too; this decides when to make one.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use js_sys::{Function, Promise, Reflect, Uint8Array};
use matty_api::rt::{self, Instant};
use matty_store::{Store, StoreError, saved};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};

/// The first copy, once the launch has settled, and those after it while
/// the page stays open: for a browser that quits without telling the page.
const FIRST: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_secs(5 * 60);

/// Going to another tab makes a copy at most this often.
const HIDDEN_EVERY: Duration = Duration::from_secs(60);

/// A database this large is not kept: the next launch starts empty.
const MAX_BYTES: usize = 64 * 1024 * 1024;

/// Calls `mattySaved[method](...args)` on the page.
fn page(method: &str, args: &[&JsValue]) -> Option<JsValue> {
    let window = web_sys::window()?;
    let saved = Reflect::get(&window, &"mattySaved".into()).ok()?;
    let method = Reflect::get(&saved, &method.into()).ok()?;
    let args = args.iter().copied().collect::<js_sys::Array>();
    method
        .dyn_into::<Function>()
        .ok()?
        .apply(&saved, &args)
        .ok()
}

/// Opens the database at `path` from the page's copy, or empty when there
/// is none or it can't be used.
pub(crate) async fn open(path: &Path) -> Store {
    let name = path.to_string_lossy();
    if let Some(copy) = take(&name).await {
        let size = copy.length() as usize;
        let opened = saved::open(&name, size, |from, piece| {
            copy.subarray(from as u32, (from + piece.len()) as u32)
                .copy_to(piece);
        });
        match opened {
            Ok(store) => {
                tracing::info!(size, "opened the saved copy");
                return store;
            }
            Err(error) => {
                tracing::warn!(%error, "could not open the saved copy; starting empty");
                forget(&name);
            }
        }
    }
    Store::open(path).unwrap_or_else(|error| {
        tracing::error!(%error, "could not open the cache; using memory");
        Store::open_in_memory().expect("an in-memory database opens")
    })
}

async fn take(name: &str) -> Option<Uint8Array> {
    let promise = page("take", &[&name.into()])?.dyn_into::<Promise>().ok()?;
    let copy = wasm_bindgen_futures::JsFuture::from(promise).await.ok()?;
    Some(Uint8Array::new(
        copy.dyn_ref::<js_sys::ArrayBuffer>()?.as_ref(),
    ))
}

/// Deletes the page's copy of the database `name`.
fn forget(name: &str) {
    page("remove", &[&name.into()]);
}

/// Deletes a signed-out account's copy. The database itself is in memory,
/// and so are its pictures.
pub fn forget_account(database: &Path, _media: Option<&Path>) -> std::io::Result<()> {
    forget(&database.to_string_lossy());
    Ok(())
}

struct Keeper {
    name: String,
    /// The database's change count when the last copy was made, and when.
    made: Cell<Option<u32>>,
    at: Cell<Instant>,
}

impl Keeper {
    /// Makes a copy, unless nothing changed since the last one. It holds up
    /// the page for 1 to 2 ms per MB.
    fn save(&self) {
        let started = Instant::now();
        let changes = saved::changes(&self.name).ok();
        if changes.is_none() || changes == self.made.get() {
            return;
        }
        let copied = saved::copy(
            &self.name,
            |size| (size <= MAX_BYTES).then(|| Uint8Array::new_with_length(size as u32)),
            |copy, from, piece| {
                copy.subarray(from as u32, (from + piece.len()) as u32)
                    .copy_from(piece);
            },
        );
        match copied {
            Ok(Some(copy)) => {
                page("put", &[&self.name.as_str().into(), &copy.buffer()]);
                tracing::info!(
                    bytes = copy.length(),
                    took = ?started.elapsed(),
                    "saved a copy of the database"
                );
            }
            Ok(None) => {
                tracing::info!("the database is too large to keep a copy of");
                forget(&self.name);
            }
            Err(error) => return failed(&error),
        }
        self.made.set(changes);
        self.at.set(started);
    }
}

fn failed(error: &StoreError) {
    tracing::warn!(%error, "could not save a copy of the database");
}

/// Keeps a copy of the database at `path` until dropped: when the page is
/// hidden or closed, and now and then while it stays open.
pub(crate) async fn keep(path: &Path) {
    let keeper = Rc::new(Keeper {
        name: path.to_string_lossy().into_owned(),
        made: Cell::new(None),
        at: Cell::new(Instant::now()),
    });
    let _leaving = Leaving::watch(&keeper);
    rt::sleep(FIRST).await;
    loop {
        keeper.save();
        rt::sleep(EVERY).await;
    }
}

/// The page's listeners for being hidden or closed, removed on drop.
struct Leaving {
    closed: Closure<dyn Fn()>,
    hidden: Closure<dyn Fn()>,
}

impl Leaving {
    fn watch(keeper: &Rc<Keeper>) -> Option<Self> {
        let document = web_sys::window()?.document()?;
        let closed = Closure::<dyn Fn()>::new({
            let keeper = Rc::clone(keeper);
            move || keeper.save()
        });
        let hidden = Closure::<dyn Fn()>::new({
            let keeper = Rc::clone(keeper);
            let document = document.clone();
            move || {
                if document.hidden() && keeper.at.get().elapsed() >= HIDDEN_EVERY {
                    keeper.save();
                }
            }
        });
        let _ = web_sys::window()?
            .add_event_listener_with_callback("pagehide", closed.as_ref().unchecked_ref());
        let _ = document
            .add_event_listener_with_callback("visibilitychange", hidden.as_ref().unchecked_ref());
        Some(Self { closed, hidden })
    }
}

impl Drop for Leaving {
    fn drop(&mut self) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let _ = window
            .remove_event_listener_with_callback("pagehide", self.closed.as_ref().unchecked_ref());
        if let Some(document) = window.document() {
            let _ = document.remove_event_listener_with_callback(
                "visibilitychange",
                self.hidden.as_ref().unchecked_ref(),
            );
        }
    }
}
