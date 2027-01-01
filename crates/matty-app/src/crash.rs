//! Crash reports: a panic writes what went wrong and the last log lines to
//! the logs folder (`localStorage` on the web), and the next launch asks
//! whether to report it. Nothing is sent without the person choosing to,
//! and what is sent opens in the browser for them to read first.
//!
//! The panic's message can hold user content (a string a slice failed on,
//! the `Debug` of an error), so it is redacted when written: anything quoted
//! in backticks that is not a plain identifier, and everything
//! [`crate::report::scrub`] removes.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{Context, IntoElement, Render, Window, div};
use regex::Regex;

use crate::confirm::Confirm;
use crate::report::Report;
use crate::t;
use crate::ui::dialog::DialogHandle;

/// Crash files are `crash-<unix seconds>.txt`; once asked about, they are
/// renamed `crash-<unix seconds>.seen.txt`.
#[cfg(not(target_family = "wasm"))]
const FILE_PREFIX: &str = "crash-";
#[cfg(not(target_family = "wasm"))]
const SEEN_SUFFIX: &str = ".seen.txt";
#[cfg(not(target_family = "wasm"))]
const NEW_SUFFIX: &str = ".txt";
/// Crash files kept, newest first; older ones are removed.
#[cfg(not(target_family = "wasm"))]
const KEPT_FILES: usize = 5;
/// Where the web keeps its one unreported crash.
#[cfg(target_family = "wasm")]
const STORAGE_KEY: &str = "matty.crash";

/// Backtrace frames kept in a report: Matty's own and its UI crates', from
/// the top. Frames of `std` and the panic machinery say little.
const KEPT_FRAMES: usize = 12;

/// How a backtrace starts the source line under a frame.
const SOURCE_LINE: &str = "at "; // i18n-ignore: not UI text

/// Separates the crash's summary from the log lines in a crash file.
const LOG_HEADING: &str = "--- log ---"; // i18n-ignore: not UI text

static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Whether this is the app itself, which installs the hook, rather than a
/// test or tool that builds its windows.
pub fn in_app() -> bool {
    INSTALLED.load(Ordering::Relaxed)
}

thread_local! {
    /// Whether this thread is inside [`contained`], where a panic is caught
    /// and is no crash.
    static CONTAINED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `work` and catches its panic, for work on something from outside
/// that a library may fail on, such as decoding a picture. The app goes on,
/// so no crash is reported for it: the log says where it happened, without
/// the panic's message, which can hold content.
pub fn contained<T>(work: impl FnOnce() -> T) -> std::thread::Result<T> {
    let outer = CONTAINED.replace(true);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    CONTAINED.set(outer);
    result
}

/// Installs the panic hook. The default hook still runs first, so the
/// message reaches stderr as before.
pub fn install() {
    INSTALLED.store(true, Ordering::Relaxed);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if CONTAINED.get() {
            let place = info
                .location()
                .map(|place| format!("{}:{}", place.file(), place.line()))
                .unwrap_or_default();
            tracing::warn!(place, "a panic was contained");
            return;
        }
        previous(info);
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|message| (*message).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let place = info
            .location()
            .map(|place| format!("{}:{}:{}", place.file(), place.line(), place.column()))
            .unwrap_or_default();
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed") // i18n-ignore: a thread name
            .to_owned();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let summary = summary(&thread, &place, &message, &backtrace);
        let text = format!(
            "{summary}\n{LOG_HEADING}\n{}\n",
            crate::logging::recent_lines().join("\n")
        );
        if let Err(error) = save(&text) {
            tracing::error!(%error, "could not keep a crash report");
        }
    }));
}

/// What a report shows of a panic: where, what, and Matty's frames.
fn summary(thread: &str, place: &str, message: &str, backtrace: &str) -> String {
    let mut text = format!(
        "Matty {} panicked on thread '{thread}' at {place}:\n{}", // i18n-ignore: the report is in English for maintainers
        crate::VERSION,
        redact_message(message)
    );
    let frames = own_frames(backtrace);
    if !frames.is_empty() {
        text.push_str("\n\nBacktrace (Matty's frames):\n"); // i18n-ignore: the report is in English for maintainers
        text.push_str(&frames.join("\n"));
    }
    // Paths of code built on this computer start at its home folder.
    match crate::report::home_dir().filter(|home| home.len() > 1) {
        Some(home) => text.replace(&home, "~"),
        None => text,
    }
}

/// Backtick-quoted text that is not code, such as the string a slice
/// failed on.
static QUOTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`([^`]*)`").expect("valid quoted pattern")); // i18n-ignore: not UI text

/// What Rust's own panic messages quote that is code, not content:
/// `Option::unwrap()`, `Err`, `RefCell<T>`.
static CODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_][\w:<>()&,\[\]]*$").expect("valid code pattern")); // i18n-ignore: not UI text

/// A panic's message with user content removed.
fn redact_message(message: &str) -> String {
    let message = crate::logging::redact(message);
    let message = QUOTED.replace_all(&message, |caps: &regex::Captures<'_>| {
        if CODE.is_match(&caps[1]) && caps[1].contains([':', '(', '<']) || is_keyword(&caps[1]) {
            caps[0].to_owned()
        } else {
            format!("`{}`", crate::logging::REDACTED)
        }
    });
    crate::report::scrub(&message, crate::report::home_dir().as_deref())
}

fn is_keyword(text: &str) -> bool {
    matches!(text, "Err" | "None" | "Ok" | "Some") // i18n-ignore: not UI text
}

/// The backtrace's lines for frames in Matty's crates and GPUI's, each
/// with the source line under it, up to [`KEPT_FRAMES`].
fn own_frames(backtrace: &str) -> Vec<String> {
    let ours = |line: &str| {
        ["matty", "gpuicn", "gpui"]
            .iter()
            .any(|name| line.contains(&format!("{name}_")) || line.contains(&format!("{name}::")))
    };
    let mut frames = Vec::new();
    let mut lines = backtrace.lines().peekable();
    while let Some(line) = lines.next() {
        if frames.len() >= KEPT_FRAMES * 2 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.starts_with(SOURCE_LINE) || !ours(trimmed) || trimmed.contains("panic") {
            continue;
        }
        frames.push(trimmed.to_owned());
        if let Some(next) = lines.peek().map(|next| next.trim())
            && next.starts_with(SOURCE_LINE)
        {
            let place = next.rsplit_once("/src/").map_or(next, |(_, file)| file);
            frames.push(format!("    at {}", place.trim_start_matches(SOURCE_LINE))); // i18n-ignore: not UI text
            lines.next();
        }
    }
    frames
}

/// A crash from an earlier run that nobody has been asked about yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// What went wrong and where.
    pub summary: String,
    /// The log lines written before it.
    pub log: Vec<String>,
}

impl Pending {
    fn parse(text: &str) -> Self {
        let (summary, log) = text.split_once(LOG_HEADING).unwrap_or((text, ""));
        Self {
            summary: summary.trim().to_owned(),
            log: log
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }

    /// The report to file: this crash's message and log, today's system.
    fn report(&self, cx: &gpui_kit::App) -> Report {
        let home = crate::report::home_dir();
        Report {
            crash: Some(self.summary.clone()),
            log: self
                .log
                .iter()
                .map(|line| crate::report::scrub(line, home.as_deref()))
                .collect(),
            ..Report::collect(cx)
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn save(text: &str) -> std::io::Result<()> {
    let dir =
        crate::logging::default_dir().ok_or_else(|| std::io::Error::other("no log folder"))?; // i18n-ignore: not UI text
    std::fs::create_dir_all(&dir)?;
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default();
    std::fs::write(
        dir.join(format!("{FILE_PREFIX}{seconds}{NEW_SUFFIX}")),
        text,
    )
}

#[cfg(target_family = "wasm")]
fn save(text: &str) -> std::io::Result<()> {
    crate::web_storage::set(STORAGE_KEY, text)
}

/// The newest crash not yet asked about, marking it asked about, so a
/// person who says no is not asked again. Old crash files are removed.
#[cfg(not(target_family = "wasm"))]
pub fn take_pending() -> Option<Pending> {
    let dir = crate::logging::default_dir()?;
    take_pending_in(&dir)
}

#[cfg(not(target_family = "wasm"))]
fn take_pending_in(dir: &std::path::Path) -> Option<Pending> {
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(FILE_PREFIX) && name.ends_with(NEW_SUFFIX))
        })
        .collect();
    // Unix seconds of the same width sort by time; newest first.
    files.sort();
    files.reverse();
    for old in files.iter().skip(KEPT_FILES) {
        if let Err(error) = std::fs::remove_file(old) {
            tracing::warn!(%error, "could not remove an old crash report");
        }
    }
    let newest = files
        .iter()
        .find(|path| !path.to_string_lossy().ends_with(SEEN_SUFFIX))?;
    let text = std::fs::read_to_string(newest).ok()?;
    let seen = newest.with_extension("seen.txt");
    if let Err(error) = std::fs::rename(newest, &seen) {
        tracing::warn!(%error, "could not mark a crash report as seen");
    }
    Some(Pending::parse(&text))
}

#[cfg(target_family = "wasm")]
pub fn take_pending() -> Option<Pending> {
    let text = crate::web_storage::get(STORAGE_KEY).ok()?;
    if let Err(error) = crate::web_storage::remove(STORAGE_KEY) {
        tracing::warn!(%error, "could not forget a crash report");
    }
    Some(Pending::parse(&text))
}

/// Asks, once, whether to report the crash of the last run.
pub struct CrashPrompt {
    handle: DialogHandle,
    pending: Option<Pending>,
}

impl CrashPrompt {
    /// Whether the dialog is open.
    pub fn is_open(&self) -> bool {
        self.handle.is_open()
    }

    /// Whether a crash from the last run is waiting to be asked about.
    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Opens on the first frame when the last run crashed.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pending = if crate::preview::enabled() || !in_app() {
            None
        } else {
            take_pending()
        };
        if pending.is_some() {
            tracing::info!("the last run crashed; asking to report it");
            let this = cx.entity().downgrade();
            window.on_next_frame(move |window, cx| {
                this.update(cx, |this, cx| this.handle.open(window, cx))
                    .ok();
            });
        }
        Self {
            handle: DialogHandle::new(false),
            pending,
        }
    }
}

impl Render for CrashPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(pending) = self.pending.clone() else {
            return div().into_any_element();
        };
        Confirm {
            id: "crash".into(),
            host: Some("crash.dialog".into()),
            title: t!("crash-title"),
            detail: t!("crash-detail"),
            cancel: Some(t!("crash-dismiss")),
            action: t!("crash-report"),
            ..Default::default()
        }
        .show(&self.handle, window, cx)
        .on_ok(move |_, _, cx| {
            crate::browser::open(&pending.report(cx).issue_url(), cx);
            true
        })
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A separate process keeps the global hook, logger and log folder out
    // of the other tests. Linux honors XDG_STATE_HOME for the whole run.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_injected_panic_is_reported_once() {
        const INJECT: &str = "MATTY_TEST_CRASH";
        if std::env::var_os(INJECT).is_some() {
            let _logs =
                crate::logging::init(crate::logging::default_dir().as_deref(), Default::default());
            install();
            tracing::info!("before the injected panic");
            panic!("injected failure on `private message` at https://chat.example.org");
        }

        let state = tempfile::tempdir().unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("crash::tests::an_injected_panic_is_reported_once")
            .env(INJECT, "1")
            .env("XDG_STATE_HOME", state.path())
            .output()
            .unwrap();
        assert!(!child.status.success());
        let logs = state.path().join("matty/logs");
        let pending = take_pending_in(&logs).expect("the panic hook should save a report");
        assert!(pending.summary.contains("injected failure"));
        assert!(!pending.summary.contains("private message"));
        assert!(!pending.summary.contains("chat.example.org"));
        assert!(
            pending
                .log
                .iter()
                .any(|line| line.contains("before the injected panic"))
        );
        assert!(take_pending_in(&logs).is_none());
    }

    // A panic that is caught is no crash: nothing asks to report it at the
    // next start, and what it said stays out of the log.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_contained_panic_is_logged_and_not_reported() {
        const INJECT: &str = "MATTY_TEST_CONTAINED";
        if std::env::var_os(INJECT).is_some() {
            let _logs =
                crate::logging::init(crate::logging::default_dir().as_deref(), Default::default());
            install();
            let caught = contained(|| panic!("injected failure on `private message`"));
            assert!(caught.is_err());
            // It is caught on this thread only, and only while it runs.
            assert!(!CONTAINED.get());
            assert_eq!(contained(|| 7).ok(), Some(7));
            return;
        }

        let state = tempfile::tempdir().unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("crash::tests::a_contained_panic_is_logged_and_not_reported")
            .env(INJECT, "1")
            .env("XDG_STATE_HOME", state.path())
            .output()
            .unwrap();
        assert!(child.status.success(), "{child:?}");
        let logs = state.path().join("matty/logs");
        assert!(take_pending_in(&logs).is_none(), "no crash to report");
        let mut logged = String::new();
        for file in std::fs::read_dir(&logs).unwrap().flatten() {
            logged += &std::fs::read_to_string(file.path()).unwrap_or_default();
        }
        logged += &String::from_utf8_lossy(&child.stderr);
        assert!(logged.contains("a panic was contained"), "{logged}");
        assert!(logged.contains("crash.rs"), "{logged}");
        assert!(!logged.contains("private message"), "{logged}");
    }

    #[test]
    fn redacts_content_but_keeps_code_in_a_message() {
        let message =
            "byte index 3 is not a char boundary; it is inside 'é' (bytes 2..4) of `lunch at noon`";
        let redacted = redact_message(message);
        assert!(!redacted.contains("lunch"), "{redacted}");
        assert!(redacted.contains("`[redacted]`"), "{redacted}");

        let message = "called `Result::unwrap()` on an `Err` value: request to https://chat.example.com failed";
        let redacted = redact_message(message);
        assert!(redacted.contains("`Result::unwrap()`"), "{redacted}");
        assert!(redacted.contains("`Err`"), "{redacted}");
        assert!(!redacted.contains("chat.example.com"), "{redacted}");
    }

    #[test]
    fn keeps_matty_frames_only() {
        let backtrace = "   0: __rustc::rust_begin_unwind\n             at /rustc/abc/library/std/src/panicking.rs:679:5\n   1: core::panicking::panic_fmt\n   2: matty_app::sidebar::SidebarView::render\n             at /home/ada/matty/crates/matty-app/src/sidebar.rs:10:5\n   3: std::rt::lang_start\n";
        let frames = own_frames(backtrace);
        assert_eq!(
            frames,
            vec![
                "2: matty_app::sidebar::SidebarView::render".to_owned(),
                "    at sidebar.rs:10:5".to_owned(),
            ]
        );
    }

    #[test]
    fn a_crash_file_is_reported_once_and_old_ones_go() {
        let dir = tempfile::tempdir().unwrap();
        for seconds in 1_700_000_000..1_700_000_007u64 {
            std::fs::write(
                dir.path()
                    .join(format!("{FILE_PREFIX}{seconds}{NEW_SUFFIX}")),
                format!("Matty panicked {seconds}\n{LOG_HEADING}\nINFO line one\n"),
            )
            .unwrap();
        }
        let pending = take_pending_in(dir.path()).unwrap();
        assert_eq!(pending.summary, "Matty panicked 1700000006");
        assert_eq!(pending.log, vec!["INFO line one".to_owned()]);
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names.len(), KEPT_FILES, "{names:?}");
        assert!(
            names.contains(&format!("{FILE_PREFIX}1700000006{SEEN_SUFFIX}")),
            "{names:?}"
        );
        let next = take_pending_in(dir.path()).unwrap();
        assert_eq!(next.summary, "Matty panicked 1700000005");
    }

    #[test]
    fn a_summary_does_not_name_the_home_folder() {
        let home = crate::report::home_dir().unwrap();
        let place = format!("{home}/.cargo/registry/src/index/lib-1.0.0/src/lib.rs:10:5");
        let summary = summary("main", &place, "index out of bounds", "");
        assert!(!summary.contains(&home), "{summary}");
        assert!(
            summary.contains("~/.cargo/registry/src/index/lib-1.0.0/src/lib.rs:10:5"),
            "{summary}"
        );
    }

    #[test]
    fn summary_names_the_place_and_version() {
        let summary = summary("main", "src/sidebar.rs:10:5", "index out of bounds", "");
        assert!(summary.contains(crate::VERSION), "{summary}");
        assert!(summary.contains("src/sidebar.rs:10:5"), "{summary}");
        assert!(summary.contains("index out of bounds"), "{summary}");
    }
}
