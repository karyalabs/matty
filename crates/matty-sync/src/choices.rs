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

/// One of the user's own preferences, as saved and as compared.
pub fn preference(category: &str, name: &str, value: impl ToString) -> Preference {
    Preference {
        user_id: String::new(),
        category: category.to_string(),
        name: name.to_string(),
        value: value.to_string(),
    }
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
