//! Saved replies: text the user keeps to send again ("Thanks, on it!", a
//! standup template, a link they paste daily), as Gmail's templates and
//! GitHub's saved replies offer. The composer's saved replies button lists
//! them; picking one puts its text at the cursor. Mattermost has no such
//! list, so each reply is the user's own preference (category
//! [`CATEGORY`], a slot number as name, the text as value) and syncs to
//! their other Matty windows and devices. A deleted reply leaves its slot
//! empty for the next one, so the server never collects dead rows.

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

/// Writes one slot: its text, or empty to delete it.
pub type Save = Rc<dyn Fn(Preference, &mut App)>;

/// One saved reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// Its slot, the preference's name.
    pub slot: u32,
    pub text: SharedString,
}

impl Reply {
    /// The reply's first line without Markdown's marks, cut to fit a menu.
    pub fn title(&self) -> SharedString {
        let line: String = self
            .text
            .lines()
            .next()
            .unwrap_or_default()
            .trim_start_matches(['#', '>', ' '])
            .chars()
            .filter(|c| !matches!(c, '*' | '`' | '~'))
            .collect();
        let line = line.trim();
        let mut title: String = line.chars().take(48).collect();
        if line.chars().count() > 48 || self.text.trim().lines().nth(1).is_some() {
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
pub fn preference(slot: u32, text: &str) -> Preference {
    Preference {
        user_id: String::new(),
        category: CATEGORY.to_string(),
        name: slot.to_string(),
        value: text.to_string(),
    }
}

/// The lowest slot no reply holds.
fn free_slot(replies: &[Reply]) -> u32 {
    (0..)
        .find(|slot| replies.iter().all(|reply| reply.slot != *slot))
        .unwrap_or_default()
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
    let slot = free_slot(&replies);
    replies.push(Reply {
        slot,
        text: text.to_string().into(),
    });
    replies.sort_by_key(|reply| reply.slot);
    write(&mut list, replies, preference(slot, text), cx);
}

/// Deletes the reply in `slot`.
pub fn remove(slot: u32, cx: &mut App) {
    let Some(mut list) = cx.try_global::<SavedReplies>().cloned() else {
        return;
    };
    let replies: Vec<Reply> = list
        .replies
        .iter()
        .filter(|reply| reply.slot != slot)
        .cloned()
        .collect();
    write(&mut list, replies, preference(slot, ""), cx);
}

fn write(list: &mut SavedReplies, replies: Vec<Reply>, change: Preference, cx: &mut App) {
    list.replies = Rc::new(replies);
    let save = list.save.clone();
    cx.set_global(list.clone());
    if let Some(save) = save {
        save(change, cx);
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

/// The saved replies menu for a composer holding `draft`: each reply,
/// which `insert` puts at the cursor; saving the draft as a reply; and
/// deleting one.
pub fn menu_items(
    draft: &str,
    insert: impl Fn(SharedString, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> Vec<MenuItem> {
    let replies = replies(cx);
    let mut items = vec![MenuItem::label(
        "saved-replies.heading",
        t!("saved-replies"),
    )];
    if replies.is_empty() {
        items.push(MenuItem::new("saved-replies.none", t!("saved-replies-none")).disabled(true));
    }
    for reply in replies.iter() {
        let (insert, text) = (insert.clone(), reply.text.clone());
        items.push(
            MenuItem::new(
                gpui_kit::ElementId::Name(format!("saved-replies.{}", reply.slot).into()),
                reply.title(),
            )
            .on_click(move |_, window, cx| insert(text.clone(), window, cx)),
        );
    }
    items.push(MenuItem::separator());
    let draft = draft.to_string();
    items.push(
        MenuItem::new("saved-replies.save", t!("saved-replies-save"))
            .icon(LucideIcon::Plus)
            .disabled(!can_save(&draft, cx))
            .on_click(move |_, _, cx| add(&draft, cx)),
    );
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

    fn reply(slot: u32, text: &str) -> Reply {
        Reply {
            slot,
            text: text.to_string().into(),
        }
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
    fn a_new_reply_takes_the_lowest_free_slot() {
        assert_eq!(free_slot(&[]), 0);
        assert_eq!(free_slot(&[reply(0, "a"), reply(2, "b")]), 1);
        assert_eq!(free_slot(&[reply(0, "a"), reply(1, "b")]), 2);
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
