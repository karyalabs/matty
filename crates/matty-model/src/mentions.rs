//! What the box a message is written in suggests for `@people`, `@groups`,
//! `~channels` and `:emoji:`, and whom a message reaches: the rules both apps
//! share. Each app draws the suggestions its own way.

use std::collections::{HashMap, HashSet};

use matty_api::models::{Group, Post};
use serde_json::Value;

/// Mattermost asks before a channel-wide mention in a channel with more
/// members than this (`Constants.NOTIFY_ALL_MEMBERS`).
pub const ASK_ABOVE: usize = 5;

/// The mentions that reach a whole channel, in the order they are suggested.
pub const CHANNEL_WIDE: [&str; 3] = ["here", "channel", "all"];

/// The word being typed right before the cursor, when it is one to suggest
/// something for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word<'a> {
    /// `@`, `~` or `:`.
    pub trigger: char,
    /// What follows it, up to the cursor.
    pub query: &'a str,
}

impl<'a> Word<'a> {
    /// The word at the end of `before`, the text up to the cursor. It starts
    /// a line or follows a space, and is not in code. `@` and `~` also count
    /// after a mark such as `(`, and what follows may be several words, as in
    /// Mattermost: `(@ada` and `@ada love` find Ada Lovelace.
    pub fn at_end(before: &'a str) -> Option<Self> {
        Self::after_space(before).or_else(|| Self::after_mark(before))
    }

    fn after_mark(before: &'a str) -> Option<Self> {
        /// The most words of a name.
        const WORDS: usize = 4;
        let line = before.rfind('\n').map_or(0, |at| at + 1);
        let start = line + before[line..].rfind(['@', '~'])?;
        let trigger = before[start..].chars().next()?;
        let query = &before[start + trigger.len_utf8()..];
        // A word or an address runs into it: mail@host, medium.com/@name.
        // Two `~` strike text through.
        let joins = |c: char| c.is_alphanumeric() || c == '_' || c == '/' || c == trigger;
        let named =
            |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') || trigger == '~';
        // After a space it may be over: the next letter shows whether the name
        // goes on. Enter sends the message until then.
        if before[..start].chars().next_back().is_some_and(joins)
            || query.starts_with(' ')
            || query.ends_with(' ')
            || query.split(' ').count() > WORDS
            || !query.chars().all(named)
            || in_code(&before[..start])
        {
            return None;
        }
        Some(Self { trigger, query })
    }

    fn after_space(before: &'a str) -> Option<Self> {
        let start = before
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(at, space)| at + space.len_utf8());
        let trigger = before[start..].chars().next()?;
        if !matches!(trigger, '@' | '~' | ':') || in_code(&before[..start]) {
            return None;
        }
        Some(Self {
            trigger,
            query: &before[start + trigger.len_utf8()..],
        })
    }
}

/// Whether what is written after `before` is in a code block or a code span.
fn in_code(before: &str) -> bool {
    let (above, line) = before.rsplit_once('\n').unwrap_or(("", before));
    matty_markdown::Fences::open_at_end(above) || line.split('`').count() % 2 == 0
}

/// Puts `value` in place of the word at the end of `before`, with a space
/// after it: the text on both sides of the cursor. What the user had typed of
/// the same value after the cursor goes too.
pub fn complete(before: &str, after: &str, value: &str) -> (String, String) {
    let start = Word::at_end(before).map_or(before.len(), |word| {
        before.len() - word.query.len() - word.trigger.len_utf8()
    });
    let rest = after
        .find(char::is_whitespace)
        .map_or(after, |end| &after[..end]);
    let typed = format!("{}{rest}", &before[start..]);
    let after = if value.starts_with(&typed) {
        &after[rest.len()..]
    } else {
        after
    };
    // One space is enough.
    let after = after.strip_prefix(' ').unwrap_or(after);
    (format!("{}{value} ", &before[..start]), after.to_owned())
}

/// The `@` name a box last asked the server about, and the answer.
#[derive(Debug)]
pub struct PeopleAsk<P> {
    /// The `@` query the box shows suggestions for, if any.
    asking: Option<String>,
    /// The server's matches for a typed `@name`, by what was typed.
    answer: Option<(String, Vec<P>)>,
}

impl<P> Default for PeopleAsk<P> {
    fn default() -> Self {
        Self {
            asking: None,
            answer: None,
        }
    }
}

impl<P> PeopleAsk<P> {
    /// Notes what the box is completing; the term to ask the server about,
    /// once per `@` query.
    pub fn ask(&mut self, trigger: char, query: &str) -> Option<String> {
        if trigger != '@' {
            self.asking = None;
            return None;
        }
        let query = query.to_lowercase();
        if self.asking.as_deref() == Some(query.as_str()) {
            return None;
        }
        self.asking = Some(query.clone());
        // Nobody fits more of the same words when nobody fits fewer.
        let nobody = |(term, people): &(String, Vec<P>)| {
            people.is_empty() && term.contains(' ') && query.starts_with(term.as_str())
        };
        if self.answer.as_ref().is_some_and(nobody) {
            self.answer = Some((query, Vec::new()));
            return None;
        }
        self.answer
            .as_ref()
            .is_none_or(|(term, _)| *term != query)
            .then_some(query)
    }

    /// Whether the server has still to answer for what is typed.
    pub fn waits(&self) -> bool {
        self.asking.is_some() && self.asking.as_ref() != self.answer.as_ref().map(|(term, _)| term)
    }

    /// Whether the box still shows suggestions for `term`.
    pub fn asks_for(&self, term: &str) -> bool {
        self.asking.as_deref() == Some(term)
    }

    /// Keeps the server's matches for `term`; whether the box still shows
    /// that query.
    pub fn answer(&mut self, term: &str, people: Vec<P>) -> bool {
        self.answer = Some((term.to_owned(), people));
        self.asks_for(term)
    }

    /// Everyone the server last found.
    pub fn found(&self) -> impl Iterator<Item = &P> {
        self.answer.iter().flat_map(|(_, people)| people.iter())
    }

    /// The server's matches that still fit `query`.
    pub fn matches(&self, query: &str) -> impl Iterator<Item = &P> + use<'_, P> {
        let query = query.to_owned();
        self.answer
            .iter()
            .filter(move |(term, _)| query.starts_with(term.as_str()))
            .flat_map(|(_, people)| people.iter())
    }
}

/// `text` in lowercase and without accents, so that "jose" finds José.
fn plain(text: &str) -> String {
    let text = text.to_lowercase();
    if text.is_ascii() {
        return text;
    }
    icu_normalizer::DecomposingNormalizerBorrowed::new_nfd()
        .normalize(&text)
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect()
}

/// Whether `text` goes on with `query` from the start of one of its words,
/// which `gap`s part.
fn word_starts(text: &str, query: &str, gap: impl Fn(char) -> bool) -> bool {
    let mut after_gap = true;
    text.char_indices().any(|(at, c)| {
        let starts = std::mem::replace(&mut after_gap, gap(c));
        starts && text[at..].starts_with(query)
    }) || query.is_empty()
}

/// How well a person fits what was typed after `@`, in lowercase: 0 by
/// username, 1 by a word of one of their `names`, 2 by one of their job title
/// (#1745), and nothing when they do not. As in Mattermost, "a" finds ada and
/// Alan, not ivan.konrad.
pub fn person_match<'a>(
    query: &str,
    username: &str,
    names: impl IntoIterator<Item = &'a str>,
    position: &str,
) -> Option<u8> {
    let query = plain(query);
    let starts_a_word = |text: &str| {
        word_starts(&plain(text), &query, |c| {
            c.is_whitespace() || matches!(c, '.' | '-' | '_')
        })
    };
    if plain(username).starts_with(&query) {
        Some(0)
    } else if names.into_iter().any(starts_a_word) {
        Some(1)
    } else {
        (!position.is_empty() && starts_a_word(position)).then_some(2)
    }
}

/// Whether a channel fits what was typed after `~`, in lowercase. As
/// Mattermost matches: the start of a word of its name or of its `handle` in
/// web addresses, so "r" finds Random, not Engineering.
pub fn channel_matches(query: &str, name: &str, handle: Option<&str>) -> bool {
    let query = plain(query);
    let starts_a_word = |text: &str| word_starts(&plain(text), &query, |c| !c.is_alphanumeric());
    starts_a_word(name)
        || handle.is_some_and(|handle| plain(handle).starts_with(&query) || starts_a_word(handle))
}

/// The groups that fit what was typed after `@`, in lowercase: by the name
/// that mentions them first, then by the one they show.
pub fn matching_groups<'a>(groups: &'a [Group], query: &str, limit: usize) -> Vec<&'a Group> {
    let by_name = |group: &Group| group.name.to_lowercase().starts_with(query);
    let mut found: Vec<&Group> = groups
        .iter()
        .filter(|group| by_name(group) || group.display_name.to_lowercase().contains(query))
        .collect();
    found.sort_by_key(|group| (!by_name(group), group.name.clone()));
    found.truncate(limit);
    found
}

/// The names of the emoji that fit what was typed after `:`, once two
/// characters narrow them: the `frequent` ones first, then, as Mattermost
/// sorts them, those starting with `query` and then those containing it, each
/// A to Z. `system` has all names of each standard emoji, and `custom` the
/// server's own.
pub fn matching_emoji<'a>(
    query: &str,
    limit: usize,
    frequent: impl Iterator<Item = &'a str>,
    system: impl Iterator<Item = &'a [&'a str]>,
    custom: impl Iterator<Item = &'a str>,
) -> Vec<&'a str> {
    let query = query.to_lowercase();
    if query.len() < 2 {
        return Vec::new();
    }
    let mut found: Vec<&str> = frequent.filter(|name| name.contains(&query)).collect();
    let used: HashSet<&str> = found.iter().copied().collect();
    let system =
        system.filter_map(|names| names.iter().copied().find(|name| name.contains(&query)));
    let mut rest: Vec<&str> = system
        .chain(custom.filter(|name| name.contains(&query)))
        .filter(|name| !used.contains(name))
        .collect();
    rest.sort_by_key(|name| (!name.starts_with(&query), *name));
    found.extend(rest);
    found.truncate(limit);
    found
}

/// The parts of `text` outside code fences and code spans.
fn outside_code(text: &str) -> impl Iterator<Item = &str> {
    let mut fences = matty_markdown::Fences::new();
    text.lines()
        .filter(move |line| !fences.code_line(line))
        .flat_map(|line| line.split('`').step_by(2))
}

/// The property of a message whose @all, @channel and @here notify nobody,
/// because its writer may not use them. The server leaves it to the apps to
/// set it and to follow it.
const WIDE_OFF: &str = "mentionHighlightDisabled";

/// Whether the @all, @channel and @here in `post` are only words.
pub fn wide_off(post: &Post) -> bool {
    post.props.get(WIDE_OFF) == Some(&Value::Bool(true))
}

/// Adds to the `props` of a new message that its @all, @channel and @here
/// are only words, when `text` has one and its writer `may` not use them.
pub fn note_wide_off(props: &mut HashMap<String, Value>, text: &str, may: bool) {
    if !may && mentions_channel_wide(text) {
        props.insert(WIDE_OFF.to_owned(), Value::Bool(true));
    }
}

/// The same property for the mentions of user groups.
const GROUPS_OFF: &str = "disable_group_highlight";

/// Whether the group mentions in `post` are only words.
pub fn groups_off(post: &Post) -> bool {
    post.props.get(GROUPS_OFF) == Some(&Value::Bool(true))
}

/// Adds to the `props` of a new message that its group mentions are only
/// words, when `text` names one of `groups` and its writer `may` not.
pub fn note_groups_off(
    props: &mut HashMap<String, Value>,
    text: &str,
    groups: &[Group],
    may: bool,
) {
    let named = |handle: &String| group_named(handle, groups).is_some();
    if !may && mentioned_handles(text).iter().any(named) {
        props.insert(GROUPS_OFF.to_owned(), Value::Bool(true));
    }
}

/// Whether `text` says @all, @channel or @here outside code, as the web
/// app's `containsAtChannel` reads it: `\B@(all|channel|here)\b`.
pub fn mentions_channel_wide(text: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    outside_code(text).any(|part| {
        part.match_indices('@').any(|(at, _)| {
            let rest = &part[at + 1..];
            !part[..at].chars().next_back().is_some_and(word)
                && CHANNEL_WIDE.iter().any(|name| {
                    rest.get(..name.len())
                        .is_some_and(|head| head.eq_ignore_ascii_case(name))
                        && !rest[name.len()..].chars().next().is_some_and(word)
                })
        })
    })
}

/// The `@handles` in `text` outside code, lowercase and each once, as
/// group mentions are written: letters, digits, `.`, `-` and `_`, and the
/// `:` before a connected server's name, less a sentence's dot or colon.
pub fn mentioned_handles(text: &str) -> Vec<String> {
    // A word or path runs into it: mail@host, medium.com/@name.
    at_names(outside_code(text), |c| {
        c.is_alphanumeric() || matches!(c, '_' | '/')
    })
}

/// The `@names` in `parts`, as [`mentioned_handles`] reads them, less those
/// with a character before the `@` that `joins` it.
pub(crate) fn at_names<'a>(
    parts: impl Iterator<Item = &'a str>,
    joins: impl Fn(char) -> bool,
) -> Vec<String> {
    let handle = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':');
    let mut found: Vec<String> = Vec::new();
    // A message can name thousands: looking each up among the ones before
    // it took the square of their number.
    let mut seen: HashSet<String> = HashSet::new();
    for part in parts {
        for (at, _) in part.match_indices('@') {
            if part[..at].chars().next_back().is_some_and(&joins) {
                continue;
            }
            let rest = &part[at + 1..];
            let end = rest.find(|c: char| !handle(c)).unwrap_or(rest.len());
            let name = rest[..end].trim_end_matches(['.', ':']).to_lowercase();
            if !name.is_empty() && seen.insert(name.clone()) {
                found.push(name);
            }
        }
    }
    found
}

/// The group `handle` names.
pub fn group_named<'a>(handle: &str, groups: &'a [Group]) -> Option<&'a Group> {
    groups
        .iter()
        .find(|group| group.name.eq_ignore_ascii_case(handle))
}

/// The groups `text` mentions, and how many people they have between
/// them, when that is more than Mattermost sends without asking.
pub fn groups_to_ask_about(text: &str, groups: &[Group]) -> Option<(Vec<String>, i64)> {
    let mentioned: Vec<&Group> = mentioned_handles(text)
        .iter()
        .filter_map(|handle| group_named(handle, groups))
        .collect();
    let members: i64 = mentioned.iter().map(|group| group.member_count).sum();
    let names = mentioned.iter().map(|group| format!("@{}", group.name));
    (members > ASK_ABOVE as i64).then(|| (names.collect(), members))
}

/// What an urgent message that keeps notifying needs before it is sent, as
/// Mattermost checks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PersistentAsk {
    /// Nothing but the user's yes.
    Confirm,
    /// `@all`, `@channel` or `@here` can't be used: the mention.
    ChannelWide(String),
    /// Nobody is mentioned.
    TooFew,
    /// It mentions more people than the server allows.
    TooMany {
        /// The server's limit.
        max: u64,
        /// How many it mentions.
        count: u64,
    },
}

/// Checks a message that keeps notifying. In a conversation with one person,
/// `direct`, they are the one, elsewhere those `text` mentions: each person
/// once, a group as its members.
pub fn persistent_ask(text: &str, direct: bool, max: u64, groups: &[Group]) -> PersistentAsk {
    if direct {
        return PersistentAsk::Confirm;
    }
    let handles = mentioned_handles(text);
    if let Some(wide) = handles
        .iter()
        .find(|handle| CHANNEL_WIDE.contains(&handle.as_str()))
    {
        return PersistentAsk::ChannelWide(format!("@{wide}"));
    }
    let people = handles.iter().map(|handle| {
        group_named(handle, groups)
            .map_or(1, |group| u64::try_from(group.member_count).unwrap_or(0))
    });
    match people.sum() {
        0 => PersistentAsk::TooFew,
        count if count > max => PersistentAsk::TooMany { max, count },
        _ => PersistentAsk::Confirm,
    }
}

/// The people in the server's "did not get notified by this mention" message
/// who are not in the channel, for the offer to add them (#1018).
pub fn not_in_channel(post: &Post) -> Vec<String> {
    let ids = post
        .props
        .get("add_channel_member")
        .and_then(|offer| offer.get("not_in_channel_user_ids"))
        .and_then(|ids| ids.as_array());
    ids.into_iter()
        .flatten()
        .filter_map(|id| id.as_str())
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(before: &str) -> Option<(char, &str)> {
        Word::at_end(before).map(|word| (word.trigger, word.query))
    }

    #[test]
    fn a_word_starts_after_a_space_and_outside_code() {
        assert_eq!(word("@"), Some(('@', "")));
        assert_eq!(word("hi @ad"), Some(('@', "ad")));
        assert_eq!(word("hi\n~des"), Some(('~', "des")));
        assert_eq!(word("done :ta"), Some((':', "ta")));
        assert_eq!(word("hi @ada "), None);
        assert_eq!(word("mail ada@example"), None);
        assert_eq!(word("at 10:30"), None);
        assert_eq!(word("/invite"), None);
        assert_eq!(word(""), None);
        assert_eq!(word("run `x @ad"), None);
        assert_eq!(word("run `x` @ad"), Some(('@', "ad")));
        assert_eq!(word("```\n@ad"), None);
        assert_eq!(word("```\nx\n```\n@ad"), Some(('@', "ad")));
    }

    #[test]
    fn a_name_may_follow_a_mark_and_have_several_words() {
        assert_eq!(word("thanks (@ad"), Some(('@', "ad")));
        assert_eq!(word("cc:@ad"), Some(('@', "ad")));
        assert_eq!(word("(~des"), Some(('~', "des")));
        assert_eq!(word("hi @ada lo"), Some(('@', "ada lo")));
        assert_eq!(word("in ~release no"), Some(('~', "release no")));
        // A sentence goes on, and the name was over.
        assert_eq!(word("hi @ada, lo"), None);
        assert_eq!(word("hi @ada can you look at"), None);
        assert_eq!(word("hi @ada lo "), None);
        assert_eq!(word("lunch @ noon"), None);
        assert_eq!(word("hi @ada\nlo"), None);
        // Addresses, struck text and code.
        assert_eq!(word("https://medium.com/@ad"), None);
        assert_eq!(word("no (~~des"), None);
        assert_eq!(word("run `x (@ad"), None);
    }

    #[test]
    fn names_match_over_several_words_and_without_accents() {
        let person = |query| person_match(query, "jsmith", ["José María Smith"], "");
        assert_eq!(person("jose"), Some(1));
        assert_eq!(person("josé mar"), Some(1));
        assert_eq!(person("maria sm"), Some(1));
        assert_eq!(person("jose sm"), None);
        assert!(channel_matches("release no", "Release notes", None));
        assert!(channel_matches("cafe", "Le Café", None));
        assert!(!channel_matches("notes re", "Release notes", None));
    }

    #[test]
    fn the_server_is_not_asked_for_the_rest_of_a_sentence() {
        let mut people = PeopleAsk::<()>::default();
        assert_eq!(people.ask('@', "ada t").as_deref(), Some("ada t"));
        people.answer("ada t", Vec::new());
        assert_eq!(people.ask('@', "ada th"), None);
        assert!(!people.waits());
        assert_eq!(people.ask('@', "ada").as_deref(), Some("ada"));
    }

    #[test]
    fn a_choice_replaces_the_word_at_the_cursor() {
        let done = |before, after, value| {
            let (before, after) = complete(before, after, value);
            format!("{before}|{after}")
        };
        assert_eq!(done("hi @ad", "", "@ada"), "hi @ada |");
        assert_eq!(done("hi @ad", " and all", "@ada"), "hi @ada |and all");
        assert_eq!(done("hi @a", "da, look", "@ada"), "hi @ada |da, look");
        assert_eq!(done("hi @a", "da look", "@ada"), "hi @ada |look");
        // What comes after the cursor is another word.
        assert_eq!(done("@", "hello", "@ada"), "@ada |hello");
        assert_eq!(done("é :ta", "\nnext", "🎉"), "é 🎉 |\nnext");
    }

    #[test]
    fn people_are_asked_about_once_and_kept_while_they_fit() {
        let mut ask = PeopleAsk::default();
        assert!(!ask.waits());
        assert_eq!(ask.ask('@', "A").as_deref(), Some("a"));
        assert_eq!(ask.ask('@', "a"), None);
        assert!(ask.waits());
        assert!(ask.answer("a", vec!["ada"]));
        assert!(!ask.waits());
        assert_eq!(ask.ask('@', "ad").as_deref(), Some("ad"));
        assert_eq!(ask.matches("ad").count(), 1);
        assert_eq!(ask.matches("b").count(), 0);
        assert_eq!(ask.ask(':', "ad"), None);
        assert!(!ask.waits());
        assert!(!ask.answer("ad", vec![]));
    }

    #[test]
    fn people_match_by_the_start_of_a_word() {
        let kind = |query| person_match(query, "ada.l", ["Ada Lovelace"], "Head of Design");
        assert_eq!(kind("ad"), Some(0));
        assert_eq!(kind("lov"), Some(1));
        assert_eq!(kind("des"), Some(2));
        assert_eq!(kind("esign"), None);
        assert_eq!(person_match("", "bea", [], ""), Some(0));
    }

    #[test]
    fn channels_match_by_the_start_of_a_word() {
        assert!(channel_matches("r", "Random", None));
        assert!(!channel_matches("r", "Engineering", Some("engineering")));
        assert!(channel_matches("town-s", "The square", Some("town-square")));
        assert!(channel_matches("sq", "Town Square", None));
    }

    #[test]
    fn groups_match_by_name_first() {
        let group = |name: &str, shown: &str| Group {
            name: name.into(),
            display_name: shown.into(),
            ..Group::default()
        };
        let groups = [
            group("web", "Design for web"),
            group("designers", "Everyone"),
            group("qa", "Quality"),
        ];
        let found = |query, limit| {
            matching_groups(&groups, query, limit)
                .into_iter()
                .map(|group| group.name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(found("des", 3), ["designers", "web"]);
        assert_eq!(found("", 2), ["designers", "qa"]);
    }

    #[test]
    fn emoji_match_as_mattermost_sorts_them() {
        let system: [&[&str]; 3] = [&["tada"], &["+1", "thumbsup"], &["octagonal_sign", "stop"]];
        let find = |query, frequent: &[&'static str]| {
            matching_emoji(
                query,
                8,
                frequent.iter().copied(),
                system.into_iter(),
                ["up_arrow_ta"].into_iter(),
            )
        };
        assert_eq!(find("ta", &[]), ["tada", "octagonal_sign", "up_arrow_ta"]);
        assert_eq!(find("up", &[]), ["up_arrow_ta", "thumbsup"]);
        assert_eq!(find("ta", &["up_arrow_ta"])[0], "up_arrow_ta");
        assert!(find("t", &[]).is_empty());
    }

    #[test]
    fn a_wide_mention_its_writer_may_not_use_is_noted() {
        let noted = |text: &str, may: bool| {
            let mut post = Post::default();
            note_wide_off(&mut post.props, text, may);
            wide_off(&post)
        };
        assert!(noted("@channel lunch", false));
        assert!(!noted("@channel lunch", true));
        assert!(!noted("`@channel` is for admins", false));
    }

    #[test]
    fn a_group_mention_its_writer_may_not_use_is_noted() {
        let groups = [Group {
            name: "developers".into(),
            ..Group::default()
        }];
        let noted = |text: &str, may: bool| {
            let mut post = Post::default();
            note_groups_off(&mut post.props, text, &groups, may);
            groups_off(&post)
        };
        assert!(noted("@Developers, lunch?", false));
        assert!(!noted("@Developers, lunch?", true));
        assert!(!noted("@ada, lunch?", false));
        assert!(!noted("`@developers` is for admins", false));
    }

    #[test]
    fn channel_wide_mentions_outside_code_only() {
        assert!(mentions_channel_wide("@channel lunch is here"));
        // Code that shows fences, in a longer fence, mentions no one.
        assert!(!mentions_channel_wide(
            "````\n```\n@channel\n```\n@all\n````"
        ));
        assert!(mentions_channel_wide("````\n```\n````\n@here"));
        assert!(!mentions_channel_wide(
            "- a\n  - b\n    ```\n    @channel\n    ```"
        ));
        assert!(mentions_channel_wide("heads up @HERE."));
        assert!(mentions_channel_wide("ping @all, thanks"));
        assert!(!mentions_channel_wide("@channels and @hereford"));
        assert!(!mentions_channel_wide("mail ada@all.example"));
        assert!(!mentions_channel_wide("run `@channel` here"));
        assert!(!mentions_channel_wide("```\n@all\n```"));
    }

    #[test]
    fn group_mentions_ask_past_five_people() {
        let group = |name: &str, member_count| Group {
            name: name.into(),
            member_count,
            allow_reference: true,
            ..Default::default()
        };
        let groups = [group("design-team", 4), group("qa.leads", 3)];
        assert_eq!(groups_to_ask_about("hi @design-team", &groups), None);
        assert_eq!(
            groups_to_ask_about("@Design-Team and @qa.leads.", &groups),
            Some((vec!["@design-team".into(), "@qa.leads".into()], 7))
        );
        assert_eq!(
            mentioned_handles("@design-team: hi, @ada:org"),
            ["design-team", "ada:org"]
        );
        assert_eq!(
            groups_to_ask_about("`@design-team` @qa.leads @qa.leads", &groups),
            None
        );
        assert_eq!(
            groups_to_ask_about("ada@design-team.example", &groups),
            None
        );
    }

    #[test]
    fn persistent_notifications_need_named_recipients_within_the_limit() {
        let team = Group {
            name: "team".into(),
            member_count: 8,
            ..Default::default()
        };
        let groups = [team];
        let ask = |text: &str| persistent_ask(text, false, 5, &groups);
        assert_eq!(ask("ping"), PersistentAsk::TooFew);
        assert_eq!(ask("`@ada` in code"), PersistentAsk::TooFew);
        assert_eq!(
            ask("@ada and @Channel"),
            PersistentAsk::ChannelWide("@channel".into())
        );
        assert_eq!(ask("@ada @ken"), PersistentAsk::Confirm);
        assert_eq!(
            ask("@ada and @team"),
            PersistentAsk::TooMany { max: 5, count: 9 }
        );
        // A DM is with one person, who needs no mention.
        assert_eq!(
            persistent_ask("hi", true, 5, &groups),
            PersistentAsk::Confirm
        );
    }

    #[test]
    fn the_server_names_who_is_not_in_the_channel() {
        let mut post = Post::default();
        assert!(not_in_channel(&post).is_empty());
        post.props.insert(
            "add_channel_member".into(),
            serde_json::json!({ "not_in_channel_user_ids": ["cyd", ""] }),
        );
        assert_eq!(not_in_channel(&post), ["cyd"]);
    }
}
