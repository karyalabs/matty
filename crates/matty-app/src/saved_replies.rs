//! Saved replies: text the user keeps to send again ("Thanks, on it!", a
//! standup template, a link they paste daily), as Gmail's templates and
//! GitHub's saved replies offer. The composer's saved replies button lists
//! them; picking one puts its text at the cursor. Mattermost has no such
//! list, so each reply is the user's own preference (category
//! [`CATEGORY`], the time it was saved in ms as name, the text as value)
//! and syncs to their other Matty windows and devices. Two devices saving
//! at once get different names, so neither overwrites the other; a
//! deleted reply's preference is deleted, so the server never collects
//! dead rows.

use std::rc::Rc;

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    AnyElement, App, Global, IntoElement as _, ParentElement as _, SharedString, Styled as _,
    Window,
};
use matty_api::models::Preference;

use crate::style::{self, metrics, scaled};
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    menu::MenuItem,
    theme::UiTheme,
};

/// The preference category that holds the replies.
pub const CATEGORY: &str = "matty_saved_replies";

/// The longest reply a preference holds (Mattermost's limit on a
/// preference's value, in characters).
pub const MAX_CHARS: usize = 2000;

/// Saves one reply's preference, or with `true` deletes it.
pub type Save = Rc<dyn Fn(Preference, bool, &mut App)>;

/// One saved reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// When it was saved (ms since the epoch), the preference's name.
    pub slot: i64,
    pub text: SharedString,
}

impl Reply {
    /// The reply's first line with words in it, without Markdown's
    /// marks, cut to fit a menu.
    pub fn title(&self) -> SharedString {
        let plain = |line: &str| -> String {
            line.trim_start_matches(['#', '>', ' '])
                .chars()
                .filter(|c| !matches!(c, '*' | '`' | '~'))
                .collect::<String>()
                .trim()
                .to_string()
        };
        let lines: Vec<String> = self
            .text
            .lines()
            .map(plain)
            .filter(|line| !line.is_empty())
            .collect();
        let first = lines
            .iter()
            .position(|line| line.chars().any(char::is_alphanumeric))
            .unwrap_or_default();
        let line = lines.get(first).map(String::as_str).unwrap_or_default();
        let mut title: String = line.chars().take(48).collect();
        if line.chars().count() > 48 || lines.len() > first + 1 {
            title = title.trim_end().to_string();
            title.push('…');
        }
        title.into()
    }
}

/// The replies, and how the signed-in window saves a change to them.
#[derive(Clone, Default)]
pub struct SavedReplies {
    replies: Rc<Vec<Reply>>,
    save: Option<Save>,
}

impl Global for SavedReplies {}

impl SavedReplies {
    /// No replies yet; changes go through `save`.
    pub fn new(save: Save) -> Self {
        Self {
            replies: Rc::default(),
            save: Some(save),
        }
    }
}

/// The replies among the user's preferences, oldest slot first.
pub fn from_preferences(preferences: &[Preference]) -> Vec<Reply> {
    let mut replies: Vec<Reply> = preferences
        .iter()
        .filter(|p| p.category == CATEGORY && !p.value.trim().is_empty())
        .filter_map(|p| {
            Some(Reply {
                slot: p.name.parse().ok()?,
                text: p.value.clone().into(),
            })
        })
        .collect();
    replies.sort_by_key(|reply| reply.slot);
    replies
}

/// The preference that writes `text` to `slot`.
pub fn preference(slot: i64, text: &str) -> Preference {
    Preference {
        user_id: String::new(),
        category: CATEGORY.to_string(),
        name: slot.to_string(),
        value: text.to_string(),
    }
}

/// A name for a reply saved at `now` (ms): the time, or just after the
/// newest reply when the clock says otherwise.
fn new_slot(replies: &[Reply], now: i64) -> i64 {
    let newest = replies.iter().map(|reply| reply.slot).max();
    newest.map_or(now, |newest| now.max(newest + 1))
}

/// Takes the replies from the user's preferences.
pub fn load(preferences: &[Preference], cx: &mut App) {
    let replies = from_preferences(preferences);
    let mut list = cx.try_global::<SavedReplies>().cloned().unwrap_or_default();
    if *list.replies != replies {
        list.replies = Rc::new(replies);
        cx.set_global(list);
    }
}

/// The saved replies, oldest first.
pub fn replies(cx: &App) -> Rc<Vec<Reply>> {
    cx.try_global::<SavedReplies>()
        .map(|list| list.replies.clone())
        .unwrap_or_default()
}

/// Whether replies can be saved here: a window is signed in.
pub fn editable(cx: &App) -> bool {
    cx.try_global::<SavedReplies>()
        .is_some_and(|list| list.save.is_some())
}

/// Whether `text` can be saved as a reply: something, within the limit,
/// and not saved already.
pub fn can_save(text: &str, cx: &App) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= MAX_CHARS
        && editable(cx)
        && replies(cx).iter().all(|reply| reply.text.trim() != text)
}

/// Saves `text` as a new reply, at once here and then on the server.
pub fn add(text: &str, cx: &mut App) {
    if !can_save(text, cx) {
        return;
    }
    let text = text.trim();
    let Some(mut list) = cx.try_global::<SavedReplies>().cloned() else {
        return;
    };
    let mut replies = (*list.replies).clone();
    let slot = new_slot(&replies, crate::clock::now().timestamp().as_millisecond());
    replies.push(Reply {
        slot,
        text: text.to_string().into(),
    });
    replies.sort_by_key(|reply| reply.slot);
    write(&mut list, replies, preference(slot, text), false, cx);
}

/// Deletes the reply in `slot`.
pub fn remove(slot: i64, cx: &mut App) {
    let Some(mut list) = cx.try_global::<SavedReplies>().cloned() else {
        return;
    };
    let replies: Vec<Reply> = list
        .replies
        .iter()
        .filter(|reply| reply.slot != slot)
        .cloned()
        .collect();
    write(&mut list, replies, preference(slot, ""), true, cx);
    if let Some(store) = crate::settings::SettingsStore::try_global(cx) {
        store.update(cx, |store, cx| {
            store.update(cx, |settings| settings.drop_reply_pins(slot))
        });
    }
}

/// The slots of the replies pinned to `channel` that still exist, in the
/// order pinned (#1681).
fn pinned(channel: &str, replies: &[Reply], cx: &App) -> Vec<i64> {
    crate::settings::SettingsStore::try_global(cx)
        .map(|store| {
            store
                .read(cx)
                .get()
                .reply_pins(channel)
                .iter()
                .copied()
                .filter(|slot| replies.iter().any(|reply| reply.slot == *slot))
                .collect()
        })
        .unwrap_or_default()
}

/// The replies for a channel's picker: those pinned to it first, in the
/// order pinned, then the rest in their own order (#1681).
pub fn ordered(replies: &[Reply], pins: &[i64]) -> (Vec<Reply>, Vec<Reply>) {
    let first = pins
        .iter()
        .filter_map(|slot| replies.iter().find(|reply| reply.slot == *slot))
        .cloned()
        .collect();
    let rest = replies
        .iter()
        .filter(|reply| !pins.contains(&reply.slot))
        .cloned()
        .collect();
    (first, rest)
}

fn pin(channel: &str, slot: i64, on: bool, cx: &mut App) {
    if let Some(store) = crate::settings::SettingsStore::try_global(cx) {
        let channel = channel.to_owned();
        store.update(cx, |store, cx| {
            store.update(cx, |settings| settings.pin_reply(&channel, slot, on))
        });
    }
}

fn write(
    list: &mut SavedReplies,
    replies: Vec<Reply>,
    change: Preference,
    delete: bool,
    cx: &mut App,
) {
    list.replies = Rc::new(replies);
    let save = list.save.clone();
    cx.set_global(list.clone());
    if let Some(save) = save {
        save(change, delete, cx);
    }
}

/// The composer's saved replies button; a click opens the menu from
/// [`menu_items`] at the pointer.
pub fn composer_button(
    id: &'static str,
    on_open: impl Fn(gpui_kit::Point<gpui_kit::Pixels>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Option<AnyElement> {
    if !editable(cx) {
        return None;
    }
    let theme = UiTheme::read(cx);
    Some(
        style::tipped(
            gpui_kit::ElementId::Name(format!("{id}.tip").into()),
            t!("saved-replies"),
            Button::new(id)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::IconSm)
                .aria_label(t!("saved-replies"))
                .child(
                    lucide(LucideIcon::MessageSquareText)
                        .size(scaled(theme, metrics::ICON))
                        .text_color(theme.colors.muted_foreground),
                )
                .on_click(move |event: &gpui_kit::ClickEvent, window, cx| {
                    on_open(event.position(), window, cx)
                }),
        )
        .into_any_element(),
    )
}

/// Where a reply goes, for its placeholders (#1708): the channel's id
/// and name, and the person it is written to, if there is one (the other
/// side of a direct message, or a thread's author).
#[derive(Clone, Debug, Default)]
pub struct Place {
    pub channel: String,
    pub channel_name: String,
    pub person: Option<String>,
}

/// `text` with `{name}`, `{channel}` and `{date}` filled in from `place`
/// and `date`. A placeholder with nothing to fill it, and any other
/// braces, stay as typed.
pub fn fill(text: &str, place: &Place, date: &str) -> String {
    let mut text = text.replace("{date}", date);
    if !place.channel_name.is_empty() {
        text = text.replace("{channel}", &place.channel_name);
    }
    if let Some(person) = place.person.as_deref().filter(|person| !person.is_empty()) {
        text = text.replace("{name}", person);
    }
    text
}

/// Today's date as the user's language writes it.
fn today_text(cx: &App) -> String {
    let now = crate::clock::now();
    let day = crate::ui::calendar::CalendarDate::new(
        now.year() as i32,
        now.month() as u8,
        now.day() as u8,
    )
    .unwrap_or_else(crate::ui::calendar::CalendarDate::today_utc);
    crate::ui::theme::locale::text(cx, day.long_text()).to_string()
}

/// The saved replies menu for a composer holding `draft` in `place`:
/// the replies pinned to the channel, then the rest, which `insert`
/// puts at the cursor; saving the draft as a reply; pinning one to the
/// channel; and deleting one.
pub fn menu_items(
    draft: &str,
    place: &Place,
    insert: impl Fn(SharedString, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> Vec<MenuItem> {
    let replies = replies(cx);
    let channel = place.channel.as_str();
    let pins = pinned(channel, &replies, cx);
    let (first, rest) = ordered(&replies, &pins);
    let mut items = Vec::new();
    let entry = |reply: &Reply| {
        let (insert, text, place) = (insert.clone(), reply.text.clone(), place.clone());
        MenuItem::new(
            gpui_kit::ElementId::Name(format!("saved-replies.{}", reply.slot).into()),
            reply.title(),
        )
        .on_click(move |_, window, cx| {
            let text = fill(&text, &place, &today_text(cx));
            insert(text.into(), window, cx)
        })
    };
    if !first.is_empty() {
        items.push(MenuItem::label(
            "saved-replies.pinned-heading",
            t!("saved-replies-pinned"),
        ));
        items.extend(first.iter().map(entry));
        if !rest.is_empty() {
            items.push(MenuItem::separator());
        }
    }
    if first.is_empty() || !rest.is_empty() {
        items.push(MenuItem::label(
            "saved-replies.heading",
            t!("saved-replies"),
        ));
    }
    if replies.is_empty() {
        items.push(MenuItem::new("saved-replies.none", t!("saved-replies-none")).disabled(true));
    }
    items.extend(rest.iter().map(entry));
    items.push(MenuItem::separator());
    let draft = draft.to_string();
    let trimmed = draft.trim();
    // Say why saving is off, unless there is nothing to save.
    let why_not = if trimmed.chars().count() > MAX_CHARS {
        Some(t!("saved-replies-too-long", max = MAX_CHARS))
    } else if !trimmed.is_empty() && replies.iter().any(|reply| reply.text.trim() == trimmed) {
        Some(t!("saved-replies-already"))
    } else {
        None
    };
    let mut save = MenuItem::new("saved-replies.save", t!("saved-replies-save"))
        .icon(LucideIcon::Plus)
        .disabled(!can_save(&draft, cx));
    // The placeholders are only worth a mention while saving is possible.
    save = save.description(why_not.unwrap_or_else(|| t!("saved-replies-placeholders")));
    items.push(save.on_click(move |_, _, cx| add(&draft, cx)));
    if !replies.is_empty() && !channel.is_empty() {
        items.push(
            MenuItem::submenu(
                "saved-replies.pin",
                t!("saved-replies-pin"),
                replies
                    .iter()
                    .map(|reply| {
                        let slot = reply.slot;
                        let on = pins.contains(&slot);
                        let channel = channel.to_owned();
                        MenuItem::new(
                            gpui_kit::ElementId::Name(format!("saved-replies.pin.{slot}").into()),
                            reply.title(),
                        )
                        .checked(on)
                        .on_click(move |_, _, cx| pin(&channel, slot, !on, cx))
                    })
                    .collect::<Vec<_>>(),
            )
            .icon(LucideIcon::Pin),
        );
    }
    if !replies.is_empty() {
        items.push(
            MenuItem::submenu(
                "saved-replies.delete",
                t!("saved-replies-delete"),
                replies
                    .iter()
                    .map(|reply| {
                        let slot = reply.slot;
                        MenuItem::new(
                            gpui_kit::ElementId::Name(
                                format!("saved-replies.delete.{slot}").into(),
                            ),
                            reply.title(),
                        )
                        .destructive()
                        .on_click(move |_, _, cx| remove(slot, cx))
                    })
                    .collect::<Vec<_>>(),
            )
            .icon(LucideIcon::Trash2),
        );
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(slot: i64, text: &str) -> Reply {
        Reply {
            slot,
            text: text.to_string().into(),
        }
    }

    #[test]
    fn placeholders_fill_only_what_is_known() {
        let dm = Place {
            channel: "c1".into(),
            channel_name: "Town Square".into(),
            person: Some("Grace Hopper".into()),
        };
        assert_eq!(
            fill(
                "Hi {name}, re {channel} on {date}: {\"a\": 1} {nme}",
                &dm,
                "Dec 10"
            ),
            "Hi Grace Hopper, re Town Square on Dec 10: {\"a\": 1} {nme}"
        );
        // No addressee: {name} stays for the user to fill.
        let channel = Place { person: None, ..dm };
        assert_eq!(fill("Hi {name}", &channel, "Dec 10"), "Hi {name}");
    }

    #[test]
    fn replies_come_in_slot_order_without_emptied_slots() {
        let preferences = [
            preference(2, "Later"),
            preference(0, "First"),
            preference(1, ""),
            preference(10, "Tenth"),
            Preference {
                category: "favorite_channel".into(),
                name: "3".into(),
                value: "true".into(),
                user_id: String::new(),
            },
        ];
        assert_eq!(
            from_preferences(&preferences),
            vec![reply(0, "First"), reply(2, "Later"), reply(10, "Tenth")]
        );
    }

    #[test]
    fn a_new_reply_is_named_for_when_it_was_saved_and_sorts_last() {
        assert_eq!(new_slot(&[], 500), 500);
        assert_eq!(new_slot(&[reply(100, "a")], 500), 500);
        assert_eq!(new_slot(&[reply(100, "a"), reply(900, "b")], 500), 901);
    }

    #[test]
    fn pinned_replies_come_first_in_the_order_pinned() {
        let replies = vec![reply(1, "a"), reply(2, "b"), reply(3, "c")];
        let (first, rest) = ordered(&replies, &[3, 1, 9]);
        assert_eq!(first.iter().map(|r| r.slot).collect::<Vec<_>>(), vec![3, 1]);
        assert_eq!(rest.iter().map(|r| r.slot).collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn a_title_is_the_first_line_cut_to_fit() {
        assert_eq!(reply(0, "Thanks, on it!").title(), "Thanks, on it!");
        assert_eq!(
            reply(0, "Standup\nYesterday: …\nToday: …").title(),
            "Standup…"
        );
        assert_eq!(
            reply(0, "## **Done** with `cargo`").title(),
            "Done with cargo"
        );
        let long = "word ".repeat(20);
        assert!(reply(0, &long).title().chars().count() <= 49);
    }
}
