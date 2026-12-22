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
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, Global, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use matty_api::models::Preference;

use crate::menu_commands::act_in;
use crate::style::{self, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    dialog::{DialogHandle, dialog_description, dialog_title},
    input::{Input, InputState, Textarea, TextareaState},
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
    /// The name the user gave it (#1721), shown in the menu instead of
    /// the first line.
    pub name: Option<SharedString>,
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
fn decode(value: &str) -> (Option<SharedString>, SharedString) {
    match value
        .starts_with('{')
        .then(|| serde_json::from_str::<Stored>(value).ok())
        .flatten()
    {
        Some(stored) => {
            let name = stored.name.trim().to_string();
            ((!name.is_empty()).then(|| name.into()), stored.text.into())
        }
        None => (None, value.to_string().into()),
    }
}

/// Why a reply named `name` with `text` cannot be kept in `slot` (a new
/// one when `None`), or `None` when it can.
pub fn problem(
    slot: Option<i64>,
    name: &str,
    text: &str,
    replies: &[Reply],
) -> Option<SharedString> {
    let text = text.trim();
    if text.is_empty() {
        return Some(t!("saved-replies-empty"));
    }
    if encode(name, text).chars().count() > MAX_CHARS {
        return Some(t!("saved-replies-too-long", max = MAX_CHARS));
    }
    replies
        .iter()
        .any(|reply| Some(reply.slot) != slot && reply.text.trim() == text)
        .then(|| t!("saved-replies-already"))
}

impl Reply {
    /// The reply's name, or its first line with words in it, without
    /// Markdown's marks; either cut to fit a menu.
    pub fn title(&self) -> SharedString {
        if let Some(name) = &self.name {
            let mut title: String = name.chars().take(48).collect();
            if name.chars().count() > 48 {
                title = title.trim_end().to_string();
                title.push('…');
            }
            return title.into();
        }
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
            let (name, text) = decode(&p.value);
            Some(Reply {
                slot: p.name.parse().ok()?,
                text,
                name,
            })
        })
        .collect();
    replies.sort_by_key(|reply| reply.slot);
    replies
}

/// The preference that writes `value` (see [`encode`]) to `slot`.
pub fn preference(slot: i64, value: &str) -> Preference {
    Preference {
        user_id: String::new(),
        category: CATEGORY.to_string(),
        name: slot.to_string(),
        value: value.to_string(),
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
        name: None,
    });
    replies.sort_by_key(|reply| reply.slot);
    write(&mut list, replies, preference(slot, text), false, cx);
}

/// The replies as text to post for a teammate (#1760): each one's name,
/// or its title, on a line, then its text in a code block whose fence is
/// longer than any backtick run inside it.
pub fn share_text(replies: &[Reply]) -> String {
    replies
        .iter()
        .map(|reply| {
            let fence = matty_markdown::code_fence(&reply.text);
            let name = reply.name.clone().unwrap_or_else(|| reply.title());
            format!("{name}\n{fence}\n{}\n{fence}", reply.text.trim_end())
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The replies in text from [`share_text`] (or any message with code
/// blocks): each block's text, named by the line just above it.
pub fn shared_replies(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut name = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        let ticks = trimmed.chars().take_while(|c| *c == '`').count();
        if ticks < 3 {
            if !trimmed.is_empty() {
                name = trimmed.to_string();
            }
            continue;
        }
        let mut body = Vec::new();
        for line in lines.by_ref() {
            let inner = line.trim();
            if inner.len() >= ticks && inner.chars().all(|c| c == '`') {
                break;
            }
            body.push(line);
        }
        let body = body.join("\n");
        if !body.trim().is_empty() {
            found.push((std::mem::take(&mut name), body.trim().to_string()));
        }
        name.clear();
    }
    found
}

/// Which of `shared` can be added to `replies`: not saved already, not
/// twice, and within the limit.
pub fn new_shared(shared: Vec<(String, String)>, replies: &[Reply]) -> Vec<(String, String)> {
    let mut seen: Vec<String> = replies.iter().map(|r| r.text.trim().to_string()).collect();
    shared
        .into_iter()
        .filter(|(name, text)| {
            let fresh = !seen.contains(text) && encode(name, text).chars().count() <= MAX_CHARS;
            seen.push(text.clone());
            fresh
        })
        .collect()
}

/// Adds each of `shared` (see [`new_shared`]) as a reply with its name.
pub fn add_shared(shared: Vec<(String, String)>, cx: &mut App) {
    if !editable(cx) {
        return;
    }
    for (name, text) in shared {
        let Some(mut list) = cx.try_global::<SavedReplies>().cloned() else {
            return;
        };
        let mut replies = (*list.replies).clone();
        if replies.iter().any(|reply| reply.text.trim() == text) {
            continue;
        }
        let slot = new_slot(&replies, crate::clock::now().timestamp().as_millisecond());
        // An unnamed reply travels under its title; it stays unnamed.
        let title = Reply {
            slot,
            text: text.clone().into(),
            name: None,
        }
        .title();
        let name = name.trim();
        let name = if name == title.as_ref() { "" } else { name };
        replies.push(Reply {
            slot,
            text: text.clone().into(),
            name: (!name.is_empty()).then(|| name.to_string().into()),
        });
        replies.sort_by_key(|reply| reply.slot);
        write(
            &mut list,
            replies,
            preference(slot, &encode(name, &text)),
            false,
            cx,
        );
    }
}

/// Changes the reply in `slot` to `name` and `text`, keeping its slot so
/// its pins stay (#1721). Does nothing when [`problem`] has a reason.
pub fn change(slot: i64, name: &str, text: &str, cx: &mut App) {
    let Some(mut list) = cx.try_global::<SavedReplies>().cloned() else {
        return;
    };
    if problem(Some(slot), name, text, &list.replies).is_some() {
        return;
    }
    let text = text.trim();
    let name = name.trim();
    let mut replies = (*list.replies).clone();
    let Some(reply) = replies.iter_mut().find(|reply| reply.slot == slot) else {
        return;
    };
    let named = (!name.is_empty()).then(|| SharedString::from(name.to_string()));
    if reply.text.as_ref() == text && reply.name == named {
        return;
    }
    reply.text = text.to_string().into();
    reply.name = named;
    write(
        &mut list,
        replies,
        preference(slot, &encode(name, text)),
        false,
        cx,
    );
}

/// Deletes the reply in `slot`, with an Undo toast that puts it back
/// with its pins (#2145).
pub fn remove(slot: i64, cx: &mut App) {
    let Some(gone) = replies(cx).iter().find(|reply| reply.slot == slot).cloned() else {
        return;
    };
    let pinned_in: Vec<String> = crate::settings::SettingsStore::try_global(cx)
        .map(|store| {
            store
                .read(cx)
                .get()
                .reply_pins
                .iter()
                .filter(|(_, pins)| pins.contains(&slot))
                .map(|(channel, _)| channel.clone())
                .collect()
        })
        .unwrap_or_default();
    drop_reply(slot, cx);
    crate::main_window::offer_undo(
        "saved-replies.deleted",
        t!("saved-replies-deleted", name = gone.title().to_string()),
        move |cx| restore(gone.clone(), &pinned_in, cx),
        cx,
    );
}

/// Puts a deleted reply back in its slot and on the channels it was
/// pinned to.
fn restore(reply: Reply, pinned_in: &[String], cx: &mut App) {
    let Some(mut list) = cx.try_global::<SavedReplies>().cloned() else {
        return;
    };
    if list.replies.iter().any(|kept| kept.slot == reply.slot) {
        return;
    }
    let slot = reply.slot;
    let value = encode(reply.name.as_deref().unwrap_or(""), &reply.text);
    let mut replies = (*list.replies).clone();
    replies.push(reply);
    replies.sort_by_key(|reply| reply.slot);
    write(&mut list, replies, preference(slot, &value), false, cx);
    for channel in pinned_in {
        pin(channel, slot, true, cx);
    }
}

fn drop_reply(slot: i64, cx: &mut App) {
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

/// The saved replies as the command palette lists them while a
/// channel is open (#2033), to find one by typing its name: pinned to
/// `channel` first, each as its slot, title and text.
pub fn palette(channel: &str, cx: &App) -> Vec<(i64, SharedString, String)> {
    let replies = replies(cx);
    if !editable(cx) {
        return Vec::new();
    }
    palette_order(&replies, &pinned(channel, &replies, cx))
}

fn palette_order(replies: &[Reply], pins: &[i64]) -> Vec<(i64, SharedString, String)> {
    let (first, rest) = ordered(replies, pins);
    first
        .into_iter()
        .chain(rest)
        .map(|reply| (reply.slot, reply.title(), reply.text.to_string()))
        .collect()
}

/// `text` filled in for `place` as of today (#1708).
pub fn filled(text: &str, place: &Place, cx: &App) -> String {
    fill(text, place, &today_text(cx))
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
                        .size(scaled(theme, metrics::ICON_SMALL))
                        .text_color(theme.colors.muted_foreground),
                )
                .opens_menu()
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
/// channel; editing one, which `edit` opens in [`ReplyEditor`]; and
/// deleting one.
pub fn menu_items(
    draft: &str,
    place: &Place,
    insert: impl Fn(SharedString, &mut Window, &mut App) + Clone + 'static,
    edit: impl Fn(i64, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> Vec<MenuItem> {
    let replies = replies(cx);
    let channel = place.channel.as_str();
    let pins = pinned(channel, &replies, cx);
    let (first, rest) = ordered(&replies, &pins);
    // The palette lists each reply itself ([`palette`]) and finds the rest
    // of the menu here, under its name.
    let menu = t!("saved-replies");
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
    let mut save = if can_save(&draft, cx) {
        act_in(
            &menu,
            "saved-replies.save",
            t!("saved-replies-save"),
            move |_, _, cx| add(&draft, cx),
        )
    } else {
        MenuItem::new("saved-replies.save", t!("saved-replies-save")).disabled(true)
    }
    .icon(LucideIcon::Plus);
    // The placeholders are only worth a mention while saving is possible.
    save = save.description(why_not.unwrap_or_else(|| t!("saved-replies-placeholders")));
    items.push(save);
    // The user's own links for this channel (#1728), as titled links.
    let links = if channel.is_empty() {
        Vec::new()
    } else {
        crate::user_notes::my_links(channel, cx)
    };
    if !links.is_empty() {
        items.push(
            MenuItem::submenu(
                "saved-replies.my-links",
                t!("saved-replies-my-links"),
                links
                    .into_iter()
                    .enumerate()
                    .map(|(at, (label, url))| {
                        let insert = insert.clone();
                        let link = crate::channel::titled_link(&label, &url);
                        act_in(
                            &t!("saved-replies-my-links"),
                            format!("saved-replies.my-link.{at}"),
                            label,
                            move |_, window, cx| insert(link.clone().into(), window, cx),
                        )
                        .description(url)
                    })
                    .collect::<Vec<_>>(),
            )
            .icon(LucideIcon::Link),
        );
    }
    // The user's own meeting room (#1739), from Settings.
    let meeting = crate::settings::SettingsStore::try_global(cx)
        .map(|store| store.read(cx).get().meeting_link.clone())
        .filter(|link| crate::settings::is_web_link(link));
    if let Some(url) = meeting {
        let insert = insert.clone();
        let link = crate::channel::titled_link(&t!("saved-replies-meeting-title"), &url);
        items.push(
            act_in(
                &menu,
                "saved-replies.meeting",
                t!("saved-replies-meeting"),
                move |_, window, cx| insert(link.clone().into(), window, cx),
            )
            .icon(LucideIcon::Video)
            .description(url),
        );
    }
    // Sharing with a teammate (#1760): copy all as text to post, or add
    // the ones in text someone posted and the user copied.
    let shared = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .map(|text| new_shared(shared_replies(&text), &replies))
        .unwrap_or_default();
    if !shared.is_empty() && editable(cx) {
        let count = shared.len();
        items.push(
            act_in(
                &menu,
                "saved-replies.paste",
                t!("saved-replies-paste", count = count),
                move |_, _, cx| add_shared(shared.clone(), cx),
            )
            .icon(LucideIcon::ClipboardPaste)
            .description(t!("saved-replies-paste-hint")),
        );
    }
    if !replies.is_empty() {
        let text = share_text(&replies);
        items.push(
            act_in(
                &menu,
                "saved-replies.copy",
                t!("saved-replies-copy"),
                move |_, _, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.clone()))
                },
            )
            .icon(LucideIcon::Copy)
            .description(t!("saved-replies-copy-hint")),
        );
    }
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
                        act_in(
                            &t!("saved-replies-pin"),
                            format!("saved-replies.pin.{slot}"),
                            reply.title(),
                            move |_, _, cx| pin(&channel, slot, !on, cx),
                        )
                        .checked(on)
                    })
                    .collect::<Vec<_>>(),
            )
            .icon(LucideIcon::Pin),
        );
    }
    if !replies.is_empty() {
        items.push(
            MenuItem::submenu(
                "saved-replies.edit",
                t!("saved-replies-edit"),
                replies
                    .iter()
                    .map(|reply| {
                        let (slot, edit) = (reply.slot, edit.clone());
                        act_in(
                            &t!("saved-replies-edit"),
                            format!("saved-replies.edit.{slot}"),
                            reply.title(),
                            move |_, window, cx| edit(slot, window, cx),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
            .icon(LucideIcon::Pencil),
        );
        items.push(
            MenuItem::submenu(
                "saved-replies.delete",
                t!("saved-replies-delete"),
                replies
                    .iter()
                    .map(|reply| {
                        let slot = reply.slot;
                        act_in(
                            &t!("saved-replies-delete"),
                            format!("saved-replies.delete.{slot}"),
                            reply.title(),
                            move |_, _, cx| remove(slot, cx),
                        )
                        .destructive()
                    })
                    .collect::<Vec<_>>(),
            )
            .icon(LucideIcon::Trash2),
        );
    }
    items
}

/// "Reply with saved reply" for a message's menu (#1727): the replies,
/// pinned to `place`'s channel first, each filled in for `place` and
/// handed to `pick`. `None` without replies.
pub fn reply_with_menu(
    place: &Place,
    pick: impl Fn(SharedString, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> Option<MenuItem> {
    let replies = replies(cx);
    if replies.is_empty() || !editable(cx) {
        return None;
    }
    let pins = pinned(&place.channel, &replies, cx);
    let (first, rest) = ordered(&replies, &pins);
    let menu = t!("saved-replies-reply-with");
    let items: Vec<MenuItem> = first
        .iter()
        .chain(&rest)
        .map(|reply| {
            let (pick, text, place) = (pick.clone(), reply.text.clone(), place.clone());
            act_in(
                &menu,
                format!("saved-replies.reply-with.{}", reply.slot),
                reply.title(),
                move |_, window, cx| {
                    let text = fill(&text, &place, &today_text(cx));
                    pick(text.into(), window, cx)
                },
            )
        })
        .collect();
    Some(
        MenuItem::submenu("saved-replies.reply-with", menu, items)
            .icon(LucideIcon::MessageSquareText),
    )
}

/// The dialog that names and changes a saved reply (#1721); its host
/// wraps it in `dialog`, as with the file rename dialog.
pub struct ReplyEditor {
    name: Entity<InputState>,
    text: Entity<TextareaState>,
    handle: DialogHandle,
    slot: Option<i64>,
    focus_text: bool,
}

impl ReplyEditor {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("saved-replies-name-hint")));
        let text = cx.new(|cx| TextareaState::new(window, cx).rows(6));
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        cx.observe(&text, |_, _, cx| cx.notify()).detach();
        Self {
            name,
            text,
            handle: DialogHandle::new(false),
            slot: None,
            focus_text: false,
        }
    }

    /// The dialog's open state, for the host's `dialog` wrapper.
    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// Opens the dialog on the reply in `slot`.
    pub fn open(&mut self, slot: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(reply) = replies(cx).iter().find(|reply| reply.slot == slot).cloned() else {
            return;
        };
        let name = reply.name.clone().unwrap_or_default();
        self.name
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.text.update(cx, |input, cx| {
            input.set_value(reply.text.clone(), window, cx)
        });
        self.slot = Some(slot);
        self.handle.open(window, cx);
        self.focus_text = true;
        cx.notify();
    }

    fn typed(&self, cx: &App) -> (String, String) {
        (
            self.name.read(cx).value().to_string(),
            self.text.read(cx).value().to_string(),
        )
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slot) = self.slot else {
            return;
        };
        let (name, text) = self.typed(cx);
        if problem(Some(slot), &name, &text, &replies(cx)).is_some() {
            return;
        }
        self.handle.close(window, cx);
        change(slot, &name, &text, cx);
    }
}

impl Render for ReplyEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if self.focus_text {
            self.focus_text = false;
            let focus = self.text.read(cx).focus_handle(cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let (name, text) = self.typed(cx);
        let problem = problem(self.slot, &name, &text, &replies(cx));
        div()
            .flex()
            .flex_col()
            .gap(theme.space(2.))
            .child(
                dialog_title("saved-replies.editor.title", cx)
                    .child(t!("saved-replies-edit-title")),
            )
            .child(
                dialog_description("saved-replies.editor.description", cx)
                    .child(t!("saved-replies-placeholders")),
            )
            .child(Input::new(&self.name).aria_label(t!("saved-replies-name")))
            .child(Textarea::new(&self.text).aria_label(t!("saved-replies-text")))
            .when_some(problem.clone(), |this, problem| {
                this.child(
                    div()
                        .type_style(style::META, &theme)
                        .text_color(theme.colors.destructive)
                        .child(problem),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        Button::new("saved-replies.editor.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("saved-replies-edit-cancel"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.handle.close(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("saved-replies.editor.save")
                            .label(t!("saved-replies-edit-save"))
                            .disabled(problem.is_some())
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(slot: i64, text: &str) -> Reply {
        Reply {
            slot,
            text: text.to_string().into(),
            name: None,
        }
    }

    #[test]
    fn shared_replies_come_back_with_their_names() {
        let mut named = reply(2, "Use ```cargo``` here\nthanks");
        named.name = Some("Cargo tip".into());
        let replies = vec![reply(1, "Thanks, on it!"), named];
        let text = share_text(&replies);
        assert!(text.contains("````\nUse ```cargo```"));
        let back = shared_replies(&format!("Here are mine:\n\n{text}"));
        assert_eq!(
            back,
            vec![
                ("Thanks, on it!".to_string(), "Thanks, on it!".to_string()),
                (
                    "Cargo tip".to_string(),
                    "Use ```cargo``` here\nthanks".to_string()
                ),
            ]
        );
        // Ones already saved, twice over or too long are left out.
        let long = "x".repeat(MAX_CHARS + 1);
        let fresh = new_shared(
            vec![
                (String::new(), "Thanks, on it!".to_string()),
                (String::new(), "New".to_string()),
                (String::new(), "New".to_string()),
                (String::new(), long),
            ],
            &replies,
        );
        assert_eq!(fresh, vec![(String::new(), "New".to_string())]);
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
    fn the_palette_lists_pinned_replies_first_by_title() {
        let replies = vec![reply(1, "**Thanks**, on it"), reply(2, "Standup notes")];
        let listed = palette_order(&replies, &[2]);
        assert_eq!(
            listed,
            vec![
                (2, "Standup notes".into(), "Standup notes".to_owned()),
                (1, "Thanks, on it".into(), "**Thanks**, on it".to_owned()),
            ]
        );
    }

    #[test]
    fn a_named_reply_keeps_its_name_and_a_plain_one_stays_plain() {
        assert_eq!(encode("  ", "Hi"), "Hi");
        let value = encode(" Standup ", "Yesterday:\nToday:");
        let replies = from_preferences(&[preference(4, &value), preference(5, "{not json")]);
        assert_eq!(replies[0].name.as_deref(), Some("Standup"));
        assert_eq!(replies[0].text, "Yesterday:\nToday:");
        assert_eq!(replies[0].title(), "Standup");
        assert_eq!(replies[1].name, None);
        assert_eq!(replies[1].text, "{not json");
    }

    #[test]
    fn an_edit_may_keep_its_own_text_but_not_take_another_reply_s() {
        let replies = vec![reply(1, "a"), reply(2, "b")];
        assert_eq!(problem(Some(1), "", "a", &replies), None);
        assert!(problem(Some(1), "", "b", &replies).is_some());
        assert!(problem(Some(1), "", "  ", &replies).is_some());
        assert!(problem(Some(1), "", &"x".repeat(MAX_CHARS + 1), &replies).is_some());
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

    /// Delete has no confirm, so its Undo brings the reply back in its
    /// slot and on the channels it was pinned to (#2145).
    #[gpui_kit::test]
    fn a_deleted_reply_comes_back_with_its_pins(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::settings::SettingsStore::init(None, cx);
            cx.set_global(SavedReplies {
                replies: Rc::new(vec![reply(1, "One"), reply(2, "Two")]),
                save: None,
            });
            pin("town", 2, true, cx);
            let gone = replies(cx)[1].clone();
            drop_reply(2, cx);
            assert_eq!(replies(cx).len(), 1);
            assert!(
                crate::settings::SettingsStore::global(cx)
                    .read(cx)
                    .get()
                    .reply_pins("town")
                    .is_empty()
            );
            restore(gone, &["town".to_string()], cx);
            let back: Vec<i64> = replies(cx).iter().map(|reply| reply.slot).collect();
            assert_eq!(back, [1, 2]);
            assert_eq!(
                crate::settings::SettingsStore::global(cx)
                    .read(cx)
                    .get()
                    .reply_pins("town"),
                [2]
            );
        });
    }
}
