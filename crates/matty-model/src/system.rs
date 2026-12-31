//! How messages from the system read: who joined, left, was added or
//! removed, many of them in one row, and what changed in a channel, in the
//! web app's wording. An app that speaks other languages words a [`Line`]
//! itself; the English here is the phone's.

use std::collections::HashMap;
use std::fmt;

use matty_api::models::{Post, User};

/// Who is looking, and how people are called.
pub struct People<'a> {
    /// The id of the user, who is "You".
    pub me: &'a str,
    /// Those known so far, by id.
    pub users: &'a HashMap<String, User>,
    /// How a person's name reads.
    pub name: &'a dyn Fn(&User) -> String,
}

/// A string prop, or empty.
fn prop<'a>(post: &'a Post, key: &str) -> &'a str {
    post.props
        .get(key)
        .and_then(|value| value.as_str())
        .unwrap_or_default()
}

/// Who a system message names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Person {
    /// The viewer.
    You,
    /// Someone not loaded yet.
    Someone,
    /// Anyone else, as they are called.
    Named(String),
}

impl fmt::Display for Person {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::You => "You",
            Self::Someone => "Someone",
            Self::Named(name) => name,
        })
    }
}

/// How a system message names someone: "You" for the viewer, then their
/// display name, then the username the post carries, then "Someone".
fn person(id: &str, username: &str, people: &People<'_>) -> Person {
    if !id.is_empty() && id == people.me {
        return Person::You;
    }
    match people.users.get(id) {
        Some(user) => Person::Named((people.name)(user)),
        None if username.is_empty() => Person::Someone,
        None => Person::Named(format!("@{username}")),
    }
}

/// What a join, leave, add or remove did, worded as the web app does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    /// Came into the channel.
    JoinChannel,
    /// The same as a guest.
    JoinChannelAsGuest,
    /// Left the channel.
    LeaveChannel,
    /// Someone added them to the channel.
    AddToChannel,
    /// The same as a guest.
    AddGuestToChannel,
    /// Someone took them out of the channel.
    RemoveFromChannel,
    /// Came into the team.
    JoinTeam,
    /// Left the team.
    LeaveTeam,
    /// Someone added them to the team.
    AddToTeam,
    /// Someone took them out of the team.
    RemoveFromTeam,
}

impl Verb {
    fn of(kind: &str) -> Option<Self> {
        Some(match kind {
            "system_join_channel" => Self::JoinChannel,
            "system_guest_join_channel" => Self::JoinChannelAsGuest,
            "system_leave_channel" => Self::LeaveChannel,
            "system_add_to_channel" => Self::AddToChannel,
            "system_add_guest_to_chan" => Self::AddGuestToChannel,
            "system_remove_from_channel" => Self::RemoveFromChannel,
            "system_join_team" => Self::JoinTeam,
            "system_leave_team" => Self::LeaveTeam,
            "system_add_to_team" => Self::AddToTeam,
            "system_remove_from_team" => Self::RemoveFromTeam,
            _ => return None,
        })
    }

    /// The predicate after `names`, without the actor of an add. As in
    /// the web app, an add takes "were" for you or three or more people
    /// ("You were added", "Ada and Sam added"), a removal "was" for one
    /// other person.
    fn words(self, names: &[Person]) -> &'static str {
        let you = names == [Person::You];
        let were = you || names.len() > 1;
        let were_added = you || names.len() > 2;
        match self {
            Self::JoinChannel => "joined the channel",
            Self::JoinChannelAsGuest => "joined the channel as a guest",
            Self::LeaveChannel => "left the channel",
            Self::AddToChannel if were_added => "were added to the channel by",
            Self::AddToChannel => "added to the channel by",
            Self::AddGuestToChannel if were_added => "were added to the channel as a guest by",
            Self::AddGuestToChannel => "added to the channel as a guest by",
            Self::RemoveFromChannel if were => "were removed from the channel",
            Self::RemoveFromChannel => "was removed from the channel",
            Self::JoinTeam => "joined the team",
            Self::LeaveTeam => "left the team",
            Self::AddToTeam if were_added => "were added to the team by",
            Self::AddToTeam => "added to the team by",
            Self::RemoveFromTeam if were => "were removed from the team",
            Self::RemoveFromTeam => "was removed from the team",
        }
    }
}

/// One join, leave, add or remove: who it happened to and, for an add,
/// who did it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    verb: Verb,
    who: Person,
    by: Option<Person>,
}

impl Activity {
    /// What `post` says of that kind, if it does.
    pub fn of(post: &Post, people: &People<'_>) -> Option<Self> {
        let verb = Verb::of(&post.kind)?;
        let name = |id_key: &str, name_key: &str, fallback_id: &str| {
            let id = Some(prop(post, id_key))
                .filter(|id| !id.is_empty())
                .unwrap_or(fallback_id);
            person(id, prop(post, name_key), people)
        };
        let actor = || person(&post.user_id, prop(post, "username"), people);
        Some(match verb {
            Verb::AddToChannel | Verb::AddGuestToChannel | Verb::AddToTeam => Self {
                verb,
                who: name("addedUserId", "addedUsername", ""),
                by: Some(actor()),
            },
            Verb::RemoveFromChannel | Verb::RemoveFromTeam => Self {
                verb,
                who: name("removedUserId", "removedUsername", &post.user_id),
                by: None,
            },
            _ => Self {
                verb,
                who: actor(),
                by: None,
            },
        })
    }
}

/// "Ada", "Ada and Sam", "Ada, Sam and Lena", "Ada, Sam and 3 others".
pub fn name_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, second, third] => format!("{first}, {second} and {third}"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} others", rest.len()),
    }
}

/// What of a channel changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    /// Its header.
    Header,
    /// Its purpose.
    Purpose,
    /// Its name.
    DisplayName,
}

/// One thing a system message says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// People came or went.
    Activity {
        /// What they did, or was done to them.
        verb: Verb,
        /// The people, the viewer first.
        names: Vec<Person>,
        /// Who added them.
        by: Option<Person>,
    },
    /// Someone changed what the channel says about itself.
    Changed {
        /// Which part.
        what: Changed,
        /// Who did.
        by: Person,
        /// What it was, empty for none; never empty with `new`.
        old: String,
        /// What it is, empty for none.
        new: String,
    },
    /// Who archived the channel.
    Archived(Person),
    /// Who brought it back.
    Unarchived(Person),
    /// The server's own words, for what Matty does not word itself.
    Server(String),
}

/// In English.
impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Activity { verb, names, by } => {
                let words = verb.words(names);
                let names: Vec<_> = names.iter().map(Person::to_string).collect();
                write!(f, "{} {words}", name_list(&names))?;
                match by {
                    Some(by) => write!(f, " {by}."),
                    None => f.write_str("."),
                }
            }
            Self::Changed { what, by, old, new } => {
                let what = match what {
                    Changed::Header => "header",
                    Changed::Purpose => "purpose",
                    Changed::DisplayName => "display name",
                };
                match (old.is_empty(), new.is_empty()) {
                    (_, true) => write!(f, "{by} removed the channel {what} (was: {old})"),
                    (true, _) => write!(f, "{by} updated the channel {what} to: {new}"),
                    _ => write!(f, "{by} updated the channel {what} from: {old} to: {new}"),
                }
            }
            Self::Archived(by) => write!(f, "{by} archived the channel"),
            Self::Unarchived(by) => write!(f, "{by} unarchived the channel"),
            Self::Server(text) => f.write_str(text),
        }
    }
}

/// A line per kind of change, in the order they first happened: "Ada, Sam
/// and 3 others joined the channel.", "Lena left the channel."
pub fn activity_lines(entries: &[Activity]) -> Vec<Line> {
    let mut groups: Vec<(Verb, &Option<Person>, Vec<Person>)> = Vec::new();
    for entry in entries {
        let group = match groups
            .iter_mut()
            .position(|(verb, by, _)| *verb == entry.verb && **by == entry.by)
        {
            Some(index) => &mut groups[index],
            None => {
                groups.push((entry.verb, &entry.by, Vec::new()));
                groups.last_mut().expect("just pushed")
            }
        };
        if !group.2.contains(&entry.who) {
            // The user comes first, as in the web app.
            let at = match entry.who {
                Person::You => 0,
                _ => group.2.len(),
            };
            group.2.insert(at, entry.who.clone());
        }
    }
    groups
        .into_iter()
        .map(|(verb, by, names)| Line::Activity {
            verb,
            names,
            by: by.clone(),
        })
        .collect()
}

/// [`activity_lines`] in English, a line each.
pub fn activity_text(entries: &[Activity]) -> String {
    let lines = activity_lines(entries);
    let lines: Vec<_> = lines.iter().map(Line::to_string).collect();
    lines.join("\n")
}

/// What a system post says; the server's own text for types Matty does not
/// word itself. `None` when there is nothing to say.
pub fn system_line(post: &Post, people: &People<'_>) -> Option<Line> {
    if let Some(activity) = Activity::of(post, people) {
        return activity_lines(&[activity]).pop();
    }
    let actor = || person(&post.user_id, prop(post, "username"), people);
    let server_text = || {
        let text = post.message.trim();
        (!text.is_empty()).then(|| Line::Server(text.to_owned()))
    };
    let change = |what, old: &str, new: &str| {
        let (old, new) = (prop(post, old).trim(), prop(post, new).trim());
        if old.is_empty() && new.is_empty() {
            return server_text();
        }
        Some(Line::Changed {
            what,
            by: actor(),
            old: old.to_owned(),
            new: new.to_owned(),
        })
    };
    match post.kind.as_str() {
        "system_header_change" => change(Changed::Header, "old_header", "new_header"),
        "system_purpose_change" => change(Changed::Purpose, "old_purpose", "new_purpose"),
        "system_displayname_change" => {
            change(Changed::DisplayName, "old_displayname", "new_displayname")
        }
        "system_channel_deleted" => Some(Line::Archived(actor())),
        "system_channel_restored" => Some(Line::Unarchived(actor())),
        _ => server_text(),
    }
}

/// [`system_line`] in English.
pub fn system_text(post: &Post, people: &People<'_>) -> Option<String> {
    system_line(post, people).map(|line| line.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Person {
        match name {
            "You" => Person::You,
            name => Person::Named(name.to_owned()),
        }
    }

    #[test]
    fn adds_and_removals_read_as_the_web_app_words_them() {
        let entry = |verb, who: &str, by: Option<&str>| Activity {
            verb,
            who: named(who),
            by: by.map(named),
        };
        let add = |who: &[&str]| {
            activity_text(
                &who.iter()
                    .map(|who| entry(Verb::AddToChannel, who, Some("Ada")))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(add(&["You"]), "You were added to the channel by Ada.");
        assert_eq!(add(&["Sam"]), "Sam added to the channel by Ada.");
        assert_eq!(
            add(&["Sam", "Lena"]),
            "Sam and Lena added to the channel by Ada."
        );
        assert_eq!(
            add(&["Sam", "Lena", "Zed"]),
            "Sam, Lena and Zed were added to the channel by Ada."
        );
        let removed = |who: &str| activity_text(&[entry(Verb::RemoveFromTeam, who, None)]);
        assert_eq!(removed("You"), "You were removed from the team.");
        assert_eq!(removed("Sam"), "Sam was removed from the team.");
    }

    #[test]
    fn name_lists_shorten_past_three() {
        let names = |n: usize| -> Vec<String> {
            ["A", "B", "C", "D", "E"][..n]
                .iter()
                .map(|name| name.to_string())
                .collect()
        };
        assert_eq!(name_list(&names(1)), "A");
        assert_eq!(name_list(&names(2)), "A and B");
        assert_eq!(name_list(&names(3)), "A, B and C");
        assert_eq!(name_list(&names(5)), "A, B and 3 others");
    }

    #[test]
    fn the_user_comes_first() {
        let joined = |who: &str| Activity {
            verb: Verb::JoinChannel,
            who: named(who),
            by: None,
        };
        assert_eq!(
            activity_text(&[joined("Ada"), joined("You")]),
            "You and Ada joined the channel."
        );
    }
}
