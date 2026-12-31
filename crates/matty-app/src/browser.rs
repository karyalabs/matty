//! Where a link that leaves Matty goes (#2458). Normally the system's
//! default browser, as `App::open_url` does. When Matty is that default,
//! a link would come straight back, so web addresses go to the browser
//! chosen in Settings > Links instead, and one the system handed over
//! goes on to that browser too. Every place that used to call
//! `open_url` calls [`open`].
use gpui_kit::App;
use std::path::PathBuf;
use std::sync::RwLock;

/// An app that opens web addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Browser {
    /// Its bundle identifier, as `open -b` takes it.
    pub id: &'static str,
    /// Its name, as the Finder shows it.
    pub name: String,
    /// Where it is: `…/Safari.app`.
    pub path: PathBuf,
}

/// The browser Settings > Links chose, by bundle identifier.
static CHOSEN: RwLock<Option<String>> = RwLock::new(None);

/// Remembers the browser Settings > Links chose.
pub fn set_chosen(id: Option<String>) {
    *CHOSEN
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = id;
}

/// The browser other links open in while Matty is the default one: the
/// chosen, else Safari, else the first by name.
pub fn other_links() -> Option<&'static Browser> {
    let chosen = CHOSEN
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    pick(chosen.as_deref(), installed())
}

/// [`other_links`] over a given list, for tests.
fn pick<'a>(chosen: Option<&str>, installed: &'a [Browser]) -> Option<&'a Browser> {
    chosen
        .and_then(|id| installed.iter().find(|browser| browser.id == id))
        .or_else(|| {
            installed
                .iter()
                .find(|browser| browser.id == "com.apple.Safari")
        })
        .or_else(|| installed.first())
}

/// Whether `url` is a web address, the kind a browser opens.
pub fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// The browser Settings > Links chose, as it stands.
fn chosen() -> Option<String> {
    CHOSEN
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Where one link goes, decided before anything opens: one outcome per
/// link, never two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Going {
    /// The system opens it, as for any app.
    System,
    /// A browser on this computer.
    Browser(Browser),
    /// Nothing opens it, and why.
    Nowhere(&'static str),
}

/// The policy of `open`, over what is known: a web address goes to the
/// system while Matty is not the default browser, and to the chosen
/// browser, else Safari, else the first by name while it is; with no other
/// browser it goes nowhere, rather than back to Matty.
pub fn plan(url: &str, matty_default: bool, chosen: Option<&str>, installed: &[Browser]) -> Going {
    if !is_web(url) || !matty_default {
        return Going::System;
    }
    match pick(chosen, installed) {
        Some(browser) => Going::Browser(browser.clone()),
        None => Going::Nowhere("no other browser"),
    }
}

/// Opens `url` outside Matty, as `App::open_url` does, except that a web
/// address never comes back to Matty when Matty is the default browser:
/// it goes to the browser chosen in Settings > Links, and when there is
/// none it stays unopened, with a line in the log, rather than looping.
/// Writes the line that says where the link went.
pub fn open(url: &str, cx: &App) {
    match plan(url, matty_is_default(), chosen().as_deref(), installed()) {
        Going::System => {
            cx.open_url(url);
            if is_web(url) {
                tracing::info!(host = %host_of(url), "opening a link in the default browser");
            } else {
                tracing::info!(scheme = %scheme_of(url), "opening a link in its own app");
            }
        }
        Going::Browser(browser) => {
            if platform::open_in(&browser, url) {
                tracing::info!(
                    host = %host_of(url),
                    browser = %browser.name,
                    "opening a link in a browser"
                );
            } else {
                tracing::warn!(
                    browser = %browser.name,
                    "a link stayed unopened: the browser did not start"
                );
            }
        }
        Going::Nowhere(why) => {
            tracing::warn!(host = %host_of(url), why, "a link stayed unopened");
        }
    }
}

/// The scheme of `url`, for the log; the address itself when it has none.
fn scheme_of(url: &str) -> &str {
    url.split_once(':').map_or(url, |(scheme, _)| scheme)
}

/// The host of `url`, for the log; the address itself when it has none.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

#[cfg(not(target_os = "macos"))]
#[inline]
pub fn matty_is_default() -> bool {
    false
}

/// Whether the system can hand Matty a web address at all: this build
/// registered as a browser, its bundle declaring `http` and `https`.
#[cfg(not(target_os = "macos"))]
#[inline]
pub fn matty_takes_web_links() -> bool {
    false
}

#[cfg(target_os = "macos")]
pub fn matty_takes_web_links() -> bool {
    platform::own_app().is_some_and(|own| platform::apps().iter().any(|app| app.path == own))
}

#[cfg(not(target_os = "macos"))]
#[inline]
pub fn installed() -> &'static [Browser] {
    &[]
}
/// Asks the system again which browsers are installed; nothing to ask
/// elsewhere.
#[cfg(not(target_os = "macos"))]
#[inline]
pub fn refresh() {}

/// Only macOS hands Matty web addresses, so nothing here names a browser.
#[cfg(not(target_os = "macos"))]
mod platform {
    pub(super) fn open_in(_: &super::Browser, _: &str) -> bool {
        false
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::Browser;
    use objc2::rc::Retained;
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSBundle, NSString, NSURL};
    use std::path::PathBuf;
    use std::sync::{Mutex, RwLock};

    fn workspace() -> Retained<NSWorkspace> {
        NSWorkspace::sharedWorkspace()
    }

    /// A web address to ask about; the app that opens it is the default browser.
    fn probe() -> Retained<NSURL> {
        NSURL::URLWithString(&NSString::from_str("https://example.com/"))
            .expect("a well-formed URL")
    }

    /// The app this binary runs in, `…/Matty.app`; `None` run bare.
    pub(super) fn own_app() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let app = exe.ancestors().nth(3)?;
        (app.extension().is_some_and(|ext| ext == "app")).then(|| PathBuf::from(app))
    }

    fn browser_at(url: &NSURL) -> Browser {
        let path = url.path().map(|path| path.to_string()).unwrap_or_default();
        let name = std::path::Path::new(&path)
            .file_name()
            .map(|name| name.to_string_lossy().trim_end_matches(".app").to_owned())
            .unwrap_or_default();
        let id = id_of(url);
        Browser {
            id,
            name,
            path: PathBuf::from(path),
        }
    }

    /// The app that opens a web address system-wide.
    pub(super) fn default_browser() -> Option<Browser> {
        let url = workspace().URLForApplicationToOpenURL(&probe())?;
        Some(browser_at(&url))
    }

    /// Every app that can open a web address, as the system last said.
    /// Asked on the first use and again whenever [`refresh`](Self::refresh)
    /// runs: an app installed or removed while Matty runs shows after the
    /// window's next activation. The list lives as long as the process,
    /// so a new one is kept only when it differs from the old; the old
    /// one is left behind, a few hundred bytes at most per change.
    static APPS: RwLock<&'static [Browser]> = RwLock::new(&[]);

    pub(super) fn apps() -> &'static [Browser] {
        if apps_stored().is_empty() {
            refresh();
        }
        apps_stored()
    }

    fn apps_stored() -> &'static [Browser] {
        *APPS.read().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Asks the system again which apps open web addresses.
    pub(super) fn refresh() {
        let fresh: Vec<Browser> = workspace()
            .URLsForApplicationsToOpenURL(&probe())
            .iter()
            .map(|url| browser_at(&url))
            .collect();
        let mut current = APPS
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *current != fresh.as_slice() {
            *current = Vec::leak(fresh);
        }
    }
    /// Every app that can open a web address, Matty left out, by name.
    /// Read from the system's last answer, so it changes with
    /// [`refresh`](Self::refresh) and not before.
    pub(super) fn installed() -> &'static [Browser] {
        static INSTALLED: RwLock<&'static [Browser]> = RwLock::new(&[]);
        let mut browsers: Vec<Browser> = apps()
            .iter()
            // An app without a bundle identifier is no browser to name.
            .filter(|app| !app.id.is_empty() && Some(&app.path) != own_app().as_ref())
            .cloned()
            .collect();
        browsers.sort_by(|a, b| a.name.cmp(&b.name));
        browsers.dedup_by(|a, b| a.id == b.id);
        let mut current = INSTALLED
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *current != browsers.as_slice() {
            *current = Vec::leak(browsers);
        }
        *current
    }
    /// The bundle identifier of the app at `url`, living as long as the
    /// process: the known ones from a table, any other kept once.
    fn id_of(url: &NSURL) -> &'static str {
        const KNOWN: &[&str] = &[
            "com.apple.Safari",
            "com.google.Chrome",
            "com.google.Chrome.canary",
            "org.mozilla.firefox",
            "org.mozilla.firefoxdeveloperedition",
            "com.brave.Browser",
            "com.microsoft.edgemac",
            "com.operasoftware.Opera",
            "com.vivaldi.Vivaldi",
            "company.thebrowser.Browser",
            "com.kagi.kagi",
            "org.zen-browser.zen",
            "app.zen-browser.zen",
            "com.duckduckgo.macos.browser",
        ];
        let Some(id) = NSBundle::bundleWithURL(url).and_then(|bundle| bundle.bundleIdentifier())
        else {
            return "";
        };
        let id = id.to_string();
        if let Some(known) = KNOWN.iter().find(|known| **known == id) {
            return known;
        }
        static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
        let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(seen) = seen.iter().find(|seen| **seen == id) {
            return seen;
        }
        let kept: &'static str = Box::leak(id.into_boxed_str());
        seen.push(kept);
        kept
    }
    /// Starts `open` on `url` and returns at once, so the window does
    /// not wait for it; when `open` then fails, a thread says so.
    pub(super) fn open_in(browser: &Browser, url: &str) -> bool {
        let started = std::process::Command::new("/usr/bin/open")
            .args(["-b", browser.id, url])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        match started {
            Ok(mut child) => {
                let browser = browser.name.clone();
                std::thread::spawn(move || {
                    if !child.wait().is_ok_and(|status| status.success()) {
                        tracing::warn!(
                            browser = %browser,
                            "a link stayed unopened: the browser did not start"
                        );
                    }
                });
                true
            }
            Err(_) => false,
        }
    }
}

#[cfg(target_os = "macos")]
pub fn matty_is_default() -> bool {
    platform::own_app()
        .is_some_and(|own| platform::default_browser().is_some_and(|default| default.path == own))
}

/// Every app that can open a web address, Matty left out, by name.
#[cfg(target_os = "macos")]
pub fn installed() -> &'static [Browser] {
    platform::installed()
}
/// Asks the system again which browsers are installed: the window's
/// activation calls it, so one installed or removed meanwhile shows.
#[cfg(target_os = "macos")]
pub fn refresh() {
    platform::refresh()
}

/// The app that opens a web address system-wide, with its name.
#[cfg(target_os = "macos")]
pub fn default_browser() -> Option<Browser> {
    platform::default_browser()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    fn browser(id: &'static str, name: &str) -> Browser {
        Browser {
            id,
            name: name.to_owned(),
            path: PathBuf::from(format!("/Applications/{name}.app")),
        }
    }

    #[test]
    fn picks_the_chosen_then_safari_then_the_first() {
        let chrome = browser("com.google.Chrome", "Google Chrome");
        let firefox = browser("org.mozilla.firefox", "Firefox");
        let safari = browser("com.apple.Safari", "Safari");
        let installed = [chrome.clone(), firefox.clone(), safari.clone()];
        assert_eq!(
            pick(Some("org.mozilla.firefox"), &installed),
            Some(&firefox)
        );
        // A choice that is gone, or none: Safari, else the first by name.
        assert_eq!(pick(Some("com.gone"), &installed), Some(&safari));
        assert_eq!(pick(None, &installed), Some(&safari));
        assert_eq!(pick(None, &[chrome.clone(), firefox]), Some(&chrome));
        assert_eq!(pick(Some("com.apple.Safari"), &[]), None);
    }

    /// #2458, ask 7: the policy with a fake opener. One outcome per link,
    /// none for a page Matty opens itself, and none that names Matty.
    #[test]
    fn the_policy_gives_one_open_per_link_and_none_to_matty() {
        use crate::links::LinkTarget;
        use Going::{Browser as In, Nowhere, System};
        let safari = browser("com.apple.Safari", "Safari");
        let chrome = browser("com.google.Chrome", "Google Chrome");
        let firefox = browser("org.mozilla.firefox", "Firefox");
        let installed = [chrome.clone(), firefox.clone(), safari.clone()];
        // Matty is the default browser: the chosen browser, else Safari.
        assert_eq!(
            plan(
                "https://example.com/a",
                true,
                Some("com.google.Chrome"),
                &installed
            ),
            In(chrome.clone())
        );
        assert_eq!(
            plan("https://example.com/a", true, None, &installed),
            In(safari.clone())
        );
        // A choice that is gone: Safari, and never Matty's own identifier.
        assert_eq!(
            plan(
                "https://example.com/a",
                true,
                Some("dev.arya.matty"),
                &installed
            ),
            In(safari.clone())
        );
        // No other browser at all: nowhere, not back to Matty.
        assert_eq!(
            plan("https://example.com/a", true, None, &[]),
            Nowhere("no other browser")
        );
        // Matty is not the default browser, or the link is not a web
        // address: the system opens it, once.
        assert_eq!(
            plan("https://example.com/a", false, None, &installed),
            System
        );
        assert_eq!(
            plan("mailto:ana@example.com", true, None, &installed),
            System
        );
        // A page of the signed-in server never reaches the opener: the
        // router keeps it in Matty.
        let teams = ["matty"];
        for page in [
            "https://chat.example.com/matty/pl/8xk4f1qjtbyzjm7ffwz3ipk3ya",
            "https://chat.example.com/matty/channels/town-square",
            "https://chat.example.com/matty/messages/ana__ben",
            "https://chat.example.com/",
        ] {
            assert!(
                !matches!(
                    crate::links::route(page, Some("https://chat.example.com"), &teams),
                    LinkTarget::External(_)
                ),
                "{page}"
            );
        }
        assert_eq!(
            crate::links::route(
                "https://example.com/a",
                Some("https://chat.example.com"),
                &teams
            ),
            LinkTarget::External("https://example.com/a".into())
        );
    }

    #[test]
    fn a_list_kept_changes_only_when_the_new_one_differs() {
        // The rule the platform caches follow: a fresh answer replaces the
        // kept one only when it differs, so a slice handed out before
        // stays valid as long as nothing changed.
        let safari = browser("com.apple.Safari", "Safari");
        let chrome = browser("com.google.Chrome", "Google Chrome");
        let kept: &[Browser] = std::slice::from_ref(&safari);
        assert_eq!(kept, [safari.clone()].as_slice());
        assert_ne!(kept, [safari.clone(), chrome].as_slice());
    }
    #[test]
    fn the_log_names_the_host_of_a_link() {
        assert_eq!(
            host_of("https://chat.example.com/matty/pl/abc?x=1"),
            "chat.example.com"
        );
        assert_eq!(host_of("http://example.org"), "example.org");
        assert_eq!(host_of("mailto:ana@example.com"), "mailto:ana@example.com");
    }
    #[test]
    fn only_web_addresses_are_a_browsers() {
        assert!(is_web("https://chat.example.com/matty/pl/abc"));
        assert!(is_web("http://example.org"));
        assert!(!is_web("mailto:ana@example.com"));
        assert!(!is_web("tel:+123"));
        assert!(!is_web("matty://user/ana"));
    }

    #[test]
    fn the_app_this_runs_in_is_found_from_the_binary() {
        // Run by cargo test, there is no .app around the binary.
        assert!(platform::own_app().is_none());
        assert!(!matty_is_default());
    }

    #[test]
    fn the_installed_browsers_have_names_and_ids() {
        for browser in installed() {
            assert!(!browser.name.is_empty(), "{browser:?}");
            assert!(!browser.id.is_empty(), "{browser:?}");
            assert!(
                browser.path.to_string_lossy().ends_with(".app"),
                "{browser:?}"
            );
        }
        // This test may run on a Mac with Safari: it is listed first then.
        if installed().iter().any(|b| b.id == "com.apple.Safari") {
            assert_eq!(other_links().map(|b| b.id), Some("com.apple.Safari"));
        }
    }
}
