//! Search text tidied the way people type it before the server reads it
//! (#2186): `in:#town-square` and `in:~town-square` name the channel
//! `town-square`, `from:@ada` names `ada`, and `from:Ada` names the one
//! person called Ada when nobody's username is `ada`. And what an app offers
//! while a search is written: people, channels and days.

use jiff::{Span, civil::Date};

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

/// The terms of a search that name something. The server reads them in any
/// case, and `channel:` as `in:`.
const TERMS: [(&str, Naming); 6] = [
    ("from:", Naming::Person),
    ("in:", Naming::Channel),
    ("channel:", Naming::Channel),
    (DAY_TERMS[0], Naming::Day),
    (DAY_TERMS[1], Naming::Day),
    (DAY_TERMS[2], Naming::Day),
];

/// What `word` names and the length of its term, with the `-` that leaves
/// something out.
fn term_of(word: &str) -> Option<(Naming, usize)> {
    let minus = usize::from(word.starts_with('-'));
    TERMS.into_iter().find_map(|(term, naming)| {
        let head = word.get(minus..minus + term.len())?;
        let fits = head.eq_ignore_ascii_case(term) && (minus == 0 || naming != Naming::Day);
        fits.then_some((naming, minus + term.len()))
    })
}

/// Whether `word` is a term and nothing after it, so that the next word is
/// its value, as in `from: ada`.
fn awaits_value(word: &str) -> bool {
    term_of(word).is_some_and(|(_, len)| len == word.len())
}

/// Whether `word` of a search names a day.
pub fn is_day(word: &str) -> bool {
    matches!(term_of(word), Some((Naming::Day, _)))
}

/// `query` with its days swapped for `term`, so a preset replaces the date
/// it had rather than stacking a second one. An empty `term` takes them out.
pub fn with_date(query: &str, term: &str) -> String {
    let mut words = query.split_whitespace().peekable();
    let mut kept = Vec::new();
    while let Some(word) = words.next() {
        if !is_day(word) {
            kept.push(word);
        } else if awaits_value(word) {
            words.next_if(|value| term_of(value).is_none());
        }
    }
    kept.into_iter()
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
    /// What stands before the name, as it was typed: `from:`, `In: ` or, to
    /// leave a channel out, `-in:`.
    pub term: &'a str,
    /// Where `term` starts in the search.
    pub start: usize,
    /// The name so far, without `@`, `~` or `#` in front.
    pub name: &'a str,
}

/// The name being typed at the end of `query`, if any (#129).
pub fn typed(query: &str) -> Option<Typed<'_>> {
    let last = query.rfind(char::is_whitespace).map_or(0, |at| {
        at + query[at..].chars().next().map_or(0, char::len_utf8)
    });
    let (start, naming, name) = match term_of(&query[last..]) {
        Some((naming, len)) => (last, naming, last + len),
        // `from: ada`, where the name is a word of its own.
        None => {
            let before = query[..last].trim_end();
            let start = before.rfind(char::is_whitespace).map_or(0, |at| {
                at + before[at..].chars().next().map_or(0, char::len_utf8)
            });
            let word = &before[start..];
            let (naming, _) = term_of(word).filter(|_| awaits_value(word))?;
            (start, naming, last)
        }
    };
    let (term, name) = (&query[start..name], &query[name..]);
    let name = match naming {
        Naming::Person => name.trim_start_matches('@'),
        Naming::Channel => name.trim_start_matches(['~', '#']),
        Naming::Day => name,
    };
    Some(Typed {
        naming,
        term,
        start,
        name,
    })
}

impl Typed<'_> {
    /// How well someone or a channel with `handle`, shown as `shown`, fits
    /// what was typed, the best being 0: as the box a message is written in
    /// matches them. Nothing when they do not, or when nothing is left to
    /// complete. The `handle` of a direct or group message is what
    /// [`SidebarChannel::in_search`](crate::sidebar::SidebarChannel::in_search)
    /// says, and after `in:@` only those fit.
    pub fn suggests(&self, handle: &str, shown: &str) -> Option<u8> {
        let typed = self.name.to_lowercase();
        if handle == typed {
            return None;
        }
        match self.naming {
            Naming::Person => mentions::person_match(&typed, handle, [shown], ""),
            Naming::Channel => match (handle.strip_prefix('@'), typed.strip_prefix('@')) {
                (None, Some(_)) => None,
                (None, None) => mentions::channel_matches(&typed, shown, Some(handle)).then_some(0),
                (Some(people), marked) => {
                    let typed = marked.unwrap_or(&typed);
                    (people != typed && mentions::channel_matches(typed, shown, Some(people)))
                        .then_some(1)
                }
            },
            Naming::Day => None,
        }
    }
}

/// `terms` with each `from:` and `in:` (and `-from:`, `-in:`) value in the
/// form the server matches: right after its term, no `@`, `#` or `~` in front
/// but for the `@` of a direct message, a channel name in lower case, and a person's name swapped for their username when
/// `username` finds one. Quoted phrases are left as they are.
pub fn tidy(terms: &str, username: impl Fn(&str) -> Option<String>) -> String {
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
        let end = |text: &str| text.find(char::is_whitespace).unwrap_or(text.len());
        let (word, after) = rest.split_at(end(rest));
        let value = after.trim_start();
        let (value, later) = value.split_at(end(value));
        rest = after;
        if !awaits_value(word) || value.starts_with('"') || term_of(value).is_some() {
            words.push(tidy_word(word, &username));
        } else {
            words.push(tidy_word(&format!("{word}{value}"), &username));
            rest = later;
        }
    }
    words.join(" ")
}

fn tidy_word(word: &str, username: &impl Fn(&str) -> Option<String>) -> String {
    let Some((naming, len)) = term_of(word) else {
        return word.to_owned();
    };
    let minus = if word.starts_with('-') { "-" } else { "" };
    let (term, name) = word.split_at(len);
    match naming {
        Naming::Person => {
            let name = name.trim_start_matches('@');
            let name = username(name).unwrap_or_else(|| name.to_owned());
            format!("{minus}from:{name}")
        }
        Naming::Channel => {
            let name = name.trim_start_matches(['#', '~']).to_lowercase();
            format!("{minus}in:{name}")
        }
        Naming::Day => format!("{}{name}", term.to_lowercase()),
    }
}

/// The username `name` stands for: `None` when it is already someone's
/// username (or empty), else the username of the one person whose first
/// name, nickname or username before its first dot is `name`.
pub fn username_for(name: &str, people: &[matty_api::models::User]) -> Option<String> {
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
        assert_eq!(with_date("a On: 2026-01-01 b", ""), "a b");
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
        // As the server reads them: in any case, and the name a word later.
        assert_eq!(read("x From: @ad"), Some((Naming::Person, "From: ", "ad")));
        assert_eq!(read("from: "), Some((Naming::Person, "from: ", "")));
        assert_eq!(
            read("Channel:to"),
            Some((Naming::Channel, "Channel:", "to"))
        );
        assert_eq!(
            read("BEFORE: 2026"),
            Some((Naming::Day, "BEFORE: ", "2026"))
        );
        assert_eq!(read("from: ada "), None);
        assert_eq!(read("from:ada lo"), None);
        assert_eq!(typed("à from: ad").map(|typed| typed.start), Some(3));
        // Direct and group messages, by any of their people.
        let fits = |query: &str, handle: &str, shown: &str| {
            typed(query).unwrap().suggests(handle, shown).is_some()
        };
        assert!(fits("in:lov", "@ada", "Ada Lovelace"));
        assert!(fits("in:@a", "@ada", "Ada Lovelace"));
        assert!(fits("in:@bo", "@ada,bob,cy", "Bob, Cy"));
        assert!(!fits("in:@ada", "@ada", "Ada Lovelace"), "already whole");
        assert!(!fits("in:@a", "apples", "Apples"), "a channel");
        assert!(!fits("in:x", "@ada", "Ada Lovelace"));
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
        assert_eq!(
            tidy(
                "From: @ada In:Town-Square ON:2026-01-02 CHANNEL: ~b x",
                none
            ),
            "from:ada in:town-square on:2026-01-02 in:b x"
        );
        assert_eq!(tidy("in:@ada,Bob", none), "in:@ada,bob");
        assert_eq!(tidy("from: \"a b\"", none), "from: \"a b\"");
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
