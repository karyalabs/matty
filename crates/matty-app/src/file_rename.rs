//! Rename a file in the composer's tray before it is sent (#1497), as
//! Slack and Discord let you retitle an upload: pasted screenshots all
//! come in as `image.png`, and Send as a file makes `message.txt`. The
//! server names a file when it is uploaded, so a new name uploads it
//! again.

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, Focusable as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window, div,
};

use crate::t;
use crate::ui::{
    button::{Button, ButtonVariant},
    dialog::{DialogHandle, dialog_description, dialog_title},
    input::{Input, InputEvent, InputState},
    theme::UiTheme,
};

/// The name the user gave the tray file `id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRenamed {
    pub id: SharedString,
    pub name: SharedString,
}

/// The new name for a file called `old` when the user typed `typed`:
/// trimmed, without path separators, always with the old extension. `None` when nothing changes or nothing is left.
pub fn renamed(old: &str, typed: &str) -> Option<String> {
    let typed: String = typed
        .trim()
        .chars()
        .map(|c| if matches!(c, '/' | '\\') { '_' } else { c })
        .collect();
    let typed = typed.trim_matches('.');
    if typed.is_empty() {
        return None;
    }
    let extension = std::path::Path::new(old)
        .extension()
        .and_then(|extension| extension.to_str());
    // The bytes stay what they were, so the extension does too.
    let name = match extension {
        Some(extension)
            if !typed
                .to_lowercase()
                .ends_with(&format!(".{}", extension.to_lowercase())) =>
        {
            format!("{typed}.{extension}")
        }
        _ => typed.to_string(),
    };
    (name != old).then_some(name)
}

/// The rename dialog's body; its host wraps it in `dialog`.
pub struct FileRename {
    input: Entity<InputState>,
    handle: DialogHandle,
    file: Option<(SharedString, SharedString)>,
    focus_input: bool,
    _subscription: gpui_kit::Subscription,
}

impl EventEmitter<FileRenamed> for FileRename {}

impl FileRename {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.save(window, cx);
                }
            });
        Self {
            input,
            handle: DialogHandle::new(false),
            file: None,
            focus_input: false,
            _subscription: subscription,
        }
    }

    /// The dialog's open state, for the host's `dialog` wrapper.
    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// Opens the dialog on the tray file `id`, now called `name`.
    pub fn open(
        &mut self,
        id: SharedString,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input
            .update(cx, |input, cx| input.set_value(name.clone(), window, cx));
        self.file = Some((id, name));
        self.handle.open(window, cx);
        self.focus_input = true;
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, old)) = self.file.clone() else {
            return;
        };
        let typed = self.input.read(cx).value().to_string();
        self.handle.close(window, cx);
        if let Some(name) = renamed(&old, &typed) {
            cx.emit(FileRenamed {
                id,
                name: name.into(),
            });
        }
    }
}

impl Render for FileRename {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if self.focus_input {
            self.focus_input = false;
            let focus = self.input.read(cx).focus_handle(cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(theme.space(2.))
            .child(dialog_title("file-rename.title", cx).child(t!("file-rename-title")))
            .child(
                dialog_description("file-rename.description", cx)
                    .child(t!("file-rename-description")),
            )
            .child(Input::new(&self.input).aria_label(t!("file-rename-label")))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        Button::new("file-rename.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("file-rename-cancel"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.handle.close(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("file-rename.save")
                            .label(t!("file-rename-save"))
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_name_always_keeps_the_extension() {
        assert_eq!(
            renamed("image.png", " diagram "),
            Some("diagram.png".into())
        );
        assert_eq!(
            renamed("image.png", "diagram.jpg"),
            Some("diagram.jpg.png".into())
        );
        assert_eq!(
            renamed("image.png", "diagram.PNG"),
            Some("diagram.PNG".into())
        );
        assert_eq!(renamed("notes", "plan"), Some("plan".into()));
        assert_eq!(renamed("a.txt", "x/y"), Some("x_y.txt".into()));
        assert_eq!(renamed("image.png", "image.png"), None);
        assert_eq!(renamed("image.png", "image"), None);
        assert_eq!(renamed("image.png", "  "), None);
        assert_eq!(renamed("image.png", "..."), None);
    }
}
