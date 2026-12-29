//! Help with writing and narrowing a search. `actions::search` runs it.

use crate::api::suggestions::Suggestion;
use crate::session::session;
use flutter_rust_bridge::frb;
use jiff::civil::Date;
use matty_model::search_terms::{self, DatePreset};

/// Which days a search is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchDays {
    /// It names none.
    Any,
    /// Today.
    Today,
    /// Since the week began.
    Week,
    /// Since the month began.
    Month,
    /// Others, as its terms say.
    Other,
}

impl SearchDays {
    fn preset(self) -> Option<DatePreset> {
        match self {
            Self::Any | Self::Other => None,
            Self::Today => Some(DatePreset::Today),
            Self::Week => Some(DatePreset::Week),
            Self::Month => Some(DatePreset::Month),
        }
    }
}

/// What `terms` could name with its last word, such as `from:ad`. `today` is
/// the phone's, such as `2026-12-24`. The value of each is the whole search with
/// it, ready for more words.
#[frb(sync)]
pub fn search_suggestions(terms: String, today: String) -> Vec<Suggestion> {
    session().search_suggestions(&terms, today.parse().ok())
}

/// The days `terms` is about. A week begins `first_weekday` days after Sunday.
#[frb(sync)]
pub fn search_days(terms: String, today: String, first_weekday: u8) -> SearchDays {
    let mut days = terms
        .split_whitespace()
        .filter(|word| search_terms::is_day(word));
    let (Some(day), None) = (days.next(), days.next()) else {
        return if terms.split_whitespace().any(search_terms::is_day) {
            SearchDays::Other
        } else {
            SearchDays::Any
        };
    };
    [SearchDays::Today, SearchDays::Week, SearchDays::Month]
        .into_iter()
        .find(|days| term(*days, &today, first_weekday).as_deref() == Some(day))
        .unwrap_or(SearchDays::Other)
}

/// `terms` about `days` instead of those it named.
#[frb(sync)]
pub fn search_on_days(terms: String, days: SearchDays, today: String, first_weekday: u8) -> String {
    match term(days, &today, first_weekday) {
        Some(term) => search_terms::with_date(&terms, &term),
        None if days == SearchDays::Any => search_terms::with_date(&terms, ""),
        None => terms,
    }
}

/// `terms` about the days from `first` to `last`, such as `2026-12-24`.
#[frb(sync)]
pub fn search_between(terms: String, first: String, last: String) -> String {
    let day = |day: &str| day.parse::<Date>().ok();
    let between = day(&first)
        .zip(day(&last))
        .and_then(|(first, last)| search_terms::between(first, last));
    match between {
        Some(between) => search_terms::with_date(&terms, &between),
        None => terms,
    }
}

/// How a search in one channel begins, such as `in:design `. Empty for a group
/// message, which has no address to search in.
#[frb(sync)]
pub fn search_in_channel(channel_id: String) -> String {
    session().search_in(&channel_id)
}

fn term(days: SearchDays, today: &str, first_weekday: u8) -> Option<String> {
    days.preset()?.term(today.parse().ok()?, first_weekday)
}
