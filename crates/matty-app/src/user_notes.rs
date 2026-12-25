//! Private notes on people (#1494): a line the user keeps about someone,
//! as Discord's profile Note does, shown on that person's profile card and
//! seen by no one else. Mattermost has no such field, so each note is the
//! user's own preference (category [`CATEGORY`], the person's id as name,
//! the note as value), synced to their other Matty windows and devices.
//!
//! Notes on channels (#1526) work the same way, in [`CHANNEL_CATEGORY`]
//! by channel id, and are kept here under [`channel_key`]; so do notes
//! on saved messages (#1535), in [`SAVED_CATEGORY`] under [`saved_key`];
//! and so do the names the user gives channels and people for themselves
//! (#1591), in [`ALIAS_CATEGORY`] under [`alias_key`]; and their color
//! tags on sidebar rows (#1598), in [`TAG_CATEGORY`] under [`tag_key`].

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div,
};
use matty_api::models::Preference;

use crate::fields::FocusSoon as _;
use crate::people_lists::Save;
use crate::style::{cancel, col, primary, row};
use crate::t;
use crate::ui::{
    dialog::{DialogHandle, dialog_description, dialog_title},
    input::{Input, InputEvent, InputState},
    theme::UiTheme,
};

/// The preference category that holds the notes.
pub const CATEGORY: &str = "matty_user_notes";

/// The preference category that holds the notes on channels.
pub const CHANNEL_CATEGORY: &str = "matty_channel_notes";

/// How a channel's note is keyed among the notes, apart from people's.
const CHANNEL_PREFIX: &str = "channel:";

/// The key of the note on `channel_id`, for [`note`], [`edit`] and [`set`].
pub fn channel_key(channel_id: &str) -> String {
    format!("{CHANNEL_PREFIX}{channel_id}")
}

/// The preference category that holds the notes on saved messages.
pub const SAVED_CATEGORY: &str = "matty_saved_notes";

/// How a saved message's note is keyed among the notes.
const SAVED_PREFIX: &str = "saved:";

/// The key of the note on the saved message `post_id`.
pub fn saved_key(post_id: &str) -> String {
    format!("{SAVED_PREFIX}{post_id}")
}

/// The preference category that holds the user's own names for
/// sidebar rows, by channel id.
pub const ALIAS_CATEGORY: &str = "matty_channel_aliases";

/// How a row's own name is keyed among the notes.
const ALIAS_PREFIX: &str = "alias:";

/// The key of the user's own name for the channel `channel_id`.
pub fn alias_key(channel_id: &str) -> String {
    format!("{ALIAS_PREFIX}{channel_id}")
}

/// At most this many characters in a row's own name.
pub const ALIAS_MAX: usize = 64;

/// The name the user gave `channel_id` for themselves, if any.
pub fn alias(channel_id: &str, cx: &App) -> Option<SharedString> {
    note(&alias_key(channel_id), cx).map(SharedString::from)
}

/// Every row's own name, by channel id.
pub fn aliases(cx: &App) -> HashMap<String, SharedString> {
    if sharing(cx) {
        return HashMap::new();
    }
    cx.try_global::<UserNotes>()
        .map_or_else(HashMap::new, |notes| {
            notes
                .notes
                .iter()
                .filter_map(|(key, name)| {
                    key.strip_prefix(ALIAS_PREFIX)
                        .map(|id| (id.to_string(), SharedString::from(name.clone())))
                })
                .collect()
        })
}

/// The user's notes on people, by user id (#1765); none while sharing
/// the screen.
pub fn person_notes(cx: &App) -> HashMap<String, SharedString> {
    if sharing(cx) {
        return HashMap::new();
    }
    cx.try_global::<UserNotes>()
        .map_or_else(HashMap::new, |notes| {
            notes
                .notes
                .iter()
                .filter(|(key, _)| split(key).0 == Kind::Person)
                .map(|(id, note)| (id.clone(), SharedString::from(note.clone())))
                .collect()
        })
}

/// The preference category that holds the color tags on sidebar rows,
/// by channel id.
pub const TAG_CATEGORY: &str = "matty_channel_tags";

/// How a row's color tag is keyed among the notes.
const TAG_PREFIX: &str = "tag:";

/// The key of the color tag on the channel `channel_id`.
pub fn tag_key(channel_id: &str) -> String {
    format!("{TAG_PREFIX}{channel_id}")
}

/// Every row's color tag name, by channel id.
pub fn tags(cx: &App) -> HashMap<String, String> {
    cx.try_global::<UserNotes>()
        .map_or_else(HashMap::new, |notes| {
            notes
                .notes
                .iter()
                .filter_map(|(key, tag)| {
                    key.strip_prefix(TAG_PREFIX)
                        .map(|id| (id.to_string(), tag.clone()))
                })
                .collect()
        })
}

/// The color tag on `channel_id`, as a short upright bar for a line
/// that names the channel away from the sidebar: Threads and the pane's
/// listings (#1845). A bar, like the composer's (#1667), so it never
/// reads as someone's status dot.
pub fn tag_dot(channel_id: &str, cx: &App) -> Option<gpui_kit::Div> {
    let tag = tags(cx)
        .get(channel_id)
        .and_then(|name| crate::sidebar::ColorTag::from_name(name))?;
    let theme = UiTheme::read(cx);
    Some(
        div()
            .flex_none()
            .w(crate::style::scaled(theme, 3.))
            .h(crate::style::scaled(theme, 12.))
            .rounded_full()
            .bg(tag.color()),
    )
}

/// The user's own name for `channel_id`, else `name`; `name` while
/// sharing the screen (#1845).
pub fn own_name(channel_id: &str, name: SharedString, cx: &App) -> SharedString {
    if sharing(cx) {
        return name;
    }
    alias(channel_id, cx).unwrap_or(name)
}

/// The preference category that holds the channels hidden from the
/// sidebar (#1676), by channel id.
pub const HIDDEN_CATEGORY: &str = "matty_hidden_channels";

/// How a hidden row is keyed among the notes.
const HIDDEN_PREFIX: &str = "hidden:";

/// The key that hides the channel `channel_id` from the sidebar: set it
/// to [`HIDDEN`] to hide, to "" to show.
pub fn hidden_key(channel_id: &str) -> String {
    format!("{HIDDEN_PREFIX}{channel_id}")
}

/// The value a hidden row's key holds.
pub const HIDDEN: &str = "1";

/// The value that hides a row only until something new is posted in it
/// (#1863), not until the user is mentioned.
pub const HIDDEN_UNTIL_NEW: &str = "new";

/// The channels hidden from the sidebar until something new is posted
/// in them (#1863), by id.
pub fn hidden_until_new(cx: &App) -> std::collections::HashSet<String> {
    cx.try_global::<UserNotes>()
        .map_or_else(Default::default, |notes| {
            notes
                .notes
                .iter()
                .filter(|(_, value)| value.as_str() == HIDDEN_UNTIL_NEW)
                .filter_map(|(key, _)| key.strip_prefix(HIDDEN_PREFIX).map(str::to_string))
                .collect()
        })
}

/// The channels hidden from the sidebar, by id.
pub fn hidden(cx: &App) -> std::collections::HashSet<String> {
    cx.try_global::<UserNotes>()
        .map_or_else(Default::default, |notes| {
            notes
                .notes
                .keys()
                .filter_map(|key| key.strip_prefix(HIDDEN_PREFIX).map(str::to_string))
                .collect()
        })
}

/// The preference category that holds the user's own links for a
/// channel (#1685), by channel id.
pub const LINKS_CATEGORY: &str = "matty_channel_links";

/// How a channel's own links are keyed among the notes.
const LINKS_PREFIX: &str = "links:";

/// The key of the user's own links for `channel_id`.
pub fn links_key(channel_id: &str) -> String {
    format!("{LINKS_PREFIX}{channel_id}")
}

/// At most this many links on a channel.
pub const LINKS_MAX: usize = 10;

/// At most this many characters in a link's name.
pub const LINK_LABEL_MAX: usize = 40;

/// The user's own links for `channel_id`, as (name, address), oldest
/// first.
pub fn my_links(channel_id: &str, cx: &App) -> Vec<(String, String)> {
    note(&links_key(channel_id), cx)
        .and_then(|value| serde_json::from_str(&value).ok())
        .unwrap_or_default()
}

/// Adds `url` named `label` to the user's links for `channel_id`, or
/// renames it there; the oldest goes when there are [`LINKS_MAX`].
pub fn add_link(channel_id: &str, label: &str, url: &str, cx: &mut App) {
    let mut links = my_links(channel_id, cx);
    links.retain(|(_, kept)| kept != url);
    let label: String = clean(label).chars().take(LINK_LABEL_MAX).collect();
    links.push((label, url.to_string()));
    let over = links.len().saturating_sub(LINKS_MAX);
    links.drain(..over);
    write_links(channel_id, &links, cx);
}

/// Takes `url` off the user's links for `channel_id`, with an Undo toast
/// that puts the list back as it was (#2145).
pub fn remove_link(channel_id: &str, url: &str, cx: &mut App) {
    let before = my_links(channel_id, cx);
    let Some((label, _)) = before.iter().find(|(_, kept)| kept == url).cloned() else {
        return;
    };
    let mut links = before.clone();
    links.retain(|(_, kept)| kept != url);
    write_links(channel_id, &links, cx);
    let channel_id = channel_id.to_string();
    crate::main_window::offer_undo(
        "my-links.removed",
        crate::t!("my-links-removed", name = label),
        move |cx| write_links(&channel_id, &before, cx),
        cx,
    );
}

fn write_links(channel_id: &str, links: &[(String, String)], cx: &mut App) {
    // The oldest go until the list fits in one preference.
    let mut links = links;
    let mut value = serde_json::to_string(links).unwrap_or_default();
    while value.chars().count() > Kind::Links.max() && !links.is_empty() {
        links = &links[1..];
        value = serde_json::to_string(links).unwrap_or_default();
    }
    if links.is_empty() {
        value.clear();
    }
    set(&links_key(channel_id), &value, cx);
}

/// What a note is about, from its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Person,
    Channel,
    Saved,
    Alias,
    Tag,
    Hidden,
    Links,
    Due,
}

impl Kind {
    fn max(self) -> usize {
        match self {
            Kind::Alias => ALIAS_MAX,
            Kind::Tag | Kind::Hidden | Kind::Due => 16,
            Kind::Links => 2000,
            _ => NOTE_MAX,
        }
    }
}

/// The preference category that holds saved messages' do-by dates
/// (#1742), by post id, as `YYYY-MM-DD`.
pub const DUE_CATEGORY: &str = "matty_saved_due";

/// How a saved message's do-by date is keyed among the notes.
const DUE_PREFIX: &str = "due:";

/// The key of the saved message `post_id`'s do-by date.
pub fn due_key(post_id: &str) -> String {
    format!("{DUE_PREFIX}{post_id}")
}

/// The saved message `post_id`'s do-by date (#1742).
pub fn due(post_id: &str, cx: &App) -> Option<jiff::civil::Date> {
    cx.try_global::<UserNotes>()?
        .notes
        .get(&due_key(post_id))?
        .parse()
        .ok()
}

/// The saved messages whose do-by date is `on`, by post id (#1744).
pub fn due_on(on: jiff::civil::Date, cx: &App) -> Vec<String> {
    cx.try_global::<UserNotes>().map_or_else(Vec::new, |notes| {
        notes
            .notes
            .iter()
            .filter_map(|(key, value)| {
                let post = key.strip_prefix(DUE_PREFIX)?;
                (value.parse::<jiff::civil::Date>().ok()? == on).then(|| post.to_string())
            })
            .collect()
    })
}

/// Every saved message's do-by date, by post id (#1747).
pub fn due_dates(cx: &App) -> Vec<(String, jiff::civil::Date)> {
    cx.try_global::<UserNotes>().map_or_else(Vec::new, |notes| {
        notes
            .notes
            .iter()
            .filter_map(|(key, value)| {
                Some((
                    key.strip_prefix(DUE_PREFIX)?.to_string(),
                    value.parse().ok()?,
                ))
            })
            .collect()
    })
}

/// Sets the saved message `post_id`'s do-by date, or clears it.
pub fn set_due(post_id: &str, date: Option<jiff::civil::Date>, cx: &mut App) {
    let value = date.map(|date| date.to_string()).unwrap_or_default();
    set(&due_key(post_id), &value, cx);
}

/// Each kind's key prefix and preference category.
const KINDS: [(Kind, &str, &str); 8] = [
    (Kind::Due, DUE_PREFIX, DUE_CATEGORY),
    (Kind::Channel, CHANNEL_PREFIX, CHANNEL_CATEGORY),
    (Kind::Saved, SAVED_PREFIX, SAVED_CATEGORY),
    (Kind::Alias, ALIAS_PREFIX, ALIAS_CATEGORY),
    (Kind::Tag, TAG_PREFIX, TAG_CATEGORY),
    (Kind::Hidden, HIDDEN_PREFIX, HIDDEN_CATEGORY),
    (Kind::Links, LINKS_PREFIX, LINKS_CATEGORY),
    (Kind::Person, "", CATEGORY),
];

/// A key's kind, preference category and preference name.
fn split(key: &str) -> (Kind, &'static str, &str) {
    KINDS
        .iter()
        .find_map(|(kind, prefix, category)| {
            key.strip_prefix(prefix)
                .map(|name| (*kind, *category, name))
        })
        .unwrap_or((Kind::Person, CATEGORY, key))
}

/// At most this many characters in a note.
pub const NOTE_MAX: usize = 300;

/// Opens the note editor for a person, given their id and name.
pub type Edit = Rc<dyn Fn(SharedString, SharedString, &mut Window, &mut App)>;

/// The notes by person, and how the signed-in window saves and edits
/// them. Views observe this global to redraw.
#[derive(Clone, Default)]
pub struct UserNotes {
    notes: Rc<HashMap<String, String>>,
    save: Option<Save>,
    edit: Option<Edit>,
}

impl Global for UserNotes {}

impl UserNotes {
    /// No notes yet; changes go through `save`, `edit` opens the editor.
    pub fn new(save: Save, edit: Edit) -> Self {
        Self {
            save: Some(save),
            edit: Some(edit),
            ..Self::default()
        }
    }
}

/// The notes, from the user's preferences.
pub fn from_preferences(preferences: &[Preference]) -> HashMap<String, String> {
    preferences
        .iter()
        .filter(|p| !p.value.trim().is_empty())
        .filter_map(|p| {
            KINDS
                .iter()
                .find(|(_, _, category)| p.category == *category)
                .map(|(_, prefix, _)| (format!("{prefix}{}", p.name), p.value.clone()))
        })
        .collect()
}

/// The preference that holds `note` under `key`: a person's id, a
/// [`channel_key`] or a [`saved_key`].
pub fn preference(key: &str, note: &str) -> Preference {
    let (_, category, name) = split(key);
    crate::people_lists::preference(category, name, note)
}

/// One line, trimmed, at most [`NOTE_MAX`] characters.
pub fn clean(note: &str) -> String {
    let line = note.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(NOTE_MAX).collect()
}

/// Takes the notes from the user's preferences.
pub fn load(preferences: &[Preference], cx: &mut App) {
    let notes = from_preferences(preferences);
    let mut current = cx.try_global::<UserNotes>().cloned().unwrap_or_default();
    if *current.notes != notes {
        current.notes = Rc::new(notes);
        cx.set_global(current);
    }
}

/// The note about `user_id` to show, if there is one.
pub fn note(user_id: &str, cx: &App) -> Option<String> {
    // While sharing the screen, notes and own names stay out of sight.
    if sharing(cx) && private(user_id) {
        return None;
    }
    stored(user_id, cx)
}

/// The note about `user_id` even while [`note`] keeps it out of sight, to
/// put it back after an undo.
pub fn stored(user_id: &str, cx: &App) -> Option<String> {
    cx.try_global::<UserNotes>()?.notes.get(user_id).cloned()
}

/// Whether the note under `key` is the user's own, kept from view while
/// sharing the screen. Links and other plain lists stay.
fn private(key: &str) -> bool {
    matches!(
        split(key).0,
        Kind::Person | Kind::Channel | Kind::Saved | Kind::Alias
    )
}

/// Screen sharing mode (#1686): on while the window shows nothing the
/// user keeps to themselves. Held in memory only, so a restart ends it.
#[derive(Clone, Copy, Default)]
pub struct ScreenSharing(pub bool);

impl Global for ScreenSharing {}

/// Whether screen sharing mode is on.
pub fn sharing(cx: &App) -> bool {
    cx.try_global::<ScreenSharing>().is_some_and(|mode| mode.0)
}

/// Turns screen sharing mode on or off, and has every view that shows
/// notes or own names draw again.
pub fn set_sharing(on: bool, cx: &mut App) {
    cx.set_global(ScreenSharing(on));
    if let Some(notes) = cx.try_global::<UserNotes>().cloned() {
        cx.set_global(notes);
    }
}

/// Whether notes can change here: a window is signed in.
pub fn editable(cx: &App) -> bool {
    cx.try_global::<UserNotes>()
        .is_some_and(|notes| notes.save.is_some())
}

/// Whether to offer writing notes and own names. Not while sharing the
/// screen: the editor would show the one there is, or write over it.
pub fn offered(cx: &App) -> bool {
    editable(cx) && !sharing(cx)
}

/// Opens the editor for the note about `user_id`, called `name`.
pub fn edit(user_id: SharedString, name: SharedString, window: &mut Window, cx: &mut App) {
    if !offered(cx) {
        return;
    }
    if let Some(edit) = cx.try_global::<UserNotes>().and_then(|n| n.edit.clone()) {
        edit(user_id, name, window, cx);
    }
}

/// The keys of notes on messages no longer saved, which unsaving leaves
/// behind.
pub fn stale_saved(saved: &std::collections::HashSet<String>, cx: &App) -> Vec<String> {
    cx.try_global::<UserNotes>().map_or_else(Vec::new, |notes| {
        notes
            .notes
            .keys()
            .filter(|key| {
                // A note or a do-by date (#1742) on a message no longer
                // saved.
                key.strip_prefix(SAVED_PREFIX)
                    .or_else(|| key.strip_prefix(DUE_PREFIX))
                    .is_some_and(|post_id| !saved.contains(post_id))
            })
            .cloned()
            .collect()
    })
}

/// Keeps `note` about `user_id`, or deletes it when empty, at once here
/// and then on the server.
pub fn set(user_id: &str, note: &str, cx: &mut App) {
    let Some(mut current) = cx.try_global::<UserNotes>().cloned() else {
        return;
    };
    let kind = split(user_id).0;
    // Links are kept as JSON, whose length is the preference's limit.
    let note: String = if kind == Kind::Links {
        note.trim().chars().take(kind.max()).collect()
    } else {
        clean(note).chars().take(kind.max()).collect()
    };
    let mut notes = (*current.notes).clone();
    let changed = if note.is_empty() {
        notes.remove(user_id).is_some()
    } else {
        notes.insert(user_id.to_string(), note.clone()).as_ref() != Some(&note)
    };
    if !changed {
        return;
    }
    current.notes = Rc::new(notes);
    let save = current.save.clone();
    cx.set_global(current);
    if let Some(save) = save {
        let keep = !note.is_empty();
        save(vec![preference(user_id, &note)], keep, cx);
    }
}

/// The note editor's body; the window wraps it in `dialog`.
pub struct NoteEditor {
    input: Entity<InputState>,
    handle: DialogHandle,
    person: Option<(SharedString, SharedString)>,
    focus_input: bool,
    _subscription: gpui_kit::Subscription,
}

impl NoteEditor {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("note-placeholder")));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.save(window, cx);
                }
                cx.notify();
            });
        Self {
            input,
            handle: DialogHandle::new(false),
            person: None,
            focus_input: false,
            _subscription: subscription,
        }
    }

    /// The dialog's open state, for the window's `dialog` wrapper.
    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// Opens the editor on the note about `user_id`, called `name`.
    pub fn open(
        &mut self,
        user_id: SharedString,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = note(&user_id, cx).unwrap_or_default();
        let placeholder = match split(&user_id).0 {
            Kind::Channel => t!("note-placeholder-channel"),
            Kind::Saved => t!("note-placeholder-saved"),
            Kind::Alias => SharedString::from(name.to_string()),
            Kind::Person | Kind::Tag | Kind::Hidden | Kind::Links | Kind::Due => {
                t!("note-placeholder")
            }
        };
        self.person = Some((user_id, name));
        self.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx);
            input.set_value(current, window, cx)
        });
        self.handle.open(window, cx);
        self.focus_input = true;
        cx.notify();
    }

    /// Types `text` over what the field holds and saves it.
    #[cfg(test)]
    pub(crate) fn type_for_tests(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = SharedString::from(text.to_owned());
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.save(window, cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        let Some((user_id, _)) = self.person.clone() else {
            return;
        };
        if typed.trim().chars().count() > split(&user_id).0.max() {
            return;
        }
        self.handle.close(window, cx);
        set(&user_id, &typed, cx);
    }
}

impl Render for NoteEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if std::mem::take(&mut self.focus_input) {
            self.input.focus_soon(window, cx);
        }
        let name = self
            .person
            .as_ref()
            .map(|(_, name)| name.to_string())
            .unwrap_or_default();
        let kind = self
            .person
            .as_ref()
            .map_or(Kind::Person, |(key, _)| split(key).0);
        let length = self.input.read(cx).value().chars().count();
        let max = kind.max();
        col(&theme, 2.)
            .child(dialog_title("note.title", cx).child(match kind {
                Kind::Channel => t!("note-title-channel", name = name),
                Kind::Saved => t!("note-title-saved", name = name),
                Kind::Alias => t!("note-title-alias", name = name),
                Kind::Person | Kind::Tag | Kind::Hidden | Kind::Links | Kind::Due => {
                    t!("note-title", name = name)
                }
            }))
            .child(
                dialog_description("note.description", cx).child(if kind == Kind::Alias {
                    t!("note-description-alias")
                } else {
                    t!("note-description")
                }),
            )
            .child(Input::new(&self.input).aria_label(if kind == Kind::Alias {
                t!("note-label-alias")
            } else {
                t!("note-label")
            }))
            .child(
                row(&theme, 2.)
                    .pt(theme.space(2.))
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(if length > max {
                                theme.colors.destructive
                            } else {
                                theme.colors.muted_foreground
                            })
                            .child(format!("{length} / {max}")),
                    )
                    .child(cancel("note.cancel", t!("note-cancel"), &self.handle))
                    .child(
                        primary("note.save", t!("note-save"))
                            .disabled(length > max)
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_one_trimmed_line_within_the_limit() {
        assert_eq!(clean("  met at\n RustConf  "), "met at RustConf");
        assert_eq!(clean(&"a".repeat(NOTE_MAX + 5)).len(), NOTE_MAX);
        assert_eq!(clean("   "), "");
    }

    #[test]
    fn a_rows_own_name_keeps_apart_and_short() {
        let own = preference(&alias_key("c1"), "Standup");
        assert_eq!(own.category, ALIAS_CATEGORY);
        assert_eq!(own.name, "c1");
        let notes = from_preferences(&[own, preference(&channel_key("c1"), "Runbook")]);
        assert_eq!(notes[&alias_key("c1")], "Standup");
        assert_eq!(notes[&channel_key("c1")], "Runbook");
        assert_eq!(split(&alias_key("c1")).0.max(), ALIAS_MAX);
    }

    #[test]
    fn only_notes_with_text_load() {
        let mut other = preference("bob", "true");
        other.category = "matty_hidden_users".into();
        let notes =
            from_preferences(&[preference("ada", "Likes tea"), preference("cy", " "), other]);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes["ada"], "Likes tea");
    }

    #[test]
    fn channel_notes_keep_apart_from_people() {
        let saved = preference(&channel_key("c1"), "Runbook is pinned");
        assert_eq!(saved.category, CHANNEL_CATEGORY);
        assert_eq!(saved.name, "c1");
        assert_eq!(preference("c1", "x").category, CATEGORY);
        let notes = from_preferences(&[saved, preference("c1", "A person called c1")]);
        assert_eq!(notes[&channel_key("c1")], "Runbook is pinned");
        assert_eq!(notes["c1"], "A person called c1");
        let on_saved = preference(&saved_key("p1"), "Reply after the review");
        assert_eq!(on_saved.category, SAVED_CATEGORY);
        assert_eq!(on_saved.name, "p1");
        assert_eq!(
            from_preferences(&[on_saved])[&saved_key("p1")],
            "Reply after the review"
        );
    }

    #[test]
    fn sharing_hides_notes_and_own_names_only() {
        assert!(private("ada"));
        assert!(private(&channel_key("c1")));
        assert!(private(&saved_key("p1")));
        assert!(private(&alias_key("c1")));
        assert!(!private(&links_key("c1")));
    }
}
