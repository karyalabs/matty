//! Muting a channel for a while: for an hour, for eight hours or until
//! tomorrow morning, as Slack and Teams offer. Mattermost mutes until
//! unmuted, so the end is kept as the user's own preference (category
//! [`CATEGORY`], the channel id as name, Unix milliseconds as value) that
//! syncs to their other Matty windows and devices; whichever Matty runs
//! when it passes unmutes the channel.

use std::collections::HashMap;

use gpui_kit::{App, Global, SharedString};
use jiff::Zoned;
use matty_api::models::Preference;

use crate::nudges::After;
use crate::settings::ClockFormat;
use crate::t;

/// The preference category that holds each timed mute's end.
pub const CATEGORY: &str = "matty_mute_until";

/// The choices under "Mute channel".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MuteFor {
    Hour,
    EightHours,
    Tomorrow,
    /// Until the user unmutes it: Mattermost's own mute.
    Unmuted,
}

impl MuteFor {
    pub const ALL: [Self; 4] = [Self::Hour, Self::EightHours, Self::Tomorrow, Self::Unmuted];

    pub fn label(self) -> SharedString {
        match self {
            Self::Hour => t!("mute-for-hour"),
            Self::EightHours => t!("mute-for-eight-hours"),
            Self::Tomorrow => t!("mute-for-tomorrow"),
            Self::Unmuted => t!("mute-for-ever"),
        }
    }

    /// A menu item id for this choice under `prefix`.
    pub fn id(self, prefix: &str) -> SharedString {
        let name = match self {
            Self::Hour => "hour",
            Self::EightHours => "eight-hours",
            Self::Tomorrow => "tomorrow",
            Self::Unmuted => "ever",
        };
        format!("{prefix}.{name}").into()
    }

    /// When the mute ends, from `now`, in Unix milliseconds; `None` for
    /// one that lasts until unmuted.
    pub fn until(self, now: &Zoned) -> Option<i64> {
        let hours = |hours: i64| now.timestamp().as_millisecond() + hours * 3_600_000;
        match self {
            Self::Hour => Some(hours(1)),
            Self::EightHours => Some(hours(8)),
            Self::Tomorrow => Some(After::TomorrowMorning.due_ms(now)),
            Self::Unmuted => None,
        }
    }
}

/// Each channel's mute end, from the user's preferences. A value of 0 is a
/// mute that ended or was changed by hand.
pub fn expiries(preferences: &[Preference]) -> HashMap<SharedString, i64> {
    preferences
        .iter()
        .filter(|p| p.category == CATEGORY)
        .filter_map(|p| {
            let until = p.value.parse::<i64>().ok().filter(|until| *until > 0)?;
            Some((SharedString::from(p.name.clone()), until))
        })
        .collect()
}

/// The preference that records `channel`'s mute ending at `until`, or
/// clears it with 0.
pub fn preference(channel: &str, until: Option<i64>) -> Preference {
    crate::people_lists::preference(CATEGORY, channel, until.unwrap_or(0))
}

/// "until 14:00", "until tomorrow, 09:00" or "until Friday, November 6,
/// 09:00", for a mute ending at `until`.
pub fn until_label(until: i64, now: &Zoned, clock: ClockFormat) -> Option<SharedString> {
    let (day, date, time) = crate::scheduled::when(until, now, clock)?;
    Some(match day {
        "today" => t!("mute-until-today", time = time),
        "tomorrow" => t!("mute-until-tomorrow", time = time),
        _ => t!("mute-until-date", date = date, time = time),
    })
}

/// [`until_label`] now, as the user's clock reads.
pub fn until_now(until: i64, cx: &App) -> Option<SharedString> {
    until_label(until, &crate::clock::now(), ClockFormat::current(cx))
}

/// The timed mutes the window knows, for the menus that show when one ends.
#[derive(Default)]
pub struct MuteExpiries(pub HashMap<SharedString, i64>);

impl Global for MuteExpiries {}

/// When `channel`'s timed mute ends, if it has one.
pub fn ends(channel: &str, cx: &App) -> Option<i64> {
    cx.try_global::<MuteExpiries>()
        .and_then(|expiries| expiries.0.get(channel).copied())
}

/// Forgets `channel`'s end, as one unmuted or muted for good has none: the
/// preference that clears it on the server, or `None` when it had no end.
pub fn clear(channel: &str, cx: &mut App) -> Option<Preference> {
    ends(channel, cx)?;
    cx.global_mut::<MuteExpiries>().0.remove(channel);
    Some(preference(channel, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Zoned {
        text.parse().expect("a zoned time")
    }

    #[test]
    fn each_choice_ends_when_it_says() {
        let now = at("2026-12-08T22:30:00+01:00[Europe/Berlin]");
        let start = now.timestamp().as_millisecond();
        assert_eq!(MuteFor::Hour.until(&now), Some(start + 3_600_000));
        assert_eq!(MuteFor::EightHours.until(&now), Some(start + 8 * 3_600_000));
        let morning = at("2026-12-09T09:00:00+01:00[Europe/Berlin]");
        assert_eq!(
            MuteFor::Tomorrow.until(&now),
            Some(morning.timestamp().as_millisecond())
        );
        assert_eq!(MuteFor::Unmuted.until(&now), None);
    }

    #[test]
    fn the_label_names_the_day_when_it_is_not_today() {
        let now = at("2026-12-08T22:30:00+01:00[Europe/Berlin]");
        let hour = MuteFor::Hour.until(&now).expect("an end");
        assert_eq!(
            until_label(hour, &now, ClockFormat::TwentyFourHour).as_deref(),
            Some("until 23:30")
        );
        let morning = MuteFor::Tomorrow.until(&now).expect("an end");
        assert_eq!(
            until_label(morning, &now, ClockFormat::TwelveHour).as_deref(),
            Some("until tomorrow, 9:00 AM")
        );
        let friday = at("2026-12-11T09:00:00+01:00[Europe/Berlin]")
            .timestamp()
            .as_millisecond();
        assert_eq!(
            until_label(friday, &now, ClockFormat::TwentyFourHour).as_deref(),
            Some("until Friday, December 11, 09:00")
        );
    }

    #[test]
    fn ended_mutes_are_not_read_back() {
        let preferences = [
            preference("town", Some(5)),
            preference("gone", None),
            Preference {
                category: "favorite_channel".into(),
                name: "town".into(),
                value: "true".into(),
                user_id: String::new(),
            },
        ];
        let expiries = expiries(&preferences);
        assert_eq!(expiries.len(), 1);
        assert_eq!(expiries.get("town"), Some(&5));
    }
}
