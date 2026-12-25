//! Saved replies: text the user keeps to send again. Mattermost has no such
//! list, so each is the user's own preference: when it was saved, in Unix
//! milliseconds, as name, and the text as value.

use matty_api::models::Preference;

/// The preference category that holds the replies.
pub const CATEGORY: &str = "matty_saved_replies";

/// The longest reply a preference holds (Mattermost's limit on a
/// preference's value, in characters).
pub const MAX_CHARS: usize = 2000;

/// Text the user keeps to send again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedReply {
    /// When it was saved, which names its preference.
    pub slot: i64,
    /// The name the user gave it.
    pub name: Option<String>,
    /// What it says.
    pub text: String,
}

/// How a named reply is kept in its preference's value; a reply with no
/// name is kept as its bare text, as before names existed.
#[derive(serde::Serialize, serde::Deserialize)]
struct Stored {
    name: String,
    text: String,
}

/// The preference value for a reply named `name` (blank: no name).
pub fn encode(name: &str, text: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        return text.to_string();
    }
    serde_json::to_string(&Stored {
        name: name.to_string(),
        text: text.to_string(),
    })
    .unwrap_or_else(|_| text.to_string())
}

/// The name and text kept in a preference value.
fn decode(value: &str) -> (Option<String>, String) {
    match serde_json::from_str::<Stored>(value) {
        Ok(stored) if value.starts_with('{') => (named(&stored.name), stored.text),
        _ => (None, value.to_string()),
    }
}

/// A reply's name as typed; blank is none.
pub fn named(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The replies among the user's preferences, oldest first.
pub fn from_preferences(preferences: &[Preference]) -> Vec<SavedReply> {
    let mut replies: Vec<SavedReply> = preferences
        .iter()
        .filter(|p| p.category == CATEGORY && !p.value.trim().is_empty())
        .filter_map(|p| {
            let (name, text) = decode(&p.value);
            Some(SavedReply {
                slot: p.name.parse().ok()?,
                name,
                text,
            })
        })
        .collect();
    replies.sort_by_key(|reply| reply.slot);
    replies
}

/// Where a reply saved at `now` goes: then, or just after the newest of
/// `slots` when the clock says otherwise.
pub fn new_slot(slots: impl Iterator<Item = i64>, now: i64) -> i64 {
    slots.max().map_or(now, |newest| now.max(newest + 1))
}

/// A reply's name, or its first line with words in it, without Markdown's
/// marks; either cut to fit a menu.
pub fn title(name: Option<&str>, text: &str) -> String {
    let cut = |line: &str, more: bool| -> String {
        let title: String = line.chars().take(48).collect();
        if more || line.chars().count() > 48 {
            return format!("{}…", title.trim_end());
        }
        title
    };
    if let Some(name) = name {
        return cut(name, false);
    }
    let plain = |line: &str| -> String {
        line.trim_start_matches(['#', '>', ' '])
            .chars()
            .filter(|c| !matches!(c, '*' | '`' | '~'))
            .collect::<String>()
            .trim()
            .to_string()
    };
    let lines: Vec<String> = text
        .lines()
        .map(plain)
        .filter(|line| !line.is_empty())
        .collect();
    let first = lines
        .iter()
        .position(|line| line.chars().any(char::is_alphanumeric))
        .unwrap_or_default();
    let line = lines.get(first).map(String::as_str).unwrap_or_default();
    cut(line, lines.len() > first + 1)
}

/// `text` with `{name}`, `{channel}` and `{date}` filled in. One with nothing
/// to fill it, and any other braces, stay as typed.
pub fn fill(text: &str, channel: &str, person: Option<&str>, date: &str) -> String {
    let mut text = text.replace("{date}", date);
    if !channel.is_empty() {
        text = text.replace("{channel}", channel);
    }
    if let Some(person) = person.filter(|person| !person.is_empty()) {
        text = text.replace("{name}", person);
    }
    text
}
