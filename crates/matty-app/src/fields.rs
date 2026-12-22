//! What the dialogs and panels do with their text fields: read what was
//! typed, replace it, and put the cursor there once drawn.

use gpui_kit::{App, Entity, Focusable, SharedString, Window};

use crate::ui::composer::ComposerState;
use crate::ui::input::{InputState, TextareaState};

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

/// Takes `item` out of what was picked, or picks it.
pub fn toggle<T: PartialEq>(picked: &mut Vec<T>, item: T) {
    match picked.iter().position(|other| *other == item) {
        Some(index) => {
            picked.remove(index);
        }
        None => picked.push(item),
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
