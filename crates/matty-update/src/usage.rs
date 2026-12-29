//! The anonymous usage count (docs/usage-count.md): at most once a UTC day,
//! a running Matty tells the site's Worker "one install of this version on
//! this platform was used today", so the project knows how many installs
//! are in use without knowing whose they are.
//!
//! The request carries no identifier at all, not even a random one. Each
//! install remembers only the first and last day it counted itself
//! ([`UsageState`]) and says, in the same request, whether today is also its
//! first count ever, this week or this month. The Worker adds those flags to
//! the day's totals, so daily, weekly and monthly active installs and new
//! installs all come out as sums, and no request can be tied to another.
//! This is how Fedora's `countme` counts systems.
//!
//! Turned off by the `usage_count` setting, by [`OPT_OUT_VARS`] or
//! [`TEST_VARS`] in the environment, by the browser's own signal ([`browser_signal`]), and in
//! every debug build. Plain Rust with no GPUI; the app
//! decides when to call [`send`].

use serde::{Deserialize, Serialize};

/// Where the count goes: the Matty site's Worker (`site/worker.js`).
pub const PING_URL: &str = "https://karyalabs.dev/matty/api/ping";

/// Environment variables that turn the count off for everyone who runs
/// Matty with them set to anything but empty or `0`, so an IT department
/// can turn it off for a whole team. `DO_NOT_TRACK` is the
/// <https://consoledonottrack.com> convention many command-line tools honor.
pub const OPT_OUT_VARS: [&str; 2] = ["MATTY_NO_USAGE_COUNT", "DO_NOT_TRACK"];

/// Environment variables only our own test and measuring runs set: the
/// benchmark's session file and the perf log. They turn the count off like
/// [`OPT_OUT_VARS`]. Such a run often starts from a copy of a signed-in
/// home, and each copy would count as a new install.
pub const TEST_VARS: [&str; 2] = ["MATTY_BENCH_SESSION_FILE", "MATTY_PERF_LOG"];

/// The environment variable among [`OPT_OUT_VARS`] and [`TEST_VARS`] that
/// turns the count off here, if one does. A browser has [`browser_signal`]
/// instead.
pub fn opted_out_by_env() -> Option<&'static str> {
    opted_out_by(|name| std::env::var(name).ok())
}

/// [`opted_out_by_env`], with `read` as the environment.
fn opted_out_by(read: impl Fn(&str) -> Option<String>) -> Option<&'static str> {
    OPT_OUT_VARS.into_iter().chain(TEST_VARS).find(|name| {
        read(name).is_some_and(|value| !value.trim().is_empty() && value.trim() != "0")
    })
}

/// The browser's request not to be tracked that turns the count off on the
/// web, if it makes one, given `navigator.globalPrivacyControl` and
/// `navigator.doNotTrack`: the web's `DO_NOT_TRACK`. Global Privacy Control
/// (<https://www.w3.org/TR/gpc/>) is the current standard. Do Not Track is
/// discontinued, but a browser that still sends it means it.
pub fn browser_signal(
    global_privacy_control: Option<bool>,
    do_not_track: Option<&str>,
) -> Option<&'static str> {
    if global_privacy_control == Some(true) {
        Some("Global Privacy Control")
    } else if do_not_track == Some("1") {
        Some("Do Not Track")
    } else {
        None
    }
}

/// What an install remembers about its own counting: two dates, a flag and
/// the time from which a count may go out, nothing else. Days are counted
/// from 1970-01-01 in UTC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageState {
    /// The day this install first counted itself.
    pub first_day: Option<i64>,
    /// The last day it did.
    pub last_day: Option<i64>,
    /// Whether Matty had run here before this install could count, so an
    /// install that updates into counting is not taken for a new one.
    /// Decided once, on the first launch that counts ([`Self::launched`]).
    pub from_before: Option<bool>,
    /// When the person was told about the count (the welcome screen, or
    /// the release notes of the update that brought it), plus
    /// [`GRACE`], in Unix seconds: no count goes out before then, across
    /// restarts too. `None` until the notice has shown.
    pub send_after: Option<u64>,
}

/// How long after the notice shows the first count waits, so the person
/// can turn it off first.
pub const GRACE: u64 = 60 * 60;

/// One day's count, as the Worker receives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ping {
    /// The Matty version, such as `1.0.1`.
    pub version: String,
    /// `macos`, `windows`, `linux`, `web` or `ios` ([`os`]).
    pub os: &'static str,
    /// At least one server is signed in, so the install is in real use.
    pub signed_in: bool,
    /// This install has never counted itself before.
    pub new: bool,
    /// The first count this week (weeks start on Monday, UTC).
    pub week: bool,
    /// The first count this calendar month (UTC).
    pub month: bool,
}

impl UsageState {
    /// Notes a launch. `ran_before` says Matty had run here before (it
    /// kept a version, saw its welcome or saved a server). Only the first
    /// call decides; it answers whether the state changed.
    pub fn launched(&mut self, ran_before: bool) -> bool {
        if self.from_before.is_some() {
            return false;
        }
        self.from_before = Some(ran_before && self.first_day.is_none());
        true
    }

    /// Records that the notice showed at `now` (Unix seconds). Only the
    /// first time counts.
    pub fn told(&mut self, now: u64) {
        self.send_after.get_or_insert(now.saturating_add(GRACE));
    }

    /// Whether the notice has shown.
    pub fn was_told(&self) -> bool {
        self.send_after.is_some()
    }

    /// The flags for the count to send at `now` (Unix seconds): whether it is this
    /// install's first ever, its first this week and its first this month.
    /// `None` before the notice has shown and [`GRACE`] has passed, and
    /// when this install already counted itself today.
    pub fn due(&self, now: u64) -> Option<(bool, bool, bool)> {
        if self.send_after.is_none_or(|after| now < after) {
            return None;
        }
        let today = day_of(now);
        if self.last_day == Some(today) {
            return None;
        }
        let new = self.first_day.is_none() && self.from_before != Some(true);
        let week = self.last_day.is_none_or(|last| week(last) != week(today));
        let month = self.last_day.is_none_or(|last| month(last) != month(today));
        Some((new, week, month))
    }

    /// Records that the count for `now` (Unix seconds) went out.
    pub fn sent(&mut self, now: u64) {
        let today = day_of(now);
        self.first_day.get_or_insert(today);
        self.last_day = Some(today);
    }
}

/// This platform's name in a [`Ping`].
pub fn os() -> &'static str {
    if cfg!(target_family = "wasm") {
        "web"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else {
        "linux"
    }
}

/// The day number of `unix_seconds`, in UTC.
pub fn day_of(unix_seconds: u64) -> i64 {
    (unix_seconds / 86_400) as i64
}

/// The week `day` falls in, weeks starting on Monday (1970-01-01 was a
/// Thursday).
fn week(day: i64) -> i64 {
    (day + 3).div_euclid(7)
}

/// The year and month `day` falls in (Howard Hinnant's `civil_from_days`).
fn month(day: i64) -> (i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month)
}

impl Ping {
    /// The query the Worker reads. Flags that are off are left out.
    pub fn query(&self) -> Vec<(&'static str, String)> {
        let mut query = vec![("v", self.version.clone()), ("os", self.os.to_owned())];
        for (name, on) in [
            ("signed_in", self.signed_in),
            ("new", self.new),
            ("week", self.week),
            ("month", self.month),
        ] {
            if on {
                query.push((name, "1".to_owned()));
            }
        }
        query
    }
}

/// Sends `ping` to `url` ([`PING_URL`]). A POST with no body and no headers
/// of its own, so a browser sends it without asking the Worker first, and
/// nothing comes back but a status. On the desktop it needs a tokio
/// runtime, such as the app's I/O thread.
pub async fn send(url: &str, ping: &Ping) -> Result<(), String> {
    #[cfg(not(target_family = "wasm"))]
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .user_agent("Matty")
        .build()
        .map_err(|error| error.to_string())?;
    #[cfg(target_family = "wasm")]
    let client = reqwest::Client::new();
    let response = client
        .post(url)
        .query(&ping.query())
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!("the usage counter answered {}", response.status()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-21, a Monday.
    const MONDAY: i64 = 20_808;

    #[test]
    fn dates_fall_in_the_right_week_and_month() {
        assert_eq!(month(0), (1970, 1));
        assert_eq!(month(MONDAY), (2026, 12));
        assert_eq!(month(MONDAY + 11), (2027, 1));
        assert_eq!(month(MONDAY - 21), (2026, 11));
        assert_eq!(week(MONDAY), week(MONDAY + 6));
        assert_ne!(week(MONDAY - 1), week(MONDAY));
        assert_eq!(day_of(1_797_811_200 + 3_600), MONDAY);
    }

    /// Noon UTC on `day`.
    fn at(day: i64) -> u64 {
        day as u64 * 86_400 + 12 * 3_600
    }

    /// A state whose notice showed long before `MONDAY`.
    fn told(ran_before: bool) -> UsageState {
        let mut state = UsageState::default();
        state.launched(ran_before);
        state.told(at(MONDAY - 30));
        state
    }

    #[test]
    fn a_new_install_counts_once_a_day_and_flags_its_firsts() {
        let mut state = told(false);
        assert_eq!(state.due(at(MONDAY)), Some((true, true, true)));
        state.sent(at(MONDAY));
        assert_eq!(state.due(at(MONDAY) + 3_600), None);
        assert_eq!(state.due(at(MONDAY + 1)), Some((false, false, false)));
        state.sent(at(MONDAY + 1));
        assert_eq!(state.due(at(MONDAY + 7)), Some((false, true, false)));
        state.sent(at(MONDAY + 7));
        assert_eq!(state.due(at(MONDAY + 11)), Some((false, false, true)));
        assert_eq!(state.first_day, Some(MONDAY));
    }

    #[test]
    fn nothing_goes_out_until_an_hour_after_the_notice_even_across_restarts() {
        let shown = at(MONDAY);
        let mut state = UsageState::default();
        state.launched(false);
        assert_eq!(state.due(shown), None, "not before the notice");
        state.told(shown);
        // A restart five minutes later reads the saved state again: still
        // nothing, and showing the notice again does not move the time.
        let restarted: UsageState =
            serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        let mut restarted = restarted;
        restarted.told(shown + 300);
        assert_eq!(restarted.due(shown + 300), None);
        assert_eq!(restarted.due(shown + GRACE - 1), None);
        assert_eq!(restarted.due(shown + GRACE), Some((true, true, true)));
    }

    #[test]
    fn only_the_first_launch_decides_whether_an_install_is_new() {
        let updated = told(true);
        assert_eq!(updated.due(at(MONDAY)), Some((false, true, true)));
        // A new install that could not count on its first launch is still
        // new on its second, though Matty has run here by then.
        let mut fresh = told(false);
        assert!(!fresh.launched(true));
        assert_eq!(fresh.due(at(MONDAY)), Some((true, true, true)));
    }

    #[test]
    fn an_opt_out_or_a_test_run_turns_the_count_off() {
        let with = |name: &'static str, value: &'static str| {
            opted_out_by(move |asked| (asked == name).then(|| value.to_owned()))
        };
        assert_eq!(opted_out_by(|_| None), None);
        assert_eq!(with("DO_NOT_TRACK", "0"), None);
        assert_eq!(with("DO_NOT_TRACK", "1"), Some("DO_NOT_TRACK"));
        for name in TEST_VARS {
            assert_eq!(with(name, "/tmp/run/file"), Some(name));
            assert_eq!(with(name, ""), None);
        }
    }

    #[test]
    fn a_browser_that_asks_not_to_be_tracked_is_not_counted() {
        assert_eq!(browser_signal(None, None), None);
        assert_eq!(browser_signal(Some(false), Some("0")), None);
        // Firefox answers this when nothing is set.
        assert_eq!(browser_signal(Some(false), Some("unspecified")), None);
        assert_eq!(browser_signal(None, Some("1")), Some("Do Not Track"));
        assert_eq!(
            browser_signal(Some(true), Some("1")),
            Some("Global Privacy Control")
        );
    }

    #[test]
    fn the_query_carries_only_what_the_docs_list() {
        let ping = Ping {
            version: "1.0.1".into(),
            os: "linux",
            signed_in: true,
            new: false,
            week: true,
            month: false,
        };
        assert_eq!(
            ping.query(),
            vec![
                ("v", "1.0.1".to_owned()),
                ("os", "linux".to_owned()),
                ("signed_in", "1".to_owned()),
                ("week", "1".to_owned()),
            ]
        );
    }
}
