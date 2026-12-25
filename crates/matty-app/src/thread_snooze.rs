//! Snoozed threads (#1640): a followed thread can leave the Threads list
//! until a chosen time, then come back. Mattermost has no snooze, so each
//! one is the user's own preference (category [`CATEGORY`], the root's id
//! as name, the time it ends in milliseconds as value), which syncs to
//! their other Matty windows and devices.
//!
//! Pinned threads (#1646) keep to the top of the list the same way, in
//! [`PIN_CATEGORY`] with the time they were pinned as value.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{App, Global};
use matty_api::models::Preference;

use crate::people_lists::{Save, preference};

/// The preference category that holds the snoozes.
pub const CATEGORY: &str = "matty_thread_snooze";
/// The preference category that holds the pins (#1646).
pub const PIN_CATEGORY: &str = "matty_thread_pin";
/// The preference category that holds snoozed mentions (#1825), the post's
/// id as name.
pub const MENTION_CATEGORY: &str = "matty_mention_snooze";

/// When each snoozed thread comes back, and how the signed-in window saves
/// a change.
#[derive(Clone, Default)]
pub struct ThreadSnooze {
    until: Rc<HashMap<String, i64>>,
    /// When each pinned thread was pinned (#1646).
    pins: Rc<HashMap<String, i64>>,
    /// When each snoozed mention comes back (#1825).
    mentions: Rc<HashMap<String, i64>>,
    save: Option<Save>,
}

impl Global for ThreadSnooze {}

impl ThreadSnooze {
    pub fn new(save: Save) -> Self {
        Self {
            save: Some(save),
            ..Self::default()
        }
    }
}

fn times_in(preferences: &[Preference], category: &str) -> HashMap<String, i64> {
    preferences
        .iter()
        .filter(|p| p.category == category)
        .filter_map(|p| Some((p.name.clone(), p.value.parse().ok()?)))
        .collect()
}

/// Takes the snoozes from the user's preferences.
pub fn load(preferences: &[Preference], cx: &mut App) {
    let until = times_in(preferences, CATEGORY);
    let pins = times_in(preferences, PIN_CATEGORY);
    let mentions = times_in(preferences, MENTION_CATEGORY);
    let mut snoozes = cx.try_global::<ThreadSnooze>().cloned().unwrap_or_default();
    if *snoozes.until != until || *snoozes.pins != pins || *snoozes.mentions != mentions {
        snoozes.until = Rc::new(until);
        snoozes.pins = Rc::new(pins);
        snoozes.mentions = Rc::new(mentions);
        cx.set_global(snoozes);
    }
}

/// Forgets the account's snoozes on sign-out, keeping how to save the
/// next account's.
pub fn clear(cx: &mut App) {
    if let Some(mut snoozes) = cx.try_global::<ThreadSnooze>().cloned() {
        snoozes.until = Rc::default();
        snoozes.pins = Rc::default();
        snoozes.mentions = Rc::default();
        cx.set_global(snoozes);
    }
}

/// Whether snoozing works here: a window is signed in.
pub fn editable(cx: &App) -> bool {
    cx.try_global::<ThreadSnooze>()
        .is_some_and(|snoozes| snoozes.save.is_some())
}

fn away(times: &HashMap<String, i64>, id: &str, now_ms: i64) -> Option<i64> {
    times.get(id).copied().filter(|until| *until > now_ms)
}

fn soonest(times: &HashMap<String, i64>, now_ms: i64) -> Option<i64> {
    let ahead = times.values().copied().filter(|until| *until > now_ms);
    ahead.min()
}

/// When the thread under `root` comes back, while it is still away at
/// `now_ms`.
pub fn until(root: &str, now_ms: i64, cx: &App) -> Option<i64> {
    away(&cx.try_global::<ThreadSnooze>()?.until, root, now_ms)
}

/// The soonest time a snoozed thread comes back after `now_ms`, so the
/// list can show it then.
pub fn next_wake(now_ms: i64, cx: &App) -> Option<i64> {
    soonest(&cx.try_global::<ThreadSnooze>()?.until, now_ms)
}

/// Which times a change is to.
type Times = fn(&mut ThreadSnooze) -> &mut Rc<HashMap<String, i64>>;

/// Sets the time kept for `name`, or drops it with `None`, at once here
/// and then on the server.
fn change(times: Times, category: &str, name: &str, at: Option<i64>, cx: &mut App) {
    let Some(mut snoozes) = cx.try_global::<ThreadSnooze>().cloned() else {
        return;
    };
    let kept = Rc::make_mut(times(&mut snoozes));
    let changed = match at {
        Some(at) => {
            kept.insert(name.to_string(), at);
            preference(category, name, at)
        }
        None => match kept.remove(name) {
            Some(at) => preference(category, name, at),
            None => return,
        },
    };
    let save = snoozes.save.clone();
    cx.set_global(snoozes);
    if let Some(save) = save {
        save(vec![changed], at.is_some(), cx);
    }
}

/// Snoozes the thread under `root` until `until_ms`, or wakes it with
/// `None`.
pub fn set(root: &str, until_ms: Option<i64>, cx: &mut App) {
    change(|all| &mut all.until, CATEGORY, root, until_ms, cx);
}

/// When the thread under `root` was pinned to the top (#1646), if it is.
pub fn pinned_at(root: &str, cx: &App) -> Option<i64> {
    cx.try_global::<ThreadSnooze>()
        .and_then(|snoozes| snoozes.pins.get(root).copied())
}

/// Pins the thread under `root` to the top at `now_ms`, or unpins it.
pub fn set_pin(root: &str, pin: Option<i64>, cx: &mut App) {
    change(|all| &mut all.pins, PIN_CATEGORY, root, pin, cx);
}

/// When the mention `post_id` comes back, while it is still away at
/// `now_ms` (#1825).
pub fn mention_until(post_id: &str, now_ms: i64, cx: &App) -> Option<i64> {
    away(&cx.try_global::<ThreadSnooze>()?.mentions, post_id, now_ms)
}

/// The soonest time a snoozed mention comes back after `now_ms`.
pub fn next_mention_wake(now_ms: i64, cx: &App) -> Option<i64> {
    soonest(&cx.try_global::<ThreadSnooze>()?.mentions, now_ms)
}

/// Snoozes the mention `post_id` until `until_ms`, or brings it back
/// with `None`.
pub fn set_mention(post_id: &str, until_ms: Option<i64>, cx: &mut App) {
    change(
        |all| &mut all.mentions,
        MENTION_CATEGORY,
        post_id,
        until_ms,
        cx,
    );
}

fn ended_in(times: &HashMap<String, i64>, now_ms: i64) -> Vec<String> {
    times
        .iter()
        .filter(|(_, until)| **until <= now_ms)
        .map(|(id, _)| id.clone())
        .collect()
}

/// Mention snoozes that ended, which nothing needs any more.
pub fn ended_mentions(now_ms: i64, cx: &App) -> Vec<String> {
    cx.try_global::<ThreadSnooze>()
        .map(|snoozes| ended_in(&snoozes.mentions, now_ms))
        .unwrap_or_default()
}

/// How many threads are away at `now_ms` (#1662).
pub fn snoozed(now_ms: i64, cx: &App) -> usize {
    cx.try_global::<ThreadSnooze>().map_or(0, |snoozes| {
        snoozes
            .until
            .values()
            .filter(|until| **until > now_ms)
            .count()
    })
}

/// Snoozes that ended, which nothing needs any more.
pub fn ended(now_ms: i64, cx: &App) -> Vec<String> {
    cx.try_global::<ThreadSnooze>()
        .map(|snoozes| ended_in(&snoozes.until, now_ms))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn a_snooze_hides_a_thread_until_its_time(cx: &mut gpui_kit::TestAppContext) {
        let saved = Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let saved = saved.clone();
            cx.set_global(ThreadSnooze::new(Rc::new(move |preferences, saving, _| {
                saved.borrow_mut().push((preferences, saving));
            })));
            set("root", Some(2_000), cx);
            assert_eq!(until("root", 1_000, cx), Some(2_000));
            assert_eq!(until("root", 2_000, cx), None);
            assert_eq!(next_wake(1_000, cx), Some(2_000));
            assert_eq!(ended(2_500, cx), vec!["root".to_string()]);
            set("root", None, cx);
            assert_eq!(until("root", 1_000, cx), None);
            // Waking a thread that isn't snoozed saves nothing.
            set("other", None, cx);
            set_mention("post", Some(3_000), cx);
            assert_eq!(mention_until("post", 1_000, cx), Some(3_000));
            assert_eq!(mention_until("post", 3_000, cx), None);
            assert_eq!(next_mention_wake(1_000, cx), Some(3_000));
            assert_eq!(
                next_wake(1_000, cx),
                None,
                "threads and mentions keep apart"
            );
        });
        let saved = saved.borrow();
        assert_eq!(saved.len(), 3);
        assert_eq!(saved[0].0[0].value, "2000");
        assert!(saved[0].1);
        assert!(!saved[1].1);
        assert_eq!(
            saved[2].0,
            [preference("matty_mention_snooze", "post", 3_000)]
        );
    }

    #[test]
    fn snoozes_load_from_preferences() {
        let mut other = preference(CATEGORY, "x", 5);
        other.category = "matty_saved_done".into();
        let mut broken = preference(CATEGORY, "y", 5);
        broken.value = "soon".into();
        let loaded = times_in(&[preference(CATEGORY, "root", 42), other, broken], CATEGORY);
        assert_eq!(loaded, HashMap::from([("root".to_string(), 42)]));
    }
}
