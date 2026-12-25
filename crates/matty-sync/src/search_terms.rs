//! Search text tidied the way people type it before the server reads it
//! (#2186): `in:#town-square` and `in:~town-square` name the channel
//! `town-square`, `from:@ada` names `ada`, and `from:Ada` names the one
//! person called Ada when nobody's username is `ada`. And what an app offers
//! while a search is written: people, channels and days.

use jiff::{Span, civil::Date};
use matty_api::models::Post;
use matty_notify::mention::{has_word, without_code};
use matty_store::{StoreError, posts};
use rusqlite::Connection;

use crate::mentions;

/// The terms that name a day, as the server reads them (#207).
pub const DAY_TERMS: [&str; 3] = ["on:", "before:", "after:"];

/// The days a search is often about (#1710).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatePreset {
    /// Today.
    Today,
    /// Since the week began.
    Week,
    /// Since the month began.
    Month,
}

impl DatePreset {
    /// Every preset, in the order they are offered.
    pub const ALL: [Self; 3] = [Self::Today, Self::Week, Self::Month];

    /// The term it adds, as the server reads it: `after:` leaves its own
    /// day out, so a week that starts on Monday is after the Sunday. The
    /// week starts `first` days after Sunday (#1752).
    pub fn term(self, today: Date, first: u8) -> Option<String> {
        Some(match self {
            Self::Today => format!("on:{today}"),
            Self::Week => {
                let since = (i64::from(today.weekday().to_sunday_zero_offset()) - i64::from(first))
                    .rem_euclid(7);
                let before = today.checked_sub(Span::new().days(since + 1)).ok()?;
                format!("after:{before}")
            }
            Self::Month => format!("after:{}", today.first_of_month().yesterday().ok()?),
        })
    }
}

/// The terms the server reads for `from` to `to`, both included: `after:` and
/// `before:` leave out the day they name, so each goes a day further out.
pub fn between(from: Date, to: Date) -> Option<String> {
    Some(format!(
        "after:{} before:{}",
        from.yesterday().ok()?,
        to.tomorrow().ok()?
    ))
}

/// Whether `word` of a search names a day.
pub fn is_day(word: &str) -> bool {
    DAY_TERMS.iter().any(|term| word.starts_with(term))
}

/// `query` with its days swapped for `term`, so a preset replaces the date
/// it had rather than stacking a second one. An empty `term` takes them out.
pub fn with_date(query: &str, term: &str) -> String {
    query
        .split_whitespace()
        .filter(|word| !is_day(word))
        .chain((!term.is_empty()).then_some(term))
        .collect::<Vec<_>>()
        .join(" ")
}

/// What the end of a search is about to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    /// Someone, after `from:`.
    Person,
    /// A channel, after `in:`.
    Channel,
    /// A day, after one of [`DAY_TERMS`].
    Day,
}

/// The last word of a search while it names someone, a channel or a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Typed<'a> {
    /// What it names.
    pub naming: Naming,
    /// What stands before the name, such as `from:` or, to leave a channel
    /// out, `-in:`.
    pub term: &'a str,
    /// The name so far, without `@`, `~` or `#` in front.
    pub name: &'a str,
}

/// The name being typed at the end of `query`, if any (#129).
pub fn typed(query: &str) -> Option<Typed<'_>> {
    let word = query.rsplit(char::is_whitespace).next()?;
    let (naming, start) = if let Some(term) = DAY_TERMS.iter().find(|term| word.starts_with(**term))
    {
        (Naming::Day, term.len())
    } else {
        let minus = usize::from(word.starts_with('-'));
        let bare = &word[minus..];
        if bare.starts_with("from:") {
            (Naming::Person, minus + "from:".len())
        } else if bare.starts_with("in:") {
            (Naming::Channel, minus + "in:".len())
        } else {
            return None;
        }
    };
    let (term, name) = word.split_at(start);
    let name = match naming {
        Naming::Person => name.trim_start_matches('@'),
        Naming::Channel => name.trim_start_matches(['~', '#']),
        Naming::Day => name,
    };
    Some(Typed { naming, term, name })
}

impl Typed<'_> {
    /// How well someone or a channel with `handle`, shown as `shown`, fits
    /// what was typed, the best being 0: as the box a message is written in
    /// matches them. Nothing when they do not, or when nothing is left to
    /// complete.
    pub fn suggests(&self, handle: &str, shown: &str) -> Option<u8> {
        let typed = self.name.to_lowercase();
        if handle == typed {
            return None;
        }
        match self.naming {
            Naming::Person => mentions::person_match(&typed, handle, [shown], ""),
            Naming::Channel => mentions::channel_matches(&typed, shown, Some(handle)).then_some(0),
            Naming::Day => None,
        }
    }
}

/// Cached posts in `team_id`'s channels and in direct and group messages
/// that hold any of `terms`, read as the notifications read them, newest
/// first: Recent mentions offline.
pub(crate) fn mentioning(
    conn: &Connection,
    team_id: &str,
    terms: &[&str],
    skip: usize,
    limit: usize,
) -> Result<Vec<Post>, StoreError> {
    posts::find(conn, Some(team_id), skip, limit, |_, _, message| {
        let message = without_code(message);
        terms.iter().any(|term| has_word(&message, term))
    })
}

/// `terms` with each `from:` and `in:` (and `-from:`, `-in:`) value in the
/// form the server matches: no `@`, `#` or `~` in front, a channel name in
/// lower case, and a person's name swapped for their username when
/// `username` finds one. Quoted phrases are left as they are.
pub(crate) fn tidy(terms: &str, username: impl Fn(&str) -> Option<String>) -> String {
    let mut words = Vec::new();
    let mut rest = terms;
    while let Some(start) = rest.find(|c: char| !c.is_whitespace()) {
        rest = &rest[start..];
        if let Some(open) = rest.strip_prefix('"') {
            let end = open.find('"').map_or(rest.len(), |end| end + 2);
            words.push(rest[..end].to_owned());
            rest = &rest[end..];
            continue;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        words.push(tidy_word(&rest[..end], &username));
        rest = &rest[end..];
    }
    words.join(" ")
}

fn tidy_word(word: &str, username: &impl Fn(&str) -> Option<String>) -> String {
    let (minus, bare) = match word.strip_prefix('-') {
        Some(bare) => ("-", bare),
        None => ("", word),
    };
    if let Some(name) = bare.strip_prefix("from:") {
        let name = name.trim_start_matches('@');
        let name = username(name).unwrap_or_else(|| name.to_owned());
        format!("{minus}from:{name}")
    } else if let Some(name) = bare.strip_prefix("in:") {
        let name = name.trim_start_matches(['#', '~']).to_lowercase();
        format!("{minus}in:{name}")
    } else {
        word.to_owned()
    }
}

/// The username `name` stands for: `None` when it is already someone's
/// username (or empty), else the username of the one person whose first
/// name, nickname or username before its first dot is `name`.
pub(crate) fn username_for(name: &str, people: &[matty_api::models::User]) -> Option<String> {
    if name.is_empty() || people.iter().any(|p| p.username.eq_ignore_ascii_case(name)) {
        return None;
    }
    let mut found = people.iter().filter(|person| {
        person.delete_at == 0
            && [
                person.first_name.as_str(),
                person.nickname.as_str(),
                person.username.split('.').next().unwrap_or_default(),
            ]
            .iter()
            .any(|part| part.eq_ignore_ascii_case(name))
    });
    let one = found.next()?;
    found.next().is_none().then(|| one.username.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_preset_replaces_the_date_already_in_the_query() {
        let today = jiff::civil::date(2026, 12, 10); // a Thursday
        let term = |preset: DatePreset, today, first| preset.term(today, first).unwrap();
        assert_eq!(term(DatePreset::Today, today, 1), "on:2026-12-10");
        assert_eq!(term(DatePreset::Week, today, 1), "after:2026-12-06");
        assert_eq!(term(DatePreset::Week, today, 0), "after:2026-12-05");
        let sunday = jiff::civil::date(2026, 12, 6);
        assert_eq!(term(DatePreset::Week, sunday, 1), "after:2026-11-29");
        let monday = jiff::civil::date(2026, 12, 7);
        assert_eq!(term(DatePreset::Week, monday, 1), "after:2026-12-06");
        assert_eq!(term(DatePreset::Month, today, 1), "after:2026-11-30");
        let query = "deploy before:2026-01-01 from:ada on:2025-05-05";
        assert_eq!(
            with_date(query, "on:2026-12-10"),
            "deploy from:ada on:2026-12-10"
        );
        assert_eq!(with_date(query, ""), "deploy from:ada");
    }

    #[test]
    fn between_widens_by_a_day_each_side() {
        let day = |day| jiff::civil::date(2026, 3, day);
        assert_eq!(
            between(day(1), day(5)).unwrap(),
            "after:2026-02-28 before:2026-03-06"
        );
    }

    #[test]
    fn the_name_at_the_end_of_a_search_is_read() {
        let read = |query| typed(query).map(|t| (t.naming, t.term, t.name));
        assert_eq!(read("x from:@ad"), Some((Naming::Person, "from:", "ad")));
        assert_eq!(read("-in:~town"), Some((Naming::Channel, "-in:", "town")));
        assert_eq!(read("on:2026"), Some((Naming::Day, "on:", "2026")));
        assert_eq!(read("from:ada "), None);
        assert_eq!(read("deploy"), None);
        let person = typed("from:lo").unwrap();
        assert_eq!(person.suggests("ada", "Ada Lovelace"), Some(1));
        assert_eq!(person.suggests("lola", "Lola"), Some(0));
        assert_eq!(person.suggests("lo", "Lo"), None, "nothing to complete");
        assert_eq!(person.suggests("bea", "Bea Ortiz"), None);
    }

    fn person(username: &str, first: &str, nickname: &str) -> matty_api::models::User {
        matty_api::models::User {
            username: username.into(),
            first_name: first.into(),
            nickname: nickname.into(),
            ..Default::default()
        }
    }

    #[test]
    fn channel_and_people_marks_are_dropped() {
        let none = |_: &str| None;
        assert_eq!(
            tidy("deploy in:#Town-Square from:@ada.lovelace", none),
            "deploy in:town-square from:ada.lovelace"
        );
        assert_eq!(
            tidy("-in:~off-topic  -from:@bob", none),
            "-in:off-topic -from:bob"
        );
        assert_eq!(
            tidy("\"in:#kept as is\" #tag @me", none),
            "\"in:#kept as is\" #tag @me"
        );
        assert_eq!(tidy("\"open quote in:#x", none), "\"open quote in:#x");
        assert_eq!(tidy("from: in:", none), "from: in:");
    }

    #[test]
    fn a_first_name_finds_the_one_person_called_that() {
        let people = [
            person("ada.lovelace", "Ada", ""),
            person("alan.allen", "Alan", "Al"),
            person("alan.turing", "Alan", ""),
            person("arya", "Arya", ""),
        ];
        let find = |name: &str| username_for(name, &people);
        assert_eq!(tidy("from:@Ada", find), "from:ada.lovelace");
        assert_eq!(tidy("from:al", find), "from:alan.allen");
        // Two Alans: the server is asked as typed and says no one matched.
        assert_eq!(tidy("from:Alan", find), "from:Alan");
        // A username wins over anyone's first name.
        assert_eq!(tidy("from:arya", find), "from:arya");
        assert_eq!(tidy("from:nobody", find), "from:nobody");
    }
}
