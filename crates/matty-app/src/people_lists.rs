//! People the user made a choice about, one list a choice. Mattermost has
//! no such lists, so each person is the user's own preference (the list's
//! category, the person's id as name, "true") and syncs to their other
//! Matty windows and devices. Desktop notifications are decided here, so
//! the lists work with any server; the server's mobile push doesn't know
//! them.

use std::collections::HashSet;
use std::marker::PhantomData;
use std::rc::Rc;

use gpui_kit::{App, Global};
use matty_api::models::Preference;

/// Saves the user's own preferences on the server (true) or deletes them
/// (false).
pub type Save = Rc<dyn Fn(Vec<Preference>, bool, &mut App)>;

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

/// Which list, and how a person leaves it.
pub trait Kind: 'static {
    const CATEGORY: &'static str;
    /// Taking someone off saves "false" rather than deleting the
    /// preference.
    const KEEPS_FALSE: bool = false;
}

/// People, and channels (#1767), who get through Do not disturb, as
/// Teams' priority access and Slack's "notify me anyway" offer: with Do
/// not disturb on, their direct messages and mentions (or what notifies
/// from the channel) still notify.
pub struct DndAllow;

impl Kind for DndAllow {
    const CATEGORY: &'static str = "matty_dnd_allow";
    const KEEPS_FALSE: bool = true;
}

/// VIPs (#1496), as Slack's VIP list: every message from these people
/// notifies, in any channel the user hasn't muted, whatever the channel's
/// or the account's "notify me about" says.
pub struct Vip;

impl Kind for Vip {
    const CATEGORY: &'static str = "matty_vip";
    const KEEPS_FALSE: bool = true;
}

/// "Notify me when they're online" (#1487), as Teams' "Notify when
/// available": the user asks once from someone's profile, and when that
/// person next comes online Matty says so, then forgets the ask.
/// Mattermost has nothing like it, so each ask is the user's own
/// preference (category [`Kind::CATEGORY`], the person's id as name, "true"),
/// which syncs to their other Matty windows and devices and is deleted
/// once it has fired.
pub struct Online;

impl Kind for Online {
    const CATEGORY: &'static str = "matty_notify_online";
}

pub type DndAllowed = PeopleList<DndAllow>;
pub type Vips = PeopleList<Vip>;
pub type OnlineWatch = PeopleList<Online>;

/// One list, and how the signed-in window saves a change to it.
pub struct PeopleList<K> {
    people: Rc<HashSet<String>>,
    save: Option<Save>,
    kind: PhantomData<K>,
}

impl<K: Kind> Global for PeopleList<K> {}

impl<K> Default for PeopleList<K> {
    fn default() -> Self {
        Self {
            people: Rc::default(),
            save: None,
            kind: PhantomData,
        }
    }
}

impl<K: Kind> PeopleList<K> {
    /// Starts an empty list whose changes go through `save`.
    pub fn install(save: Save, cx: &mut App) {
        cx.set_global(Self {
            save: Some(save),
            ..Self::default()
        });
    }

    fn replace(people: HashSet<String>, cx: &mut App) {
        let save = cx.try_global::<Self>().and_then(|list| list.save.clone());
        cx.set_global(Self {
            people: Rc::new(people),
            save,
            kind: PhantomData,
        });
    }

    /// Takes the list from the user's preferences. Returns whether that
    /// changed it.
    pub fn load(preferences: &[Preference], cx: &mut App) -> bool {
        let people = names_in(preferences, K::CATEGORY);
        let changed = cx
            .try_global::<Self>()
            .map_or(!people.is_empty(), |list| *list.people != people);
        if changed {
            Self::replace(people, cx);
        }
        changed
    }

    /// Whether `user_id` is on the list.
    pub fn has(user_id: &str, cx: &App) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|list| list.people.contains(user_id))
    }

    /// Everyone on the list, by user id.
    pub fn people(cx: &App) -> Vec<String> {
        cx.try_global::<Self>()
            .map(|list| list.people.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Whether the list can change here: a window is signed in.
    pub fn editable(cx: &App) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|list| list.save.is_some())
    }

    /// Puts `user_id` on the list or takes them off, at once here and then
    /// on the server.
    pub fn set(user_id: &str, on: bool, cx: &mut App) {
        let Some(list) = cx.try_global::<Self>() else {
            return;
        };
        let mut people = (*list.people).clone();
        let changed = if on {
            people.insert(user_id.to_string())
        } else {
            people.remove(user_id)
        };
        if !changed {
            return;
        }
        let save = list.save.clone();
        Self::replace(people, cx);
        if let Some(save) = save {
            let value = on || !K::KEEPS_FALSE;
            let keep = on || K::KEEPS_FALSE;
            save(vec![preference(K::CATEGORY, user_id, value)], keep, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people_set_to_true_in_the_category_are_on_the_list() {
        let preferences = [
            preference(Vip::CATEGORY, "ada", true),
            preference(Vip::CATEGORY, "bob", false),
            preference(DndAllow::CATEGORY, "cy", true),
        ];
        assert_eq!(
            names_in(&preferences, Vip::CATEGORY),
            HashSet::from(["ada".to_string()])
        );
    }
}
