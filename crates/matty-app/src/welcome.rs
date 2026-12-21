//! Welcome to Matty: five short steps shown once, after the first sign-in
//! on this computer, and again from Help. Each step names one habit that
//! makes the rest of the app easy to find, with this platform's keys.

use gpui_kit::{
    App, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div,
};

use crate::actions::shortcut_for;
use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    button::{Button, ButtonVariant},
    dialog::{DialogHandle, dialog_description, dialog_title},
    markdown::markdown,
    theme::UiTheme,
};

gpui_kit::actions!(
    matty,
    [
        /// Show the welcome steps again. (Matty)
        ShowWelcome,
        /// Open Matty's user guide in the browser. (Matty)
        OpenGuide,
    ]
);

/// Where the user guide lives: site/guide in this repository.
pub const GUIDE_URL: &str = "https://karyalabs.dev/matty/guide/";

/// Installs the app-wide handler of [`OpenGuide`], on every platform.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &OpenGuide, cx| cx.open_url(GUIDE_URL));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Hello,
    Jump,
    Threads,
    Find,
    Yours,
}

impl Step {
    const ALL: [Step; 5] = [
        Step::Hello,
        Step::Jump,
        Step::Threads,
        Step::Find,
        Step::Yours,
    ];

    fn title(self) -> SharedString {
        match self {
            Step::Hello => t!("welcome-hello-title"),
            Step::Jump => t!("welcome-jump-title"),
            Step::Threads => t!("welcome-threads-title"),
            Step::Find => t!("welcome-find-title"),
            Step::Yours => t!("welcome-yours-title"),
        }
    }

    /// The step's Markdown, with the keys this platform uses.
    fn text(self) -> SharedString {
        let key = |label: &str| {
            shortcut_for(label)
                .map(|keys| keys.to_string())
                .unwrap_or_default()
        };
        match self {
            Step::Hello => t!("welcome-hello"),
            Step::Jump => t!(
                "welcome-jump",
                keys = key("Quick switcher") // i18n-ignore: keymap row label
            ),
            Step::Threads => t!("welcome-threads"),
            Step::Find => t!(
                "welcome-find",
                search = key("Search"),       // i18n-ignore: keymap row label
                unreads = key("All unreads"), // i18n-ignore: keymap row label
            ),
            Step::Yours => t!(
                "welcome-yours",
                shortcuts = key("Keyboard shortcuts") // i18n-ignore: keymap row label
            ),
        }
    }
}

pub struct WelcomeView {
    handle: DialogHandle,
    step: usize,
}

impl Default for WelcomeView {
    fn default() -> Self {
        Self::new()
    }
}

impl WelcomeView {
    pub fn new() -> Self {
        Self {
            handle: DialogHandle::new(false),
            step: 0,
        }
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// Opens at the first step.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step = 0;
        // Its first page mentions the anonymous usage count.
        crate::usage::told(cx);
        self.handle.open(window, cx);
        cx.notify();
    }

    fn go(&mut self, by: isize, cx: &mut Context<Self>) {
        self.step = self.step.saturating_add_signed(by).min(Step::ALL.len() - 1);
        cx.notify();
    }
}

/// Whether to greet this person now: once per computer, only in the app
/// itself (not tests or design previews), and only while connected.
pub fn due(seen: bool) -> bool {
    !seen && crate::crash::in_app() && !crate::preview::enabled() && !crate::offline()
}

impl Render for WelcomeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let step = Step::ALL[self.step.min(Step::ALL.len() - 1)];
        let last = self.step + 1 == Step::ALL.len();
        let first = self.step == 0;
        let mut actions = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap(theme.space(2.));
        if !last {
            actions = actions.child(
                Button::new("welcome.skip")
                    .variant(ButtonVariant::Ghost)
                    .label(t!("welcome-skip"))
                    .on_click(cx.listener(|this, _, window, cx| this.handle.close(window, cx))),
            );
        }
        if !first {
            actions = actions.child(
                Button::new("welcome.back")
                    .variant(ButtonVariant::Outline)
                    .label(t!("welcome-back"))
                    .on_click(cx.listener(|this, _, _, cx| this.go(-1, cx))),
            );
        }
        let extra = match step {
            Step::Jump => Some(
                Button::new("welcome.try")
                    .variant(ButtonVariant::Outline)
                    .label(t!("welcome-try"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.handle.close(window, cx);
                        // Once the dialog has closed and handed focus back,
                        // so the switcher returns focus there, not to this
                        // button.
                        cx.spawn_in(window, async move |_, cx| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(200))
                                .await;
                            cx.update(|window, cx| {
                                window.dispatch_action(Box::new(crate::actions::QuickSwitcher), cx)
                            })
                            .ok();
                        })
                        .detach();
                    })),
            ),
            Step::Yours => Some(
                Button::new("welcome.guide")
                    .variant(ButtonVariant::Outline)
                    .label(t!("welcome-guide"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.handle.close(window, cx);
                        cx.open_url(GUIDE_URL);
                    })),
            ),
            _ => None,
        };
        let next = if last {
            Button::new("welcome.done")
                .variant(ButtonVariant::Default)
                .label(t!("welcome-done"))
                .on_click(cx.listener(|this, _, window, cx| this.handle.close(window, cx)))
        } else {
            Button::new("welcome.next")
                .variant(ButtonVariant::Default)
                .label(t!("welcome-next"))
                .on_click(cx.listener(|this, _, _, cx| this.go(1, cx)))
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.))
                    .child(
                        div()
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(t!(
                                "welcome-step",
                                step = (self.step + 1) as i64,
                                count = Step::ALL.len() as i64
                            )),
                    )
                    .child(dialog_title("welcome.title", cx).child(step.title()))
                    .child(
                        dialog_description("welcome.description", cx)
                            .type_style(style::UI, &theme)
                            .child(markdown(
                                SharedString::from(format!("welcome.step.{}", self.step)),
                                step.text(),
                                cx,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap(theme.space(2.))
                    .children(extra)
                    .child(actions.ml_auto().child(next)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_has_text_and_keys_filled_in() {
        for step in Step::ALL {
            assert!(!step.title().is_empty(), "{step:?}");
            let text = step.text();
            assert!(!text.is_empty(), "{step:?}");
            assert!(!text.contains('{'), "{step:?} left a placeable: {text}");
        }
    }

    #[test]
    fn not_due_outside_the_app() {
        // Tests never install the crash hook, so they are never the app.
        assert!(!due(false));
        assert!(!due(true));
    }
}
