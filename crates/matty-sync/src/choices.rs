//! What the user chose that Mattermost has no setting for: people whose
//! messages they hid, words they muted, and when a channel's mute ends. Each is
//! the user's own preference on the server, so every Matty they use follows.

use std::collections::{HashMap, HashSet};

use matty_api::models::Preference;

/// The people hidden: the person's id as name, "true" as value.
pub const HIDDEN_PEOPLE: &str = "matty_hidden_users";

/// The muted words: one preference, one word or phrase a line.
pub const MUTED_WORDS: &str = "matty_muted_words";

/// When each timed mute ends: the channel's id as name, Unix milliseconds as
/// value. 0 is a mute that ended or was changed by hand.
pub const MUTE_UNTIL: &str = "matty_mute_until";

/// When a snoozed thread comes back: its first message's id as name, Unix
/// milliseconds as value.
pub const THREAD_SNOOZE: &str = "matty_thread_snooze";

/// When a thread was pinned to the top of the list, the same way.
pub const THREAD_PIN: &str = "matty_thread_pin";

/// When a snoozed mention comes back, by the message's id.
pub const MENTION_SNOOZE: &str = "matty_mention_snooze";

/// The mentions marked done: the message's id as name, "true" as value.
pub const MENTION_DONE: &str = "matty_mention_done";

/// The saved messages marked done, the same way.
pub const SAVED_DONE: &str = "matty_saved_done";

/// Private notes on people, by their id.
pub const PERSON_NOTES: &str = "matty_user_notes";

/// Private notes on channels, by their id.
pub const CHANNEL_NOTES: &str = "matty_channel_notes";

/// Private notes on saved messages, by their id.
pub const SAVED_NOTES: &str = "matty_saved_notes";

/// The longest private note, in characters.
pub const NOTE_MAX: usize = 300;

/// One of the user's own preferences, as saved and as compared.
pub fn preference(category: &str, name: &str, value: impl ToString) -> Preference {
    Preference {
        user_id: String::new(),
        category: category.to_string(),
        name: name.to_string(),
        value: value.to_string(),
    }
}

/// A private note as it is kept: on one line, at most [`NOTE_MAX`]
/// characters.
pub fn one_line(note: &str) -> String {
    let line = note.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(NOTE_MAX).collect()
}

/// The names set to "true" in `category`.
pub fn names_in(preferences: &[Preference], category: &str) -> HashSet<String> {
    preferences
        .iter()
        .filter(|p| p.category == category && p.value == "true")
        .map(|p| p.name.clone())
        .collect()
}

/// The muted words, from the user's preferences.
pub fn muted_words(preferences: &[Preference]) -> Vec<String> {
    preferences
        .iter()
        .find(|p| p.category == MUTED_WORDS)
        .map(|p| parse_words(&p.value))
        .unwrap_or_default()
}

/// One word or phrase a line, trimmed, lowercase, without repeats.
pub fn parse_words(value: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in value.lines().map(|line| line.trim().to_lowercase()) {
        if !word.is_empty() && !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

/// Whether `text` holds one of `words` as a whole word or phrase.
pub fn holds_word(text: &str, words: &[String]) -> bool {
    if words.is_empty() {
        return false;
    }
    let text = text.to_lowercase();
    words.iter().any(|word| {
        text.match_indices(word.as_str()).any(|(at, found)| {
            let before = text[..at].chars().next_back();
            let after = text[at + found.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    })
}

/// When each timed mute ends, by channel.
pub fn mute_ends(preferences: &[Preference]) -> HashMap<String, i64> {
    preferences
        .iter()
        .filter(|p| p.category == MUTE_UNTIL)
        .filter_map(|p| {
            let until = p.value.parse::<i64>().ok().filter(|until| *until > 0)?;
            Some((p.name.clone(), until))
        })
        .collect()
}

/// The preference that records `channel`'s mute ending at `until`, or clears
/// it with 0.
pub fn mute_until(channel: &str, until: Option<i64>) -> Preference {
    preference(MUTE_UNTIL, channel, until.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muted_words_match_whole_words_and_phrases() {
        let words = parse_words("Spoiler\n  release date \n\nspoiler");
        assert_eq!(words, ["spoiler", "release date"]);
        assert!(holds_word("No SPOILERS? Spoiler!", &words));
        assert!(holds_word("the release date moved", &words));
        assert!(!holds_word("spoilers only", &words));
        assert!(!holds_word("release dates", &words));
        assert!(!holds_word("anything", &[]));
    }

    #[test]
    fn ended_mutes_are_not_read_back() {
        let ends = mute_ends(&[
            mute_until("town", Some(5)),
            mute_until("gone", None),
            preference("favorite_channel", "town", true),
        ]);
        assert_eq!(ends, HashMap::from([("town".to_owned(), 5)]));
    }
}
