//! What a channel says by itself (#104): who came and went, and what
//! changed in it, worded in the user's language.
//!
//! [`matty_model::system`] finds out what a system message says; this gives
//! it words (`system.ftl`), and keeps where the people are in them, whom the
//! row sets apart, since each language puts them somewhere else.

use std::ops::Range;

use matty_model::system::{Changed, Line, Person, Verb};

use crate::t;

/// What happened in a system message, for its icon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Happened {
    Came,
    Went,
    /// Some came and some went.
    CameAndWent,
    Changed,
    Archived,
    Unarchived,
    /// What only the server has words for.
    #[default]
    Other,
}

/// A system message in words, a line for each thing it says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    /// Where in `text` the people are.
    pub people: Vec<Range<usize>>,
    pub happened: Happened,
}

/// Around people while their sentence is put together. Private use, so no
/// language writes them; a name that has them loses them.
const PEOPLE: char = '\u{F8F0}';
const PEOPLE_END: char = '\u{F8F1}';

fn marked(people: &str) -> String {
    let people = people.replace([PEOPLE, PEOPLE_END], "");
    format!("{PEOPLE}{people}{PEOPLE_END}")
}

fn name(person: &Person) -> String {
    match person {
        Person::You => t!("system-you").to_string(),
        Person::Someone => t!("system-someone").to_string(),
        Person::Named(name) => name.clone(),
    }
}

/// "Ada", "Ada and Sam", "Ada, Sam and Lena", "Ada, Sam and 3 others".
pub fn name_list(names: &[String]) -> String {
    let text = match names {
        [] => return String::new(),
        [one] => return one.clone(),
        [first, second] => t!(
            "system-names-two",
            first = first.as_str(),
            second = second.as_str()
        ),
        [first, second, third] => t!(
            "system-names-three",
            first = first.as_str(),
            second = second.as_str(),
            third = third.as_str()
        ),
        [first, second, rest @ ..] => t!(
            "system-names-more",
            first = first.as_str(),
            second = second.as_str(),
            count = rest.len()
        ),
    };
    text.to_string()
}

/// Words what a system message says.
pub fn say(lines: &[Line]) -> Said {
    let mut said = Said::default();
    let mut happened = lines.iter().map(happened);
    if let Some(first) = happened.next() {
        let same = happened.all(|other| other == first);
        said.happened = if same { first } else { Happened::CameAndWent };
    }
    let mut from = 0;
    for (at, line) in lines.iter().enumerate() {
        if at > 0 {
            said.text.push('\n');
        }
        for c in worded(line).chars() {
            match c {
                PEOPLE => from = said.text.len(),
                PEOPLE_END => said.people.push(from..said.text.len()),
                c => said.text.push(c),
            }
        }
    }
    said
}

fn happened(line: &Line) -> Happened {
    match line {
        Line::Activity { verb, .. } => match verb {
            Verb::JoinChannel
            | Verb::JoinChannelAsGuest
            | Verb::JoinTeam
            | Verb::AddToChannel
            | Verb::AddGuestToChannel
            | Verb::AddToTeam => Happened::Came,
            Verb::LeaveChannel
            | Verb::LeaveTeam
            | Verb::RemoveFromChannel
            | Verb::RemoveFromTeam => Happened::Went,
        },
        Line::Changed { .. } => Happened::Changed,
        Line::Archived(_) => Happened::Archived,
        Line::Unarchived(_) => Happened::Unarchived,
        Line::Server(_) => Happened::Other,
    }
}

/// `line` in the user's language, its people between the marks.
fn worded(line: &Line) -> String {
    let text = match line {
        Line::Activity { verb, names, by } => {
            let who = match names.as_slice() {
                [Person::You] => "you", // i18n-ignore: a value for Fluent
                [_] => "one",           // i18n-ignore: a value for Fluent
                [_, _] => "two",        // i18n-ignore: a value for Fluent
                _ => "many",            // i18n-ignore: a value for Fluent
            };
            let count = names.len();
            let names: Vec<_> = names.iter().map(name).collect();
            let names = marked(&name_list(&names));
            let by = by.as_ref().map(|by| marked(&name(by))).unwrap_or_default();
            match verb {
                Verb::JoinChannel => {
                    t!(
                        "system-join-channel",
                        names = names,
                        who = who,
                        count = count
                    )
                }
                Verb::JoinChannelAsGuest => {
                    t!(
                        "system-guest-join-channel",
                        names = names,
                        who = who,
                        count = count
                    )
                }
                Verb::LeaveChannel => {
                    t!(
                        "system-leave-channel",
                        names = names,
                        who = who,
                        count = count
                    )
                }
                Verb::JoinTeam => {
                    t!("system-join-team", names = names, who = who, count = count)
                }
                Verb::LeaveTeam => {
                    t!("system-leave-team", names = names, who = who, count = count)
                }
                Verb::AddToChannel => {
                    t!(
                        "system-add-to-channel",
                        names = names,
                        who = who,
                        count = count,
                        by = by
                    )
                }
                Verb::AddGuestToChannel => {
                    t!(
                        "system-add-guest-to-channel",
                        names = names,
                        who = who,
                        count = count,
                        by = by
                    )
                }
                Verb::AddToTeam => {
                    t!(
                        "system-add-to-team",
                        names = names,
                        who = who,
                        count = count,
                        by = by
                    )
                }
                Verb::RemoveFromChannel => {
                    t!(
                        "system-remove-from-channel",
                        names = names,
                        who = who,
                        count = count
                    )
                }
                Verb::RemoveFromTeam => {
                    t!(
                        "system-remove-from-team",
                        names = names,
                        who = who,
                        count = count
                    )
                }
            }
        }
        Line::Changed { what, by, old, new } => {
            let by = marked(&name(by));
            let plain = |text: &str| text.replace([PEOPLE, PEOPLE_END], "");
            let (old, new) = (plain(old), plain(new));
            match (what, old.is_empty(), new.is_empty()) {
                (Changed::Header, _, true) => t!("system-header-remove", by = by, old = old),
                (Changed::Header, true, _) => t!("system-header-set", by = by, new = new),
                (Changed::Header, ..) => t!("system-header-change", by = by, old = old, new = new),
                (Changed::Purpose, _, true) => t!("system-purpose-remove", by = by, old = old),
                (Changed::Purpose, true, _) => t!("system-purpose-set", by = by, new = new),
                (Changed::Purpose, ..) => {
                    t!("system-purpose-change", by = by, old = old, new = new)
                }
                (Changed::DisplayName, _, true) => t!("system-name-remove", by = by, old = old),
                (Changed::DisplayName, true, _) => t!("system-name-set", by = by, new = new),
                (Changed::DisplayName, ..) => {
                    t!("system-name-change", by = by, old = old, new = new)
                }
            }
        }
        Line::Archived(by) => t!("system-archive", by = marked(&name(by))),
        Line::Unarchived(by) => t!("system-unarchive", by = marked(&name(by))),
        Line::Server(text) => return text.replace([PEOPLE, PEOPLE_END], ""),
    };
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERBS: [Verb; 10] = [
        Verb::JoinChannel,
        Verb::JoinChannelAsGuest,
        Verb::LeaveChannel,
        Verb::AddToChannel,
        Verb::AddGuestToChannel,
        Verb::RemoveFromChannel,
        Verb::JoinTeam,
        Verb::LeaveTeam,
        Verb::AddToTeam,
        Verb::RemoveFromTeam,
    ];

    fn named(name: &str) -> Person {
        Person::Named(name.to_owned())
    }

    /// Every sentence there is, for one person to five.
    fn every_line() -> Vec<Line> {
        let five = ["B", "D", "F", "G", "H"].map(named);
        let mut whom: Vec<Vec<Person>> = (1..=5).map(|n| five[..n].to_vec()).collect();
        whom.push(vec![Person::You]);
        whom.push(vec![Person::You, named("B")]);
        whom.push(vec![Person::Someone]);
        let mut lines = Vec::new();
        for verb in VERBS {
            let added = matches!(
                verb,
                Verb::AddToChannel | Verb::AddGuestToChannel | Verb::AddToTeam
            );
            for names in &whom {
                lines.push(Line::Activity {
                    verb,
                    names: names.clone(),
                    by: added.then(|| named("K")),
                });
            }
        }
        for what in [Changed::Header, Changed::Purpose, Changed::DisplayName] {
            for (old, new) in [("X", ""), ("", "Z"), ("X", "Z")] {
                lines.push(Line::Changed {
                    what,
                    by: named("B"),
                    old: old.to_owned(),
                    new: new.to_owned(),
                });
            }
        }
        lines.push(Line::Archived(named("B")));
        lines.push(Line::Unarchived(Person::You));
        lines
    }

    #[test]
    fn english_reads_as_the_model_words_it() {
        for line in every_line() {
            assert_eq!(say(std::slice::from_ref(&line)).text, line.to_string());
        }
        let server = Line::Server("Reminder from the server".to_owned());
        let said = say(&[server]);
        assert_eq!(said.text, "Reminder from the server");
        assert_eq!((said.people, said.happened), (vec![], Happened::Other));
    }

    #[test]
    fn every_line_is_translated_with_its_people_set_apart() {
        for tag in ["en-XA", "ar-XB"] {
            crate::i18n::use_here(crate::i18n::negotiate(Some(tag)));
            for line in every_line() {
                let english = line.to_string();
                let said = say(std::slice::from_ref(&line));
                let words = |text: &str| -> Vec<String> {
                    let words = text.split(|c: char| !c.is_alphabetic());
                    words.filter(|w| w.len() > 1).map(str::to_owned).collect()
                };
                let shown = words(&said.text);
                // "by" and "the" have a letter the pseudo-locale marks.
                let kept: Vec<_> = words(&english)
                    .into_iter()
                    .filter(|word| shown.contains(word))
                    .collect();
                assert!(kept.is_empty(), "{tag}: {kept:?} of {english:?} in English");
                let people: Vec<_> = said
                    .people
                    .iter()
                    .map(|at| &said.text[at.clone()])
                    .collect();
                let with_by = matches!(&line, Line::Activity { by: Some(_), .. });
                assert_eq!(people.len(), 1 + usize::from(with_by), "{said:?}");
                assert!(people.iter().all(|name| !name.is_empty()), "{said:?}");
                if with_by {
                    assert_eq!(people[1], "K");
                }
            }
        }
    }

    #[test]
    fn people_are_set_apart_in_english() {
        let said = say(&[
            Line::Activity {
                verb: Verb::AddToTeam,
                names: vec![Person::You, named("Sam")],
                by: Some(named("Ada Lovelace")),
            },
            Line::Activity {
                verb: Verb::LeaveTeam,
                names: vec![named("by Ola\u{F8F0}")],
                by: None,
            },
        ]);
        assert_eq!(
            said.text,
            "You and Sam added to the team by Ada Lovelace.\nby Ola left the team."
        );
        let people: Vec<_> = said
            .people
            .iter()
            .map(|at| &said.text[at.clone()])
            .collect();
        assert_eq!(people, ["You and Sam", "Ada Lovelace", "by Ola"]);
        assert_eq!(said.happened, Happened::CameAndWent);
    }
}
