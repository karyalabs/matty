//! "Notify me when they're online" (#1487), as Teams' "Notify when
//! available": the user asks once from someone's profile, and when that
//! person next comes online Matty says so, then forgets the ask.
//! Mattermost has nothing like it, so each ask is the user's own
//! preference (category [`CATEGORY`], the person's id as name, "true"),
//! which syncs to their other Matty windows and devices and is deleted
//! once it has fired.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{App, Global};
use matty_api::models::Preference;

/// The preference category that holds the asks.
pub const CATEGORY: &str = "matty_notify_online";

/// Saves one ask (true) or deletes it (false).
pub type Save = Rc<dyn Fn(Preference, bool, &mut App)>;

/// The people waited for, and how the signed-in window saves a change.
#[derive(Clone, Default)]
pub struct OnlineWatch {
    people: Rc<HashSet<String>>,
    save: Option<Save>,
}

impl Global for OnlineWatch {}

impl OnlineWatch {
    /// No one waited for yet; changes go through `save`.
    pub fn new(save: Save) -> Self {
        Self {
            people: Rc::default(),
            save: Some(save),
        }
    }
}

/// The people waited for, from the user's preferences.
pub fn from_preferences(preferences: &[Preference]) -> HashSet<String> {
    preferences
        .iter()
        .filter(|p| p.category == CATEGORY && p.value == "true")
        .map(|p| p.name.clone())
        .collect()
}

/// The preference that holds the ask for `user_id`.
pub fn preference(user_id: &str) -> Preference {
    Preference {
        user_id: String::new(),
        category: CATEGORY.to_string(),
        name: user_id.to_string(),
        value: "true".to_string(),
    }
}

/// Takes the asks from the user's preferences. Returns the people waited
/// for when that changed, so their statuses can be watched.
pub fn load(preferences: &[Preference], cx: &mut App) -> Option<Vec<String>> {
    let people = from_preferences(preferences);
    let mut watch = cx.try_global::<OnlineWatch>().cloned().unwrap_or_default();
    if *watch.people == people {
        return None;
    }
    let ids = people.iter().cloned().collect();
    watch.people = Rc::new(people);
    cx.set_global(watch);
    Some(ids)
}

/// Whether the user waits for `user_id` to come online.
pub fn watched(user_id: &str, cx: &App) -> bool {
    cx.try_global::<OnlineWatch>()
        .is_some_and(|watch| watch.people.contains(user_id))
}

/// Everyone the user waits for (#1887).
pub fn people(cx: &App) -> Vec<String> {
    cx.try_global::<OnlineWatch>()
        .map(|watch| watch.people.iter().cloned().collect())
        .unwrap_or_default()
}

/// Whether asks can change here: a window is signed in.
pub fn editable(cx: &App) -> bool {
    cx.try_global::<OnlineWatch>()
        .is_some_and(|watch| watch.save.is_some())
}

/// Starts or stops waiting for `user_id`, at once here and then on the
/// server.
pub fn set(user_id: &str, watch_them: bool, cx: &mut App) {
    let Some(mut watch) = cx.try_global::<OnlineWatch>().cloned() else {
        return;
    };
    let mut people = (*watch.people).clone();
    let changed = if watch_them {
        people.insert(user_id.to_string())
    } else {
        people.remove(user_id)
    };
    if !changed {
        return;
    }
    watch.people = Rc::new(people);
    let save = watch.save.clone();
    cx.set_global(watch);
    if let Some(save) = save {
        save(preference(user_id), watch_them, cx);
    }
}

/// Stops waiting for `user_id` here only, for a window that deletes the
/// ask itself: [`set`] would call back into it while it is updating.
pub fn forget(user_id: &str, cx: &mut App) {
    let Some(mut watch) = cx.try_global::<OnlineWatch>().cloned() else {
        return;
    };
    let mut people = (*watch.people).clone();
    if people.remove(user_id) {
        watch.people = Rc::new(people);
        cx.set_global(watch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_asks_in_the_category_count() {
        let preferences = [
            preference("ada"),
            Preference {
                category: "matty_dnd_allow".into(),
                name: "bob".into(),
                value: "true".into(),
                user_id: String::new(),
            },
        ];
        assert_eq!(
            from_preferences(&preferences),
            HashSet::from(["ada".to_string()])
        );
    }
}
