//! What the dialogs and panels do with their text fields: read what was
//! typed, replace it, and put the cursor there once drawn.

use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable, SharedString, Subscription, Window,
};

use crate::ui::composer::ComposerState;
use crate::ui::input::{InputEvent, InputState, TextareaState};

/// A field, a text area or a composer.
pub trait TextEntity {
    /// The text without the blanks around it.
    fn typed(&self, cx: &App) -> String;
    fn set_text(&self, text: impl Into<SharedString>, window: &mut Window, cx: &mut App);
}

impl TextEntity for Entity<InputState> {
    fn typed(&self, cx: &App) -> String {
        self.read(cx).value().trim().to_string()
    }

    fn set_text(&self, text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        let text = text.into();
        self.update(cx, |field, cx| field.set_value(text, window, cx));
    }
}

impl TextEntity for Entity<TextareaState> {
    fn typed(&self, cx: &App) -> String {
        self.read(cx).value().trim().to_string()
    }

    fn set_text(&self, text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        let text = text.into();
        self.update(cx, |field, cx| field.set_value(text, window, cx));
    }
}

impl TextEntity for Entity<ComposerState> {
    fn typed(&self, cx: &App) -> String {
        self.read(cx).value(cx).trim().to_string()
    }

    fn set_text(&self, text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        let text = text.into();
        self.update(cx, |field, cx| field.set_value(text, window, cx));
    }
}

/// An empty field that says `hint` until something is typed.
pub fn field_hinting(
    hint: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(hint))
}

/// Enter in `input` runs `save`. Every change redraws the view, whose
/// button and hints follow the text.
pub fn save_on_enter<V: 'static>(
    input: &Entity<InputState>,
    save: fn(&mut V, &mut Window, &mut Context<V>),
    window: &mut Window,
    cx: &mut Context<V>,
) -> Subscription {
    cx.subscribe_in(input, window, move |this, _, event, window, cx| {
        if let InputEvent::PressEnter { .. } = event {
            save(this, window, cx);
        }
        cx.notify();
    })
}

/// Takes `item` out of what was picked, or picks it.
pub fn toggle<T: PartialEq>(picked: &mut Vec<T>, item: T) {
    match picked.iter().position(|other| *other == item) {
        Some(index) => {
            picked.remove(index);
        }
        None => picked.push(item),
    }
}

/// Focuses `field` soon, once, when `wanted` is set: a dialog takes the
/// focus itself as it mounts, so its field asks from render.
pub fn focus_once(wanted: &mut bool, field: &impl FocusSoon, window: &mut Window, cx: &App) {
    if std::mem::take(wanted) {
        field.focus_soon(window, cx);
    }
}

pub trait FocusSoon {
    /// Takes the focus on the next frame, once the dialog or panel around
    /// it has drawn and taken focus for itself.
    fn focus_soon(&self, window: &mut Window, cx: &App);
}

impl<T: Focusable> FocusSoon for Entity<T> {
    fn focus_soon(&self, window: &mut Window, cx: &App) {
        let focus = self.read(cx).focus_handle(cx);
        window.on_next_frame(move |window, cx| window.focus(&focus, cx));
    }
}
