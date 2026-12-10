//! VIPs (#1496), as Slack's VIP list: every message from these people
//! notifies, in any channel the user hasn't muted, whatever the channel's
//! or the account's "notify me about" says. Mattermost has no such list,
//! so it is the user's own preference (category [`CATEGORY`], the
//! person's id as name, "true" or "false") and syncs to their other Matty
//! windows and devices. Desktop notifications only; the server's mobile
//! push doesn't know it.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{App, Global};
use matty_api::models::Preference;

/// The preference category that holds the list.
pub const CATEGORY: &str = "matty_vip";

/// Saves one person's place on the list.
pub type Save = Rc<dyn Fn(&str, bool, &mut App)>;

/// The list, and how the signed-in window saves a change to it.
#[derive(Clone, Default)]
pub struct Vips {
    people: Rc<HashSet<String>>,
    save: Option<Save>,
}

impl Global for Vips {}

impl Vips {
    /// An empty list whose changes go through `save`.
    pub fn new(save: Save) -> Self {
        Self {
            people: Rc::default(),
            save: Some(save),
        }
    }
}

/// The people on the list, from the user's preferences.
pub fn from_preferences(preferences: &[Preference]) -> HashSet<String> {
    preferences
        .iter()
        .filter(|p| p.category == CATEGORY && p.value == "true")
        .map(|p| p.name.clone())
        .collect()
}

/// The preference that puts `user_id` on the list or takes them off.
pub fn preference(user_id: &str, allowed: bool) -> Preference {
    Preference {
        user_id: String::new(),
        category: CATEGORY.to_string(),
        name: user_id.to_string(),
        value: allowed.to_string(),
    }
}

/// Takes the list from the user's preferences.
pub fn load(preferences: &[Preference], cx: &mut App) {
    let people = from_preferences(preferences);
    let mut list = cx.try_global::<Vips>().cloned().unwrap_or_default();
    if *list.people != people {
        list.people = Rc::new(people);
        cx.set_global(list);
    }
}

/// Whether `user_id` is a VIP.
pub fn is_vip(user_id: &str, cx: &App) -> bool {
    cx.try_global::<Vips>()
        .is_some_and(|list| list.people.contains(user_id))
}

/// Everyone marked, by user id, for the notification sound (#1791).
pub fn people(cx: &App) -> Vec<String> {
    cx.try_global::<Vips>()
        .map(|list| list.people.iter().cloned().collect())
        .unwrap_or_default()
}

/// Whether the list can change here: a window is signed in.
pub fn editable(cx: &App) -> bool {
    cx.try_global::<Vips>()
        .is_some_and(|list| list.save.is_some())
}

/// Puts `user_id` on the list or takes them off, at once here and then on
/// the server.
pub fn set(user_id: &str, allow: bool, cx: &mut App) {
    let Some(mut list) = cx.try_global::<Vips>().cloned() else {
        return;
    };
    let mut people = (*list.people).clone();
    if allow {
        people.insert(user_id.to_string());
    } else {
        people.remove(user_id);
    }
    list.people = Rc::new(people);
    let save = list.save.clone();
    cx.set_global(list);
    if let Some(save) = save {
        save(user_id, allow, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people_set_to_true_are_on_the_list() {
        let preferences = [
            preference("ada", true),
            preference("bob", false),
            Preference {
                category: "matty_dnd_allow".into(),
                name: "cy".into(),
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
