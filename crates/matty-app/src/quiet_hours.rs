//! Quiet hours: desktop notifications pause on a schedule, as Slack's
//! notification schedule and Teams' quiet hours do. Mattermost only has
//! Do not disturb, which the user sets and clears by hand, so the
//! schedule is this computer's own setting and works with any server.
//! While it holds, notifications wait as they do under Do not disturb:
//! people on the Do not disturb list still get through, and badges and
//! unread counts carry on.

use jiff::civil::Weekday;
use serde::{Deserialize, Serialize};

/// The schedule, in minutes since local midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuietHours {
    pub on: bool,
    pub from: u16,
    pub until: u16,
    /// Saturdays and Sundays are quiet all day.
    pub weekends: bool,
}

impl Default for QuietHours {
    fn default() -> Self {
        Self {
            on: false,
            from: 22 * 60,
            until: 8 * 60,
            weekends: false,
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
        if self.weekends && matches!(day, Weekday::Saturday | Weekday::Sunday) {
            return true;
        }
        if self.from <= self.until {
            (self.from..self.until).contains(&minute)
        } else {
            minute >= self.from || minute < self.until
        }
    }

    /// Whether notifications pause now, on the user's clock.
    pub fn holds_now(self) -> bool {
        let now = crate::clock::now();
        let minute =
            u16::try_from(i32::from(now.hour()) * 60 + i32::from(now.minute())).unwrap_or_default();
        self.holds(minute, now.weekday())
    }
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
        }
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
    fn every_hour_is_offered() {
        for (hour, value) in HOURS.iter().enumerate() {
            assert_eq!(value.parse::<usize>().ok(), Some(hour * 60));
        }
    }
}
