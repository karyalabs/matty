//! Mattermost 11's `date` and `datetime` dialog fields: a calendar, or a
//! calendar and a time, kept between the days the element allows.
//! Submitted as the web app does: `2026-12-02` for a date, and
//! the picked time in UTC as `2026-12-02T14:30:00Z` for a datetime. It is
//! picked in the user's time zone, or in the one the element names.

use gpui_kit::{App, AppContext as _, Context, Entity};
use jiff::{Timestamp, Zoned, civil::Date, tz::TimeZone};
use matty_api::models::DialogElement;
use matty_model::dialogs::{self, resolve};

use super::InteractiveDialogView;
use crate::settings::ClockFormat;
use crate::ui::{
    calendar::{CalendarDate, CalendarState},
    date_time_picker::{CalendarTime, DateTimeState, HourCycle},
};
use crate::when::calendar_date;

/// A `date` field's calendar: today, the limits, and the default picked.
pub fn date_state(
    element: &DialogElement,
    now: &Zoned,
    cx: &mut Context<InteractiveDialogView>,
) -> Entity<CalendarState> {
    let today = now.date();
    let (min, max) = limits(element, today);
    let picked = resolve(&element.default, today).map(calendar_date);
    let state = cx.new(|cx| {
        let mut state = CalendarState::new(cx);
        state.set_today(calendar_date(today), cx);
        state.set_first_weekday(
            crate::settings::WeekStart::current(cx).calendar_weekday(),
            cx,
        );
        state.set_limits(min, max, cx);
        state.set_selected(picked, cx);
        state
    });
    cx.observe(&state, |_, _, cx| cx.notify()).detach();
    state
}

/// A `datetime` field's picker: the user's clock, the limits, and the
/// default (a time such as `2026-12-02T14:30:00Z`, or a day) picked.
pub fn datetime_state(
    element: &DialogElement,
    now: &Zoned,
    clock: ClockFormat,
    cx: &mut Context<InteractiveDialogView>,
) -> Entity<DateTimeState> {
    let now = now.with_time_zone(zone(element, now.time_zone()));
    let today = now.date();
    let (min, max) = limits(element, today);
    let picked = element
        .default
        .trim()
        .parse::<Timestamp>()
        .ok()
        .map(|at| at.to_zoned(now.time_zone().clone()))
        .map(|at| (Some(at.date()), at.hour() as u8, at.minute() as u8))
        .or_else(|| resolve(&element.default, today).map(|date| (Some(date), 12, 0)));
    let state = cx.new(DateTimeState::new);
    state.update(cx, |state, cx| {
        state.calendar().clone().update(cx, |calendar, cx| {
            calendar.set_today(calendar_date(today), cx);
            calendar.set_first_weekday(
                crate::settings::WeekStart::current(cx).calendar_weekday(),
                cx,
            );
        });
        state.set_hour_cycle(
            match clock {
                ClockFormat::TwelveHour => HourCycle::H12,
                ClockFormat::TwentyFourHour => HourCycle::H23,
            },
            cx,
        );
        state.set_limits(
            min.map(|date| (date, time(0, 0))),
            max.map(|date| (date, time(23, 59))),
            cx,
        );
        if let Some((date, hour, minute)) = picked {
            state.set_value(date.map(calendar_date), time(hour, minute), cx);
        }
    });
    cx.observe(&state, |_, _, cx| cx.notify()).detach();
    state
}

/// The picked date as `2026-12-02`, or empty.
pub fn date_text(state: &Entity<CalendarState>, cx: &App) -> String {
    state.read(cx).selected().map(iso).unwrap_or_default()
}

/// The picked time in UTC as `2026-12-02T14:30:00Z`, or empty.
pub fn datetime_text(
    element: &DialogElement,
    state: &Entity<DateTimeState>,
    user: &TimeZone,
    cx: &App,
) -> String {
    let state = state.read(cx);
    let zone = zone(element, user);
    state
        .date(cx)
        .and_then(|date| utc_text(date, state.time(), &zone))
        .unwrap_or_default()
}

fn utc_text(date: CalendarDate, time: CalendarTime, zone: &TimeZone) -> Option<String> {
    let date = jiff_date(date)?;
    let local = date.at(time.hour() as i8, time.minute() as i8, 0, 0);
    let at = local.to_zoned(zone.clone()).ok()?;
    Some(at.timestamp().strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
}

/// The time zone the element's time is in.
fn zone(element: &DialogElement, user: &TimeZone) -> TimeZone {
    dialogs::time_zone(element).map_or_else(|| user.clone(), |(_, zone)| zone)
}

fn limits(element: &DialogElement, today: Date) -> (Option<CalendarDate>, Option<CalendarDate>) {
    let (first, last) = dialogs::limits(element);
    (
        resolve(first, today).map(calendar_date),
        resolve(last, today).map(calendar_date),
    )
}

fn iso(date: CalendarDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

fn jiff_date(date: CalendarDate) -> Option<Date> {
    Date::new(
        i16::try_from(date.year()).ok()?,
        date.month() as i8,
        date.day() as i8,
    )
    .ok()
}

fn time(hour: u8, minute: u8) -> CalendarTime {
    CalendarTime::new(hour, minute).unwrap_or_else(|| CalendarTime::new(0, 0).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mattermost 12 only sends them in `datetime_config`.
    #[test]
    fn days_and_the_zone_come_from_the_config() {
        let element = DialogElement {
            kind: "datetime".into(),
            datetime_config: matty_api::models::DatetimeConfig {
                min_date: "today".into(),
                max_date: "+2w".into(),
                location_timezone: "Asia/Kolkata".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let today = "2026-12-02".parse().unwrap();
        assert_eq!(
            limits(&element, today),
            (
                CalendarDate::new(2026, 12, 2),
                CalendarDate::new(2026, 12, 16)
            )
        );
        let zone = zone(&element, &TimeZone::UTC);
        assert_eq!(zone.iana_name(), Some("Asia/Kolkata"));
    }

    #[test]
    fn a_datetime_goes_in_utc() {
        let zone = TimeZone::get("Asia/Kolkata").unwrap();
        let date = CalendarDate::new(2026, 12, 2).unwrap();
        assert_eq!(
            utc_text(date, time(14, 30), &zone).as_deref(),
            Some("2026-12-02T09:00:00Z")
        );
        assert_eq!(iso(date), "2026-12-02");
    }
}
