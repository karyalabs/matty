//! The anonymous usage count's app side (docs/usage-count.md): once a UTC
//! day, while the `usage_count` setting is on, Matty sends the site's
//! Worker its version, its platform, whether a server is signed in, and
//! whether this is the install's first count ever, this week or this
//! month. Nothing identifies the install; `matty_update::usage` explains
//! how the totals still come out.
//!
//! Nothing is sent until an hour after the person was told: on the
//! welcome card for a new install, in the release notes for one that
//! updates into counting ([`told`]). Nothing ever goes out from a debug
//! build, a preview, the web demo or `matty --offline`.
//! `MATTY_NO_USAGE_COUNT` or `DO_NOT_TRACK` in the environment, the
//! variables only our test runs set (`usage::TEST_VARS`), or a browser that
//! asks sites not to track, turn it off and grey out the setting
//! ([`blocked_by`]).

use std::time::Duration;

use gpui_kit::App;
use matty_update::usage::{self, Ping};

use crate::settings::{Settings, SettingsStore};

/// How often a running app looks whether a count is due. Only times are
/// compared. The hour after the notice starts some time after launch, so
/// looking once an hour would just miss its end and count a new install an
/// hour late, which a browser tab may not live to see.
const RECHECK: Duration = Duration::from_secs(5 * 60);
/// How long a count that did not go out waits before it is tried again.
const RETRY: Duration = Duration::from_secs(60 * 60);
/// What the count sends, in words, on the site's privacy page.
pub(crate) const PRIVACY_URL: &str = "https://karyalabs.dev/matty/privacy#usage-count";

/// Whether this build counts at all: release builds, outside previews, the
/// web demo and `--offline`.
fn build_counts() -> bool {
    !cfg!(debug_assertions) && !crate::preview::enabled() && !crate::offline()
}

/// What outside Matty turns the count off here, if anything does: the
/// environment variable's name, or in a browser the name of its signal.
pub(crate) fn blocked_by() -> Option<&'static str> {
    #[cfg(not(target_family = "wasm"))]
    return usage::opted_out_by_env();
    #[cfg(target_family = "wasm")]
    {
        // Read by name: web-sys has neither property.
        let navigator = web_sys::window()?.navigator();
        let read = |name: &str| js_sys::Reflect::get(&navigator, &name.into()).ok();
        usage::browser_signal(
            read("globalPrivacyControl").and_then(|value| value.as_bool()),
            read("doNotTrack")
                .and_then(|value| value.as_string())
                .as_deref(),
        )
    }
}

/// Now, in Unix seconds.
fn now() -> u64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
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
    if store.read(cx).get().usage.from_before == Some(true) {
        told(cx);
    }
    cx.spawn(async move |cx| {
        loop {
            let mut wait = RECHECK;
            // The web demo can open after launch, so this is asked each time.
            let now = now();
            let ping = cx.update(|cx| build_counts().then(|| due(store.read(cx).get(), now)));
            if let Some(ping) = ping.flatten() {
                let sent =
                    matty_sync::io::run(async move { usage::send(usage::PING_URL, &ping).await })
                        .recv()
                        .await;
                match sent {
                    Ok(Ok(())) => cx.update(|cx| {
                        crate::settings::change(cx, |settings| settings.usage.sent(now))
                    }),
                    // A missed day is only a smaller count.
                    Ok(Err(error)) => {
                        tracing::debug!(%error, "the usage count did not go out");
                        wait = RETRY;
                    }
                    Err(_) => return,
                }
            }
            cx.background_executor().timer(wait).await;
        }
    })
    .detach();
}

/// The count to send at `now`, if one is due and allowed: the setting is
/// on, nothing outside Matty turns it off ([`blocked_by`]), and the notice showed at
/// least `usage::GRACE` ago.
fn due(settings: &Settings, now: u64) -> Option<Ping> {
    due_unless(blocked_by().is_some(), settings, now)
}

/// [`due`] with what is outside Matty passed in, so that a test does not
/// depend on the environment it runs in.
fn due_unless(blocked: bool, settings: &Settings, now: u64) -> Option<Ping> {
    if !settings.usage_count || blocked {
        return None;
    }
    let (new, week, month) = settings.usage.due(now)?;
    Some(Ping {
        version: crate::VERSION.to_owned(),
        os: usage::os(),
        signed_in: !settings.servers.is_empty(),
        new,
        week,
        month,
    })
}

/// Notes that the person has been told about the count, which starts the
/// hour before the first one may go out. New installs are told on the
/// welcome card ([`crate::welcome`]); installs that update
/// into counting, by the release notes, from their first launch.
pub(crate) fn told(cx: &mut App) {
    if !build_counts() {
        return;
    }
    let store = SettingsStore::global(cx);
    if store.read(cx).get().usage.was_told() {
        return;
    }
    crate::settings::change(cx, |settings| settings.usage.told(now()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_it_off_blocks_the_count_after_the_hour_too() {
        let shown = 1_797_811_200;
        let mut settings = Settings::default();
        settings.usage.launched(false);
        settings.usage.told(shown);
        // Not `due`: MATTY_NO_USAGE_COUNT or DO_NOT_TRACK in the
        // environment of whoever runs the tests would answer for it.
        let due = |settings: &Settings, now| due_unless(false, settings, now);
        assert!(
            due(&settings, shown + 300).is_none(),
            "a restart in the hour"
        );
        assert!(due(&settings, shown + usage::GRACE).is_some());
        assert!(
            due_unless(true, &settings, shown + usage::GRACE).is_none(),
            "turned off from outside Matty"
        );
        settings.usage_count = false;
        assert!(due(&settings, shown + usage::GRACE).is_none());
        assert!(due(&settings, shown + 3 * 86_400).is_none());
    }

    #[test]
    fn importing_settings_never_turns_the_count_back_on() {
        let mut here = Settings {
            usage_count: false,
            ..Settings::default()
        };
        let elsewhere = Settings::default();
        assert!(!here.with_imported(elsewhere.clone()).usage_count);
        here.usage_count = true;
        let mut off = elsewhere;
        off.usage_count = false;
        assert!(!here.with_imported(off).usage_count);
    }
}
