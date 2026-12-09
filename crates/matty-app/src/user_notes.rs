//! Private notes on people (#1494): a line the user keeps about someone,
//! as Discord's profile Note does, shown on that person's profile card and
//! seen by no one else. Mattermost has no such field, so each note is the
//! user's own preference (category [`CATEGORY`], the person's id as name,
//! the note as value), synced to their other Matty windows and devices.
//!
//! Notes on channels (#1526) work the same way, in [`CHANNEL_CATEGORY`]
//! by channel id, and are kept here under [`channel_key`].

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, Global, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Window, div,
};
use matty_api::models::Preference;

use crate::t;
use crate::ui::{
    button::{Button, ButtonVariant},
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

/// At most this many characters in a note.
pub const NOTE_MAX: usize = 300;

/// Saves one note: true keeps it, false deletes it.
pub type Save = Rc<dyn Fn(Preference, bool, &mut App)>;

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
        .filter_map(|p| match p.category.as_str() {
            CATEGORY => Some((p.name.clone(), p.value.clone())),
            CHANNEL_CATEGORY => Some((channel_key(&p.name), p.value.clone())),
            _ => None,
        })
        .collect()
}

/// The preference that holds `note` under `key`: a person's id, or a
/// [`channel_key`].
pub fn preference(key: &str, note: &str) -> Preference {
    let (category, name) = match key.strip_prefix(CHANNEL_PREFIX) {
        Some(channel_id) => (CHANNEL_CATEGORY, channel_id),
        None => (CATEGORY, key),
    };
    Preference {
        user_id: String::new(),
        category: category.to_string(),
        name: name.to_string(),
        value: note.to_string(),
    }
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

/// The note about `user_id`, if there is one.
pub fn note(user_id: &str, cx: &App) -> Option<String> {
    cx.try_global::<UserNotes>()?.notes.get(user_id).cloned()
}

/// Whether notes can change here: a window is signed in.
pub fn editable(cx: &App) -> bool {
    cx.try_global::<UserNotes>()
        .is_some_and(|notes| notes.save.is_some())
}

/// Opens the editor for the note about `user_id`, called `name`.
pub fn edit(user_id: SharedString, name: SharedString, window: &mut Window, cx: &mut App) {
    if let Some(edit) = cx.try_global::<UserNotes>().and_then(|n| n.edit.clone()) {
        edit(user_id, name, window, cx);
    }
}

/// Keeps `note` about `user_id`, or deletes it when empty, at once here
/// and then on the server.
pub fn set(user_id: &str, note: &str, cx: &mut App) {
    let Some(mut current) = cx.try_global::<UserNotes>().cloned() else {
        return;
    };
    let note = clean(note);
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
        save(preference(user_id, &note), keep, cx);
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
        let placeholder = if user_id.starts_with(CHANNEL_PREFIX) {
            t!("note-placeholder-channel")
        } else {
            t!("note-placeholder")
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

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        if typed.trim().chars().count() > NOTE_MAX {
            return;
        }
        let Some((user_id, _)) = self.person.clone() else {
            return;
        };
        self.handle.close(window, cx);
        set(&user_id, &typed, cx);
    }
}

impl Render for NoteEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if self.focus_input {
            self.focus_input = false;
            let focus = self.input.read(cx).focus_handle(cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let name = self
            .person
            .as_ref()
            .map(|(_, name)| name.to_string())
            .unwrap_or_default();
        let on_channel = self
            .person
            .as_ref()
            .is_some_and(|(key, _)| key.starts_with(CHANNEL_PREFIX));
        let length = self.input.read(cx).value().chars().count();
        div()
            .flex()
            .flex_col()
            .gap(theme.space(2.))
            .child(dialog_title("note.title", cx).child(if on_channel {
                t!("note-title-channel", name = name)
            } else {
                t!("note-title", name = name)
            }))
            .child(dialog_description("note.description", cx).child(t!("note-description")))
            .child(Input::new(&self.input).aria_label(t!("note-label")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(if length > NOTE_MAX {
                                theme.colors.destructive
                            } else {
                                theme.colors.muted_foreground
                            })
                            .child(format!("{length} / {NOTE_MAX}")),
                    )
                    .child(
                        Button::new("note.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("note-cancel"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.handle.close(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("note.save")
                            .label(t!("note-save"))
                            .disabled(length > NOTE_MAX)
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
    }
}
