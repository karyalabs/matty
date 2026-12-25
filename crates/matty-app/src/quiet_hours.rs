//! Quiet hours: desktop notifications pause on a schedule, as Slack's
//! notification schedule and Teams' quiet hours do. Mattermost only has
//! Do not disturb, which the user sets and clears by hand, so the
//! schedule is this computer's own setting and works with any server.
//! While it holds, notifications wait as they do under Do not disturb:
//! people on the Do not disturb list and urgent words (#2047) still get
//! through, and badges and unread counts carry on.

use jiff::civil::Weekday;
use serde::{Deserialize, Serialize};

/// The schedule, in minutes since local midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuietHours {
    pub on: bool,
    pub from: u16,
    pub until: u16,
    /// Saturdays and Sundays are quiet all day. Kept to read schedules
    /// saved before `days_off`; a change to the days clears it.
    pub weekends: bool,
    /// Days quiet all day, one bit a day from Monday (#1828).
    pub days_off: u8,
    /// Others see Do not disturb while it holds (#1816).
    pub show_dnd: bool,
}

impl Default for QuietHours {
    fn default() -> Self {
        Self {
            on: false,
            from: 22 * 60,
            until: 8 * 60,
            weekends: false,
            days_off: 0,
            show_dnd: false,
        }
    }
}

impl QuietHours {
    /// Whether notifications pause at `minute` past midnight on `day`.
    /// A span that ends before it starts runs overnight; one that ends
    /// where it starts is empty.
    pub fn holds(self, minute: u16, day: Weekday) -> bool {
        if !self.on {
            return false;
        }
        if self.is_off(day) {
            return true;
        }
        if self.from <= self.until {
            (self.from..self.until).contains(&minute)
        } else {
            minute >= self.from || minute < self.until
        }
    }

    /// The days quiet all day, one bit a day from Monday.
    pub fn off_days(self) -> u8 {
        if self.weekends {
            self.days_off | day_bit(Weekday::Saturday) | day_bit(Weekday::Sunday)
        } else {
            self.days_off
        }
    }

    /// Whether `day` is quiet all day.
    pub fn is_off(self, day: Weekday) -> bool {
        self.off_days() & day_bit(day) != 0
    }

    /// The schedule with `day` turned on or off as a day off.
    pub fn with_day_off(self, day: Weekday, off: bool) -> Self {
        let days = self.off_days();
        let days_off = if off {
            days | day_bit(day)
        } else {
            days & !day_bit(day)
        };
        Self {
            weekends: false,
            days_off,
            ..self
        }
    }

    /// How many minutes after `minute` on `day` it stops holding, looked
    /// for over the next week; `None` when it doesn't hold then, or never
    /// stops.
    pub fn ends_in(self, minute: u16, mut day: Weekday) -> Option<u32> {
        if !self.holds(minute, day) {
            return None;
        }
        let mut at = minute;
        for elapsed in 1..=7 * 24 * 60 {
            at += 1;
            if at >= 24 * 60 {
                at -= 24 * 60;
                day = day.next();
            }
            if !self.holds(at, day) {
                return Some(elapsed);
            }
        }
        None
    }

    /// When quiet hours started now end, as a Unix time in seconds.
    pub fn end_now(self) -> Option<i64> {
        self.end_from(&crate::clock::now())
    }

    fn end_from(self, now: &jiff::Zoned) -> Option<i64> {
        let minute = now.hour() as u16 * 60 + now.minute() as u16;
        let minutes = self.ends_in(minute, now.weekday())?;
        // Counted on the clock, so a clock change doesn't move it.
        let end = now
            .date()
            .at(now.hour(), now.minute(), 0, 0)
            .checked_add(jiff::Span::new().minutes(minutes))
            .ok()?
            .to_zoned(now.time_zone().clone())
            .ok()?;
        Some(end.timestamp().as_second())
    }

    /// Whether notifications pause now, on the user's clock.
    pub fn holds_now(self) -> bool {
        let now = crate::clock::now();
        let minute = now.hour() as u16 * 60 + now.minute() as u16;
        self.holds(minute, now.weekday())
    }
}

fn day_bit(day: Weekday) -> u8 {
    1 << day.to_monday_zero_offset()
}

/// The start and end times offered, one an hour, as select values.
pub const HOURS: [&str; 24] = [
    "0", "60", "120", "180", "240", "300", "360", "420", "480", "540", "600", "660", "720", "780",
    "840", "900", "960", "1020", "1080", "1140", "1200", "1260", "1320", "1380",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet(from: u16, until: u16, weekends: bool) -> QuietHours {
        QuietHours {
            on: true,
            from: from * 60,
            until: until * 60,
            weekends,
            days_off: 0,
            show_dnd: false,
        }
    }

    #[test]
    fn quiet_hours_end_at_their_until_or_after_the_weekend() {
        let night = quiet(22, 8, false);
        assert_eq!(
            night.ends_in(22 * 60 + 30, Weekday::Monday),
            Some(9 * 60 + 30)
        );
        assert_eq!(night.ends_in(7 * 60 + 59, Weekday::Tuesday), Some(1));
        assert_eq!(night.ends_in(12 * 60, Weekday::Tuesday), None);
        let weekends = quiet(22, 8, true);
        // Friday night runs through the weekend to Monday morning.
        assert_eq!(
            weekends.ends_in(23 * 60, Weekday::Friday),
            Some(9 * 60 + 48 * 60)
        );
    }

    #[test]
    fn an_overnight_span_holds_past_midnight() {
        let night = quiet(22, 8, false);
        assert!(night.holds(22 * 60, Weekday::Monday));
        assert!(night.holds(3 * 60, Weekday::Tuesday));
        assert!(!night.holds(8 * 60, Weekday::Tuesday));
        assert!(!night.holds(12 * 60, Weekday::Tuesday));
        assert!(!night.holds(21 * 60 + 59, Weekday::Tuesday));
    }

    #[test]
    fn a_daytime_span_holds_inside_it() {
        let lunch = quiet(12, 13, false);
        assert!(lunch.holds(12 * 60 + 30, Weekday::Wednesday));
        assert!(!lunch.holds(13 * 60, Weekday::Wednesday));
        assert!(!quiet(9, 9, false).holds(9 * 60, Weekday::Wednesday));
    }

    #[test]
    fn weekends_hold_all_day_and_off_holds_nothing() {
        let night = quiet(22, 8, true);
        assert!(night.holds(12 * 60, Weekday::Saturday));
        assert!(night.holds(12 * 60, Weekday::Sunday));
        assert!(!night.holds(12 * 60, Weekday::Monday));
        let off = QuietHours { on: false, ..night };
        assert!(!off.holds(23 * 60, Weekday::Saturday));
    }

    #[test]
    fn chosen_days_off_hold_all_day_and_old_weekends_read_as_saturday_and_sunday() {
        let friday = quiet(22, 8, false).with_day_off(Weekday::Friday, true);
        assert!(friday.holds(12 * 60, Weekday::Friday));
        assert!(!friday.holds(12 * 60, Weekday::Saturday));
        assert_eq!(friday.ends_in(12 * 60, Weekday::Friday), Some(20 * 60));
        let old = quiet(22, 8, true);
        assert!(old.is_off(Weekday::Saturday) && old.is_off(Weekday::Sunday));
        let sunday_only = old.with_day_off(Weekday::Saturday, false);
        assert!(!sunday_only.weekends);
        assert!(!sunday_only.holds(12 * 60, Weekday::Saturday));
        assert!(sunday_only.holds(12 * 60, Weekday::Sunday));
    }

    #[test]
    fn every_hour_is_offered() {
        for (hour, value) in HOURS.iter().enumerate() {
            assert_eq!(value.parse::<usize>().ok(), Some(hour * 60));
        }
    }

    /// They end at their hour on the clock, also over a clock change.
    #[test]
    fn a_clock_change_does_not_move_the_end() {
        let night = quiet(22, 8, false);
        for (now, end) in [
            (
                "2026-03-28T22:00[Europe/Berlin]",
                "2026-03-29T08:00[Europe/Berlin]",
            ),
            (
                "2026-10-24T22:00[Europe/Berlin]",
                "2026-10-25T08:00[Europe/Berlin]",
            ),
            (
                "2026-11-05T23:30:20[Europe/Berlin]",
                "2026-11-06T08:00[Europe/Berlin]",
            ),
        ] {
            let at = |text: &str| text.parse::<jiff::Zoned>().unwrap();
            assert_eq!(
                night.end_from(&at(now)),
                Some(at(end).timestamp().as_second()),
                "{now}"
            );
        }
    }
}
