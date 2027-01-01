//! When a personal access token expires, as Mattermost 11.9 lets its owner
//! choose: the presets, the admin's longest lifetime, and what a token's
//! date says about it.

use jiff::{SignedDuration, ToSpan as _, Zoned, civil::Date};
use matty_api::AccessToken;

/// A token this close to its end is worth a warning.
const SOON_DAYS: i64 = 7;

/// When a new secret stops working.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expiry {
    /// It never does.
    Never,
    /// At the end of the day this many days on.
    Days(u16),
    /// At the end of this day.
    On(Date),
}

/// The day counts on offer, as in the web app.
const PRESETS: [u16; 4] = [7, 30, 90, 365];

/// The choices beside a day of one's own, where a token may last `max_days`
/// (0 for no limit). With a limit every token has to expire.
pub fn presets(max_days: u32) -> Vec<Expiry> {
    let never = (max_days == 0).then_some(Expiry::Never);
    let days = PRESETS
        .into_iter()
        .filter(|days| max_days == 0 || u32::from(*days) <= max_days)
        .map(Expiry::Days);
    never.into_iter().chain(days).collect()
}

/// What is picked first: no expiry where that is allowed, or else 30 days or
/// a week. `None` when the limit is shorter than a week: only a day of one's
/// own is left.
pub fn usual(max_days: u32) -> Option<Expiry> {
    let offered = presets(max_days);
    [Expiry::Never, Expiry::Days(30), Expiry::Days(7)]
        .into_iter()
        .find(|expiry| offered.contains(expiry))
}

/// The last day a token may be given, when there is a limit.
pub fn last_day(max_days: u32, now: &Zoned) -> Option<Date> {
    (max_days > 0)
        .then(|| now.date().checked_add(i64::from(max_days).days()).ok())
        .flatten()
}

/// `expiry` in the server's milliseconds, 0 for never; `None` for a day that
/// is over, or later than the server allows.
pub fn expires_at(expiry: Expiry, max_days: u32, now: &Zoned) -> Option<i64> {
    let day = match expiry {
        Expiry::Never => return (max_days == 0).then_some(0),
        Expiry::Days(days) => now.date().checked_add(i64::from(days).days()).ok()?,
        Expiry::On(day) => day,
    };
    if day < now.date() || last_day(max_days, now).is_some_and(|last| day > last) {
        return None;
    }
    let end = day
        .tomorrow()
        .ok()?
        .to_zoned(now.time_zone().clone())
        .ok()?
        .timestamp()
        .as_millisecond()
        - 1;
    // The server counts its limit from this moment, not to the day's end.
    Some(match max_days {
        0 => end,
        days => end.min(
            now.timestamp()
                .checked_add(SignedDuration::from_hours(24 * i64::from(days)))
                .ok()?
                .as_millisecond(),
        ),
    })
}

/// The expiry for a token made without asking, such as a bot's: none, or as
/// long as the server allows.
pub fn longest(max_days: u32, now: &Zoned) -> i64 {
    last_day(max_days, now)
        .and_then(|day| expires_at(Expiry::On(day), max_days, now))
        .unwrap_or(0)
}

/// Whether a token works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// It does; with the days left when they are few.
    Active {
        /// The days left, when a week or less.
        days_left: Option<i64>,
    },
    /// Its time ran out.
    Expired,
    /// Its owner turned it off.
    Off,
}

/// Where `token` stands at `now`.
pub fn status(token: &AccessToken, now: &Zoned) -> Status {
    if !token.is_active {
        return Status::Off;
    }
    let Some(day) = expiry_day(token, now) else {
        return Status::Active { days_left: None };
    };
    if token.expires_at <= now.timestamp().as_millisecond() {
        return Status::Expired;
    }
    let days = i64::from((day - now.date()).get_days());
    Status::Active {
        days_left: (days <= SOON_DAYS).then_some(days),
    }
}

/// The day `token` expires where the user is; `None` when it never does.
pub fn expiry_day(token: &AccessToken, now: &Zoned) -> Option<Date> {
    (token.expires_at > 0)
        .then(|| jiff::Timestamp::from_millisecond(token.expires_at).ok())
        .flatten()
        .map(|at| at.to_zoned(now.time_zone().clone()).date())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Zoned {
        "2027-01-01T10:00:00+05:30[Asia/Kolkata]".parse().unwrap()
    }

    fn millis(text: &str) -> i64 {
        text.parse::<jiff::Timestamp>().unwrap().as_millisecond()
    }

    #[test]
    fn a_limit_takes_away_never_and_the_longer_choices() {
        assert_eq!(presets(0).len(), 5);
        assert_eq!(usual(0), Some(Expiry::Never));
        assert_eq!(presets(30), [Expiry::Days(7), Expiry::Days(30)]);
        assert_eq!(usual(30), Some(Expiry::Days(30)));
        assert_eq!(usual(10), Some(Expiry::Days(7)));
        assert_eq!(usual(3), None);
        assert_eq!(expires_at(Expiry::Never, 0, &now()), Some(0));
        assert_eq!(expires_at(Expiry::Never, 30, &now()), None);
    }

    #[test]
    fn a_token_lasts_to_the_end_of_its_day_or_to_the_servers_limit() {
        let end = millis("2027-01-08T18:29:59.999Z");
        assert_eq!(expires_at(Expiry::Days(7), 0, &now()), Some(end));
        assert_eq!(expires_at(Expiry::Days(7), 30, &now()), Some(end));
        // The end of the last day is later than the server allows.
        let limit = millis("2027-01-08T04:30:00Z");
        assert_eq!(expires_at(Expiry::Days(7), 7, &now()), Some(limit));
        assert_eq!(longest(7, &now()), limit);
        assert_eq!(longest(0, &now()), 0);
        let on = |day: &str| expires_at(Expiry::On(day.parse().unwrap()), 7, &now());
        assert!(on("2027-01-01").is_some(), "today still has hours left");
        assert_eq!(on("2026-12-31"), None);
        assert_eq!(on("2027-01-09"), None);
    }

    #[test]
    fn a_token_says_when_it_is_about_to_end() {
        let token = |expires_at| AccessToken {
            is_active: true,
            expires_at,
            ..AccessToken::default()
        };
        let at = |expires_at| status(&token(expires_at), &now());
        assert_eq!(at(0), Status::Active { days_left: None });
        assert_eq!(at(millis("2027-01-01T04:29:00Z")), Status::Expired);
        let soon = |days| Status::Active {
            days_left: Some(days),
        };
        assert_eq!(at(millis("2027-01-01T18:29:59Z")), soon(0));
        assert_eq!(at(millis("2027-01-08T18:29:59Z")), soon(7));
        assert_eq!(
            at(millis("2027-01-09T18:29:59Z")),
            Status::Active { days_left: None }
        );
        let off = AccessToken {
            is_active: false,
            ..token(1)
        };
        assert_eq!(status(&off, &now()), Status::Off);
    }
}
