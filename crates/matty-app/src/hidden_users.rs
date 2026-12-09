//! Hidden people (#1490): the user can hide someone's messages, as
//! Discord's block and Slack's "Hide messages" do. Their posts fold to a
//! line with Show, their files and previews stay out, and they don't
//! notify. Mattermost has no such list, so it is the user's own
//! preference (category [`CATEGORY`], the person's id as name, "true"),
//! synced to their other Matty windows and devices. The posts still
//! reach the server and count as unread; this only changes what Matty
//! draws.
//!
//! Muted words (#1493) work the same way, as Discord's and X's do: a post
//! that holds one folds and doesn't notify. They are one preference in
//! [`WORDS_CATEGORY`], one word or phrase a line.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{App, Global};
use matty_api::models::Preference;

/// The preference category that holds the list.
pub const CATEGORY: &str = "matty_hidden_users";

/// The preference category that holds the muted words.
pub const WORDS_CATEGORY: &str = "matty_muted_words";

/// At most this many characters of muted words, under the server's limit
/// on a preference's value.
pub const WORDS_MAX: usize = 2000;

/// Saves one person's place on the list: true hides, false deletes.
pub type Save = Rc<dyn Fn(Preference, bool, &mut App)>;

/// The people hidden, the posts shown anyway this session, and how the
/// signed-in window saves a change. Views observe this global to redraw.
#[derive(Clone, Default)]
pub struct HiddenUsers {
    people: Rc<HashSet<String>>,
    /// Muted words and phrases, lowercase.
    words: Rc<Vec<String>>,
    shown: Rc<HashSet<String>>,
    save: Option<Save>,
}

impl Global for HiddenUsers {}

impl HiddenUsers {
    /// No one hidden yet; changes go through `save`.
    pub fn new(save: Save) -> Self {
        Self {
            save: Some(save),
            ..Self::default()
        }
    }
}

/// The people hidden, from the user's preferences.
pub fn from_preferences(preferences: &[Preference]) -> HashSet<String> {
    preferences
        .iter()
        .filter(|p| p.category == CATEGORY && p.value == "true")
        .map(|p| p.name.clone())
        .collect()
}

/// The preference that hides `user_id`.
pub fn preference(user_id: &str) -> Preference {
    Preference {
        user_id: String::new(),
        category: CATEGORY.to_string(),
        name: user_id.to_string(),
        value: "true".to_string(),
    }
}

/// The muted words, from the user's preferences.
pub fn words_from_preferences(preferences: &[Preference]) -> Vec<String> {
    preferences
        .iter()
        .find(|p| p.category == WORDS_CATEGORY)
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

/// The preference that holds `words`.
pub fn words_preference(words: &[String]) -> Preference {
    Preference {
        user_id: String::new(),
        category: WORDS_CATEGORY.to_string(),
        name: "list".to_string(),
        value: words.join("\n"),
    }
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

/// Takes the lists from the user's preferences.
pub fn load(preferences: &[Preference], cx: &mut App) {
    let people = from_preferences(preferences);
    let words = words_from_preferences(preferences);
    let mut hidden = cx.try_global::<HiddenUsers>().cloned().unwrap_or_default();
    if *hidden.people != people || *hidden.words != words {
        hidden.people = Rc::new(people);
        hidden.words = Rc::new(words);
        cx.set_global(hidden);
    }
}

/// The muted words, for the settings page.
pub fn words(cx: &App) -> Vec<String> {
    cx.try_global::<HiddenUsers>()
        .map(|hidden| (*hidden.words).clone())
        .unwrap_or_default()
}

/// Whether `text` holds a muted word.
pub fn muted(text: &str, cx: &App) -> bool {
    cx.try_global::<HiddenUsers>()
        .is_some_and(|hidden| holds_word(text, &hidden.words))
}

/// Replaces the muted words, at once here and then on the server.
/// Returns false when they are too long to keep.
pub fn set_words(words: Vec<String>, cx: &mut App) -> bool {
    let Some(mut hidden) = cx.try_global::<HiddenUsers>().cloned() else {
        return false;
    };
    let preference = words_preference(&words);
    if preference.value.chars().count() > WORDS_MAX {
        return false;
    }
    let keep = !words.is_empty();
    hidden.words = Rc::new(words);
    let save = hidden.save.clone();
    cx.set_global(hidden);
    if let Some(save) = save {
        save(preference, keep, cx);
    }
    true
}

/// The people hidden, by user id, for the settings page (#1574).
pub fn people(cx: &App) -> Vec<String> {
    let mut people: Vec<String> = cx
        .try_global::<HiddenUsers>()
        .map(|hidden| hidden.people.iter().cloned().collect())
        .unwrap_or_default();
    people.sort();
    people
}

/// How many messages the user hid on this device (#1566).
pub fn hidden_posts(cx: &App) -> usize {
    crate::settings::SettingsStore::try_global(cx)
        .map(|store| store.read(cx).get().hidden_posts.len())
        .unwrap_or(0)
}

/// "Show all" on the settings page (#1574): every hidden message comes
/// back on this device.
pub fn show_all_posts(cx: &mut App) {
    let Some(store) = crate::settings::SettingsStore::try_global(cx) else {
        return;
    };
    store.update(cx, |store, cx| {
        store.update(cx, |settings| settings.hidden_posts.clear())
    });
    // Views remeasure their rows when this global changes.
    if let Some(hidden) = cx.try_global::<HiddenUsers>().cloned() {
        cx.set_global(hidden);
    }
}

/// Whether `user_id` is hidden.
pub fn hidden(user_id: &str, cx: &App) -> bool {
    !user_id.is_empty()
        && cx
            .try_global::<HiddenUsers>()
            .is_some_and(|hidden| hidden.people.contains(user_id))
}

/// Why a post folds away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    /// Its author is hidden.
    Person,
    /// It holds a muted word.
    Word,
    /// The user hid this one message on this device (#1566).
    Message,
}

/// Whether the post `post_id` by `author_id` saying `text` folds away,
/// and why, unless the user has shown it.
pub fn folds(author_id: &str, post_id: &str, text: &str, cx: &App) -> Option<Fold> {
    let hidden = cx.try_global::<HiddenUsers>()?;
    if hidden.shown.contains(post_id) {
        return None;
    }
    if hidden_post(post_id, cx) {
        Some(Fold::Message)
    } else if !author_id.is_empty() && hidden.people.contains(author_id) {
        Some(Fold::Person)
    } else if holds_word(text, &hidden.words) {
        Some(Fold::Word)
    } else {
        None
    }
}

/// Whether the user hid the message `post_id` on this device.
fn hidden_post(post_id: &str, cx: &App) -> bool {
    crate::settings::SettingsStore::try_global(cx).is_some_and(|store| {
        store
            .read(cx)
            .get()
            .hidden_posts
            .iter()
            .any(|id| id == post_id)
    })
}

/// "Hide message" (#1566): folds the message `post_id` on this device, or
/// with `hide` false brings it back. Mattermost can't hide one post; this
/// is for a spoiler or a bot's wall of output, and never reaches the
/// server.
pub fn hide_post(post_id: &str, hide: bool, cx: &mut App) {
    let Some(store) = crate::settings::SettingsStore::try_global(cx) else {
        return;
    };
    store.update(cx, |store, cx| {
        store.update(cx, |settings| settings.hide_post(post_id, hide))
    });
    // Views remeasure their rows when this global changes.
    let Some(mut hidden) = cx.try_global::<HiddenUsers>().cloned() else {
        return;
    };
    let mut shown = (*hidden.shown).clone();
    shown.remove(post_id);
    hidden.shown = Rc::new(shown);
    cx.set_global(hidden);
}

/// Shows one folded post, for this session.
pub fn show(post_id: &str, cx: &mut App) {
    let Some(mut hidden) = cx.try_global::<HiddenUsers>().cloned() else {
        return;
    };
    let mut shown = (*hidden.shown).clone();
    if shown.insert(post_id.to_string()) {
        hidden.shown = Rc::new(shown);
        cx.set_global(hidden);
    }
}

/// Whether the list can change here: a window is signed in.
pub fn editable(cx: &App) -> bool {
    cx.try_global::<HiddenUsers>()
        .is_some_and(|hidden| hidden.save.is_some())
}

/// Hides `user_id` or shows them again, at once here and then on the
/// server.
pub fn set(user_id: &str, hide: bool, cx: &mut App) {
    let Some(mut hidden) = cx.try_global::<HiddenUsers>().cloned() else {
        return;
    };
    let mut people = (*hidden.people).clone();
    let changed = if hide {
        people.insert(user_id.to_string())
    } else {
        people.remove(user_id)
    };
    if !changed {
        return;
    }
    hidden.people = Rc::new(people);
    let save = hidden.save.clone();
    cx.set_global(hidden);
    if let Some(save) = save {
        save(preference(user_id), hide, cx);
    }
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
    fn only_hidden_people_are_on_the_list() {
        let mut other = preference("bob");
        other.category = "matty_dnd_allow".into();
        assert_eq!(
            from_preferences(&[preference("ada"), other]),
            HashSet::from(["ada".to_string()])
        );
    }
}
