//! "Note to self" (#1534): a one-line field over whatever the user is
//! reading that posts to their own direct message without leaving it.
//! People already use that message as a scratchpad; getting there breaks
//! what they were doing.

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, Focusable as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window, div,
};

use crate::t;
use crate::ui::{
    UiTheme,
    button::{Button, ButtonVariant},
    dialog::{DialogHandle, dialog_description, dialog_title},
    input::{Input, InputEvent, InputState},
};

/// What the dialog asks the window to do.
pub enum SelfNoteEvent {
    /// Post this to the user's own direct message.
    Send(String),
}

/// Why the dialog keeps the note instead of sending it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// It looks like a password or key: a second Send goes ahead (#1504).
    Secret,
    /// Longer than the server takes.
    TooLong,
    /// Offline: nothing would arrive, so the text stays here.
    Offline,
}

/// The longest post Mattermost takes by default.
pub const MAX_CHARS: usize = 16_383;

/// The dialog's body; the window wraps it in `dialog`.
pub struct SelfNote {
    input: Entity<InputState>,
    handle: DialogHandle,
    held: Option<Held>,
    focus_input: bool,
    _subscription: gpui_kit::Subscription,
}

impl EventEmitter<SelfNoteEvent> for SelfNote {}

impl SelfNote {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("self-note-placeholder")));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                match event {
                    InputEvent::PressEnter { .. } => this.send(window, cx),
                    // A changed note is checked afresh.
                    InputEvent::Change => this.held = None,
                    _ => {}
                }
                cx.notify();
            });
        Self {
            input,
            handle: DialogHandle::new(false),
            held: None,
            focus_input: false,
            _subscription: subscription,
        }
    }

    /// The dialog's open state, for the window's `dialog` wrapper.
    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// Opens the dialog, keeping a note that was not sent.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.handle.open(window, cx);
        self.focus_input = true;
        cx.notify();
    }

    /// The window could not send it: the dialog says why and keeps it.
    pub fn hold(&mut self, held: Held, cx: &mut Context<Self>) {
        self.held = Some(held);
        cx.notify();
    }

    /// The window sent it: the field empties and the dialog closes.
    pub fn sent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.held = None;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.handle.close(window, cx);
    }

    fn send(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        if text.chars().count() > MAX_CHARS {
            return self.hold(Held::TooLong, cx);
        }
        let secret_check = crate::settings::SettingsStore::global(cx)
            .read(cx)
            .get()
            .secret_check;
        if secret_check && self.held != Some(Held::Secret) && crate::channel::mentions_secret(&text)
        {
            return self.hold(Held::Secret, cx);
        }
        cx.emit(SelfNoteEvent::Send(text));
    }
}

impl Render for SelfNote {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if self.focus_input {
            self.focus_input = false;
            let focus = self.input.read(cx).focus_handle(cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let empty = self.input.read(cx).value().trim().is_empty();
        let held: Option<SharedString> = self.held.map(|held| match held {
            Held::Secret => t!("self-note-secret"),
            Held::TooLong => t!("self-note-too-long", max = MAX_CHARS),
            Held::Offline => t!("self-note-offline"),
        });
        div()
            .flex()
            .flex_col()
            .gap(theme.space(2.))
            .child(dialog_title("self-note.title", cx).child(t!("self-note-title")))
            .child(
                dialog_description("self-note.description", cx).child(t!("self-note-description")),
            )
            .child(Input::new(&self.input).aria_label(t!("self-note-title")))
            .children(held.map(|text| {
                div()
                    .text_xs()
                    .text_color(theme.colors.destructive)
                    .child(text)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        Button::new("self-note.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("self-note-cancel"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.handle.close(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("self-note.send")
                            .label(if self.held == Some(Held::Secret) {
                                t!("self-note-send-anyway")
                            } else {
                                t!("self-note-send")
                            })
                            .disabled(empty)
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
    }
}
