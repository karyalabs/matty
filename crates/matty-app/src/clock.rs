//! The user's local time zone, looked up once a minute rather than on
//! every call.
//!
//! `jiff::Zoned::now()` and `TimeZone::system()` ask the platform for the
//! time zone each time. In the browser that builds an
//! `Intl.DateTimeFormat`, about a millisecond each, and several views do
//! it while they draw: about 3% of the main thread's work while switching
//! channels (#818). Changing the zone while Matty runs still shows within a
//! minute.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use jiff::{Timestamp, Zoned, civil::Date, tz::TimeZone};
use serde::{Deserialize, Serialize};
use web_time::Instant;

/// How long a looked-up zone is kept.
const KEEP: Duration = Duration::from_secs(60);

thread_local! {
    static ZONE: RefCell<Option<(TimeZone, Instant)>> = const { RefCell::new(None) };
    static DATE_STYLE: Cell<DateStyle> = const { Cell::new(DateStyle::MonthFirst) };
}

/// How dates read: "December 16", "16 December" or "2026-12-16" (#2042).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateStyle {
    #[default]
    MonthFirst,
    DayFirst,
    Iso,
}

/// Kept here rather than read from the settings so that code with no `cx`,
/// such as the transcript's day lines, writes dates the user's way too.
pub fn set_date_style(style: DateStyle) {
    DATE_STYLE.with(|current| current.set(style));
}

pub fn date_style() -> DateStyle {
    DATE_STYLE.with(Cell::get)
}

/// A date in full: "Tuesday, December 16, 2026", without the weekday or
/// year when they are not wanted. ISO dates always carry the year.
pub fn long_date(date: Date, weekday: bool, year: bool) -> String {
    let day = match (date_style(), year) {
        (DateStyle::MonthFirst, true) => date.strftime("%B %-d, %Y"),
        (DateStyle::MonthFirst, false) => date.strftime("%B %-d"),
        (DateStyle::DayFirst, true) => date.strftime("%-d %B %Y"),
        (DateStyle::DayFirst, false) => date.strftime("%-d %B"),
        (DateStyle::Iso, _) => date.strftime("%Y-%m-%d"),
    }
    .to_string();
    if weekday {
        format!("{}, {day}", date.strftime("%A"))
    } else {
        day
    }
}

/// A date in few letters: "Dec 16", "16 Dec" or "12-16".
pub fn short_date(date: Date) -> String {
    match date_style() {
        DateStyle::MonthFirst => date.strftime("%b %-d"),
        DateStyle::DayFirst => date.strftime("%-d %b"),
        DateStyle::Iso => date.strftime("%m-%d"),
    }
    .to_string()
}

/// [`short_date`] after its weekday: "Wed Dec 16".
pub fn day_and_date(date: Date) -> String {
    format!("{} {}", date.strftime("%a"), short_date(date))
}

/// The user's time zone.
pub fn zone() -> TimeZone {
    ZONE.with(|zone| {
        let mut zone = zone.borrow_mut();
        match &*zone {
            Some((tz, at)) if at.elapsed() < KEEP => tz.clone(),
            _ => {
                let tz = TimeZone::system();
                *zone = Some((tz.clone(), Instant::now()));
                tz
            }
        }
    })
}

/// Now, on the user's clock: [`Zoned::now`] without the lookup.
pub fn now() -> Zoned {
    Timestamp::now().to_zoned(zone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn now_is_in_the_system_zone() {
        assert_eq!(now().time_zone(), &TimeZone::system());
        assert!(
            (now().timestamp() - Zoned::now().timestamp())
                .get_seconds()
                .abs()
                < 5
        );
    }

    #[test]
    fn dates_read_the_chosen_way() {
        let date = jiff::civil::date(2026, 12, 16);
        let read = |style| {
            set_date_style(style);
            (
                long_date(date, true, true),
                long_date(date, false, false),
                short_date(date),
            )
        };
        assert_eq!(
            read(DateStyle::MonthFirst),
            (
                "Wednesday, December 16, 2026".into(),
                "December 16".into(),
                "Dec 16".into()
            )
        );
        assert_eq!(
            read(DateStyle::DayFirst),
            (
                "Wednesday, 16 December 2026".into(),
                "16 December".into(),
                "16 Dec".into()
            )
        );
        assert_eq!(
            read(DateStyle::Iso),
            (
                "Wednesday, 2026-12-16".into(),
                "2026-12-16".into(),
                "12-16".into()
            )
        );
        set_date_style(DateStyle::MonthFirst);
    }
}
