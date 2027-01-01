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

use gpui_kit::SharedString;
use jiff::{Timestamp, Zoned, civil::Date, tz::TimeZone};
use serde::{Deserialize, Serialize};
use web_time::Instant;

use crate::{i18n, t};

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

/// The months from January, 1, and the weekdays from Sunday, 0, by name.
pub fn month(month: u8) -> SharedString {
    i18n::text(&format!("month-{}", month.clamp(1, 12)), &[])
}

pub fn month_short(month: u8) -> SharedString {
    i18n::text(&format!("month-short-{}", month.clamp(1, 12)), &[])
}

pub fn weekday(weekday: u8) -> SharedString {
    i18n::text(&format!("weekday-{}", weekday % 7), &[])
}

pub fn weekday_short(weekday: u8) -> SharedString {
    i18n::text(&format!("weekday-short-{}", weekday % 7), &[])
}

/// The head of a calendar's column: "We".
pub fn weekday_min(weekday: u8) -> SharedString {
    i18n::text(&format!("weekday-min-{}", weekday % 7), &[])
}

/// The weekday of `date` in few letters: "Wed".
pub fn weekday_of(date: Date) -> SharedString {
    weekday_short(sunday_based(date))
}

fn sunday_based(date: Date) -> u8 {
    date.weekday().to_sunday_zero_offset().unsigned_abs()
}

/// A date in full: "Tuesday, December 16, 2026", without the weekday or
/// year when they are not wanted. ISO dates always carry the year.
pub fn long_date(date: Date, on_weekday: bool, with_year: bool) -> String {
    let style = date_style();
    if let Some(known) = LAST_LONG_DATES.with(|last| {
        let last = last.borrow();
        let same = |entry: &&LongDate| entry.0 == (date, on_weekday, with_year, style);
        last.iter().find(same).map(|entry| entry.1.clone())
    }) {
        return known;
    }
    let (day, year) = (date.day(), date.year());
    let month = || month(date.month().unsigned_abs()).to_string();
    let written = match (style, with_year) {
        (DateStyle::MonthFirst, true) => t!(
            "date-month-first-year",
            month = month(),
            day = day,
            year = year
        ),
        (DateStyle::MonthFirst, false) => t!("date-month-first", month = month(), day = day),
        (DateStyle::DayFirst, true) => t!(
            "date-day-first-year",
            month = month(),
            day = day,
            year = year
        ),
        (DateStyle::DayFirst, false) => t!("date-day-first", month = month(), day = day),
        (DateStyle::Iso, _) => date.to_string().into(),
    };
    let written = match on_weekday {
        true => t!(
            "date-on-weekday",
            weekday = weekday(sunday_based(date)).to_string(),
            date = written.to_string()
        ),
        false => written,
    }
    .to_string();
    LAST_LONG_DATES.with(|last| {
        let mut last = last.borrow_mut();
        last.truncate(3);
        let wanted = (date, on_weekday, with_year, style);
        last.insert(0, (wanted, written.clone()));
    });
    written
}

/// Forgets the dates written in another language.
pub(crate) fn forget_long_dates() {
    LAST_LONG_DATES.with(|last| last.borrow_mut().clear());
}

type LongDate = ((Date, bool, bool, DateStyle), String);

thread_local! {
    /// The last few dates written. A channel's messages are read day by day,
    /// each with its date in two forms.
    static LAST_LONG_DATES: RefCell<Vec<LongDate>> = const { RefCell::new(Vec::new()) };
}

/// A date in few letters: "Dec 16", "16 Dec" or "12-16".
pub fn short_date(date: Date) -> String {
    let month = || month_short(date.month().unsigned_abs()).to_string();
    let day = date.day();
    match date_style() {
        DateStyle::MonthFirst => t!("date-short-month-first", month = month(), day = day),
        DateStyle::DayFirst => t!("date-short-day-first", month = month(), day = day),
        DateStyle::Iso => format!("{:02}-{day:02}", date.month()).into(),
    }
    .to_string()
}

/// A month and its year in few letters: "Dec 2025".
pub fn short_month(date: Date) -> SharedString {
    let month = month_short(date.month().unsigned_abs()).to_string();
    t!("date-short-month-year", month = month, year = date.year())
}

/// [`short_date`] after its weekday: "Wed Dec 16".
pub fn day_and_date(date: Date) -> String {
    let weekday = weekday_of(date).to_string();
    t!(
        "date-short-on-weekday",
        weekday = weekday,
        date = short_date(date)
    )
    .to_string()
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

/// How long ago something was, in the largest unit that fits.
pub(crate) enum Ago {
    /// Under a minute, or ahead of this computer's clock.
    Now,
    Minutes(i64),
    Hours(i64),
    /// By the calendar, with the day it was: 0 when it was a day ago over a
    /// change of the clocks.
    Days(i64, Date),
}

/// How long before `now` the moment `millis` (Unix milliseconds) was;
/// `None` when it is unknown.
pub(crate) fn ago(millis: i64, now: &Zoned) -> Option<Ago> {
    let at = Timestamp::from_millisecond(millis)
        .ok()
        .filter(|_| millis > 0)?;
    let minutes = (now.timestamp().as_second() - at.as_second()) / 60;
    Some(match minutes {
        ..1 => Ago::Now,
        1..60 => Ago::Minutes(minutes),
        60..1440 => Ago::Hours(minutes / 60),
        _ => {
            let day = at.to_zoned(now.time_zone().clone()).date();
            let days = now.date().since(day).map_or(0, |span| span.get_days());
            Ago::Days(days.into(), day)
        }
    })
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
