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
//! Turned off by the `usage_count` setting, by [`OPT_OUT_VARS`] in the
//! environment, and in every debug build. Plain Rust with no GPUI; the app
//! decides when to call [`send`].

use serde::{Deserialize, Serialize};

/// Where the count goes: the Matty site's Worker (`site/worker.js`).
pub const PING_URL: &str = "https://karyalabs.dev/matty/api/ping";

/// Environment variables that turn the count off for everyone who runs
/// Matty with them set to anything but empty or `0`, so an IT department
/// can turn it off for a whole team. `DO_NOT_TRACK` is the
/// <https://consoledonottrack.com> convention many command-line tools honor.
pub const OPT_OUT_VARS: [&str; 2] = ["MATTY_NO_USAGE_COUNT", "DO_NOT_TRACK"];

/// The environment variable among [`OPT_OUT_VARS`] that turns the count
/// off here, if one does. Always `None` in a browser.
pub fn opted_out_by_env() -> Option<&'static str> {
    OPT_OUT_VARS.into_iter().find(|name| {
        std::env::var(name).is_ok_and(|value| !value.trim().is_empty() && value.trim() != "0")
    })
}

/// What an install remembers about its own counting: two dates and two
/// flags, nothing else. Days are counted from 1970-01-01 in UTC.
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
    /// The person has been told about the count, in the app; the first
    /// count waits for that.
    pub told: bool,
}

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

    /// The flags for the count to send on `today`: whether it is this
    /// install's first ever, its first this week and its first this month.
    /// `None` when this install already counted itself today.
    pub fn due(&self, today: i64) -> Option<(bool, bool, bool)> {
        if self.last_day == Some(today) {
            return None;
        }
        let new = self.first_day.is_none() && self.from_before != Some(true);
        let week = self.last_day.is_none_or(|last| week(last) != week(today));
        let month = self.last_day.is_none_or(|last| month(last) != month(today));
        Some((new, week, month))
    }

    /// Records that the count for `today` went out.
    pub fn sent(&mut self, today: i64) {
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

    #[test]
    fn a_new_install_counts_once_a_day_and_flags_its_firsts() {
        let mut state = UsageState::default();
        assert!(state.launched(false));
        assert_eq!(state.due(MONDAY), Some((true, true, true)));
        state.sent(MONDAY);
        assert_eq!(state.due(MONDAY), None);
        assert_eq!(state.due(MONDAY + 1), Some((false, false, false)));
        state.sent(MONDAY + 1);
        assert_eq!(state.due(MONDAY + 7), Some((false, true, false)));
        state.sent(MONDAY + 7);
        assert_eq!(state.due(MONDAY + 11), Some((false, false, true)));
        assert_eq!(state.first_day, Some(MONDAY));
    }

    #[test]
    fn only_the_first_launch_decides_whether_an_install_is_new() {
        let mut updated = UsageState::default();
        assert!(updated.launched(true));
        assert_eq!(updated.due(MONDAY), Some((false, true, true)));
        // A new install that could not count on its first launch is still
        // new on its second, though Matty has run here by then.
        let mut fresh = UsageState::default();
        fresh.launched(false);
        assert!(!fresh.launched(true));
        assert_eq!(fresh.due(MONDAY), Some((true, true, true)));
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
