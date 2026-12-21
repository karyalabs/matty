//! The anonymous usage count's app side (docs/usage-count.md): once a UTC
//! day, while the `usage_count` setting is on, Matty sends the site's
//! Worker its version, its platform, whether a server is signed in, and
//! whether this is the install's first count ever, this week or this
//! month. Nothing identifies the install; `matty_update::usage` explains
//! how the totals still come out.
//!
//! Nothing is sent before the person has seen the one-time notice
//! ([`tell`]), and nothing ever from a debug build, a preview, the web demo
//! or `matty --offline`. `MATTY_NO_USAGE_COUNT` or `DO_NOT_TRACK` in the
//! environment turn it off and grey out the setting.

use std::time::Duration;

use gpui_kit::{App, Entity};
use matty_update::usage::{self, Ping};

use crate::settings::SettingsStore;
use crate::t;
use crate::ui::toast::{Notice, ToastState};

/// How often a running app looks whether a new day needs counting. Only
/// the date is compared; the network is used once a day at most.
const RECHECK: Duration = Duration::from_secs(60 * 60);
/// The notice's toast id.
const NOTICE: &str = "usage.notice";
/// What the count sends, in words, on the site's privacy page.
pub(crate) const PRIVACY_URL: &str = "https://karyalabs.dev/matty/privacy#usage-count";

/// Whether this build counts at all: release builds, outside previews, the
/// web demo and `--offline`.
fn build_counts() -> bool {
    !cfg!(debug_assertions) && !crate::preview::enabled() && !crate::offline()
}

/// Today's day number in UTC.
fn today() -> i64 {
    let now = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    usage::day_of(now)
}

/// Starts counting for the life of the app. Call before the main window
/// opens, which records this version as the last one to run.
pub(crate) fn start(cx: &mut App) {
    if !build_counts() {
        return;
    }
    let store = SettingsStore::global(cx);
    store.update(cx, |store, cx| {
        let settings = store.get();
        let ran_before = settings.last_version.is_some()
            || settings.welcome_seen
            || !settings.servers.is_empty();
        let mut state = settings.usage;
        if state.launched(ran_before) {
            store.update(cx, |settings| settings.usage = state);
        }
    });
    cx.spawn(async move |cx| {
        loop {
            if let Some((today, ping)) = cx.update(|cx| due(&store, cx)) {
                let sent =
                    matty_sync::io::run(async move { usage::send(usage::PING_URL, &ping).await })
                        .recv()
                        .await;
                match sent {
                    Ok(Ok(())) => cx.update(|cx| {
                        store.update(cx, |store, cx| {
                            store.update(cx, |settings| settings.usage.sent(today))
                        })
                    }),
                    // Tried again on the next look; a missed day is only a
                    // smaller count.
                    Ok(Err(error)) => tracing::debug!(%error, "the usage count did not go out"),
                    Err(_) => return,
                }
            }
            cx.background_executor().timer(RECHECK).await;
        }
    })
    .detach();
}

/// The count to send now, with its day, if one is due and allowed.
fn due(store: &Entity<SettingsStore>, cx: &App) -> Option<(i64, Ping)> {
    let settings = store.read(cx).get();
    if !settings.usage_count || !settings.usage.told || usage::opted_out_by_env().is_some() {
        return None;
    }
    let today = today();
    let (new, week, month) = settings.usage.due(today)?;
    Some((
        today,
        Ping {
            version: crate::VERSION.to_owned(),
            os: usage::os(),
            signed_in: !settings.servers.is_empty(),
            new,
            week,
            month,
        },
    ))
}

/// Says once, in a toast, that Matty counts itself and how to turn that
/// off, before the first count goes out. `MATTY_PREVIEW=usage` shows it.
pub(crate) fn tell(toasts: &Entity<ToastState>, cx: &mut App) {
    let preview = std::env::var("MATTY_PREVIEW").as_deref() == Ok("usage");
    let store = SettingsStore::global(cx);
    let settings = store.read(cx).get();
    let needed = build_counts()
        && settings.usage_count
        && !settings.usage.told
        && usage::opted_out_by_env().is_none();
    if !preview && !needed {
        return;
    }
    let turn_off = store.clone();
    let notice = Notice::new(t!("usage-notice"))
        .description(t!("usage-notice-detail"))
        .action(t!("usage-notice-off"), move |_, cx| {
            turn_off.update(cx, |store, cx| {
                store.update(cx, |settings| settings.usage_count = false)
            })
        })
        .cancel(t!("usage-notice-ok"))
        .persistent();
    toasts.update(cx, |toasts, cx| toasts.push(NOTICE, notice, cx));
    if !preview {
        store.update(cx, |store, cx| {
            store.update(cx, |settings| settings.usage.told = true)
        });
    }
}
