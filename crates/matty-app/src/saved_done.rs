//! Saved messages as a to-do list (#1529): a saved message can be marked
//! done without unsaving it, and the Saved pane splits into To do and
//! Done. Mattermost has no such mark, so each one is the user's own
//! preference (category [`CATEGORY`], the post's id as name, "true"),
//! which syncs to their other Matty windows and devices.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{App, Global};
use matty_api::models::Preference;

/// The preference category that holds the marks.
pub const CATEGORY: &str = "matty_saved_done";
/// The category that marks mentions handled (#1638), the same way.
pub const MENTION_CATEGORY: &str = "matty_mention_done";

/// Saves marks (true) or deletes them (false).
pub type Save = Rc<dyn Fn(Vec<Preference>, bool, &mut App)>;

/// The saved messages marked done, and how the signed-in window saves a
/// change.
#[derive(Clone, Default)]
pub struct SavedDone {
    done: Rc<HashSet<String>>,
    /// Mentions marked handled (#1638).
    mentions: Rc<HashSet<String>>,
    save: Option<Save>,
    /// The marks came from the user's preferences, which also hold the
    /// saved list, so an empty saved list after this is real.
    loaded: bool,
}

impl Global for SavedDone {}

impl SavedDone {
    /// Nothing marked yet; changes go through `save`.
    pub fn new(save: Save) -> Self {
        Self {
            done: Rc::default(),
            mentions: Rc::default(),
            save: Some(save),
            loaded: false,
        }
    }
}

/// The posts marked done, from the user's preferences.
pub fn from_preferences(preferences: &[Preference]) -> HashSet<String> {
    marked_in(preferences, CATEGORY)
}

fn marked_in(preferences: &[Preference], category: &str) -> HashSet<String> {
    preferences
        .iter()
        .filter(|p| p.category == category && p.value == "true")
        .map(|p| p.name.clone())
        .collect()
}

/// The preference that marks `post_id` done.
pub fn preference(post_id: &str) -> Preference {
    preference_in(CATEGORY, post_id)
}

fn preference_in(category: &str, post_id: &str) -> Preference {
    Preference {
        user_id: String::new(),
        category: category.to_string(),
        name: post_id.to_string(),
        value: "true".to_string(),
    }
}

/// Takes the marks from the user's preferences.
pub fn load(preferences: &[Preference], cx: &mut App) {
    let done = from_preferences(preferences);
    let mentions = marked_in(preferences, MENTION_CATEGORY);
    let mut marks = cx.try_global::<SavedDone>().cloned().unwrap_or_default();
    if *marks.done != done || *marks.mentions != mentions || !marks.loaded {
        marks.done = Rc::new(done);
        marks.mentions = Rc::new(mentions);
        marks.loaded = true;
        cx.set_global(marks);
    }
}

/// Whether the user's preferences, which hold the saved list, have
/// loaded here.
pub fn loaded(cx: &App) -> bool {
    cx.try_global::<SavedDone>()
        .is_some_and(|marks| marks.loaded)
}

/// Whether the saved post `post_id` is marked done.
pub fn done(post_id: &str, cx: &App) -> bool {
    cx.try_global::<SavedDone>()
        .is_some_and(|marks| marks.done.contains(post_id))
}

/// Whether marks can change here: a window is signed in.
pub fn editable(cx: &App) -> bool {
    cx.try_global::<SavedDone>()
        .is_some_and(|marks| marks.save.is_some())
}

/// Whether the mention `post_id` is marked handled (#1638).
pub fn mention_done(post_id: &str, cx: &App) -> bool {
    cx.try_global::<SavedDone>()
        .is_some_and(|marks| marks.mentions.contains(post_id))
}

/// Marks posts done or to do, at once here and then on the server.
pub fn set(post_ids: &[String], done: bool, cx: &mut App) {
    set_in(CATEGORY, post_ids, done, cx);
}

/// Marks mentions handled or not (#1638), as [`set`] does saved ones.
pub fn set_mentions(post_ids: &[String], done: bool, cx: &mut App) {
    set_in(MENTION_CATEGORY, post_ids, done, cx);
}

fn set_in(category: &str, post_ids: &[String], done: bool, cx: &mut App) {
    let Some(mut marks) = cx.try_global::<SavedDone>().cloned() else {
        return;
    };
    let mentions = category == MENTION_CATEGORY;
    let mut set = if mentions {
        (*marks.mentions).clone()
    } else {
        (*marks.done).clone()
    };
    let changed: Vec<Preference> = post_ids
        .iter()
        .filter(|id| {
            if done {
                set.insert((*id).clone())
            } else {
                set.remove(*id)
            }
        })
        .map(|id| preference_in(category, id))
        .collect();
    if changed.is_empty() {
        return;
    }
    if mentions {
        marks.mentions = Rc::new(set);
    } else {
        marks.done = Rc::new(set);
    }
    let save = marks.save.clone();
    cx.set_global(marks);
    if let Some(save) = save {
        save(changed, done, cx);
    }
}

/// The marks on posts no longer saved, which unsaving leaves behind.
pub fn stale(saved: &HashSet<String>, cx: &App) -> Vec<String> {
    cx.try_global::<SavedDone>()
        .filter(|marks| marks.loaded)
        .map_or_else(Vec::new, |marks| {
            marks
                .done
                .iter()
                .filter(|id| !saved.contains(*id))
                .cloned()
                .collect()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_come_from_their_own_category() {
        let mut other = preference("p2");
        other.category = "flagged_post".into();
        let mut off = preference("p3");
        off.value = "false".into();
        let mention = preference_in(MENTION_CATEGORY, "p4");
        let done = from_preferences(&[preference("p1"), other, off, mention.clone()]);
        assert_eq!(done, HashSet::from(["p1".to_string()]));
        assert_eq!(
            marked_in(&[preference("p1"), mention], MENTION_CATEGORY),
            HashSet::from(["p4".to_string()])
        );
    }
}
