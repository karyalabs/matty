//! Hidden people (#1490): the user can hide someone's messages, as
//! Discord's block and Slack's "Hide messages" do. Their posts fold to a
//! line with Show, their files and previews stay out, and they don't
//! notify. Mattermost has no such list, so it is the user's own
//! preference (category [`CATEGORY`], the person's id as name, "true"),
//! synced to their other Matty windows and devices. The posts still
//! reach the server and count as unread; this only changes what Matty
//! draws.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{App, Global};
use matty_api::models::Preference;

/// The preference category that holds the list.
pub const CATEGORY: &str = "matty_hidden_users";

/// Saves one person's place on the list: true hides, false deletes.
pub type Save = Rc<dyn Fn(Preference, bool, &mut App)>;

/// The people hidden, the posts shown anyway this session, and how the
/// signed-in window saves a change. Views observe this global to redraw.
#[derive(Clone, Default)]
pub struct HiddenUsers {
    people: Rc<HashSet<String>>,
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

/// Takes the list from the user's preferences.
pub fn load(preferences: &[Preference], cx: &mut App) {
    let people = from_preferences(preferences);
    let mut hidden = cx.try_global::<HiddenUsers>().cloned().unwrap_or_default();
    if *hidden.people != people {
        hidden.people = Rc::new(people);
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

/// Whether the post `post_id` by `author_id` folds away: its author is
/// hidden and the user hasn't shown it.
pub fn folds(author_id: &str, post_id: &str, cx: &App) -> bool {
    hidden(author_id, cx)
        && cx
            .try_global::<HiddenUsers>()
            .is_some_and(|hidden| !hidden.shown.contains(post_id))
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
    fn only_hidden_people_are_on_the_list() {
        let mut other = preference("bob");
        other.category = "matty_dnd_allow".into();
        assert_eq!(
            from_preferences(&[preference("ada"), other]),
            HashSet::from(["ada".to_string()])
        );
    }
}
