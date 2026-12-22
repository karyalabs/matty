//! Messaging help: how to send, format, mention, attach and use commands,
//! as the official client's help pages explain them, with this platform's
//! own keys filled in.

use gpui_kit::{
    App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    ScrollHandle, SharedString, Styled as _, Window, div,
};

use crate::actions::{format_keys, shortcut_for};
use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    button::{Button, ButtonVariant},
    dialog::{DialogHandle, dialog, dialog_description, dialog_popup, dialog_title},
    markdown::markdown,
    scroll_area::ScrollArea,
    theme::UiTheme,
    toggle_group::{ToggleGroup, ToggleGroupItem},
};

gpui_kit::actions!(
    matty,
    [
        /// Explain sending, formatting, mentions, files and commands. (MM)
        ShowMessagingHelp,
    ]
);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Messaging,
    Formatting,
    Mentions,
    Files,
    Commands,
    /// What Matty adds over Mattermost (#1701), and where to find it.
    Matty,
}

impl Page {
    const ALL: [Page; 6] = [
        Page::Messaging,
        Page::Formatting,
        Page::Mentions,
        Page::Files,
        Page::Commands,
        Page::Matty,
    ];

    fn key(self) -> &'static str {
        match self {
            Page::Messaging => "messaging",
            Page::Formatting => "formatting",
            Page::Mentions => "mentions",
            Page::Files => "files",
            Page::Commands => "commands",
            Page::Matty => "matty",
        }
    }

    fn label(self) -> SharedString {
        match self {
            Page::Messaging => t!("help-page-messaging"),
            Page::Formatting => t!("help-page-formatting"),
            Page::Mentions => t!("help-page-mentions"),
            Page::Files => t!("help-page-files"),
            Page::Commands => t!("help-page-commands"),
            Page::Matty => t!("help-page-matty"),
        }
    }

    /// The page's Markdown, with the keys this platform uses.
    fn text(self) -> SharedString {
        let key = |label: &str| {
            shortcut_for(label)
                .map(|keys| keys.to_string())
                .unwrap_or_default()
        };
        match self {
            Page::Messaging => t!(
                "help-messaging",
                send = format_keys("cmd-enter", "ctrl-enter").to_string(),
                edit = key("Edit last message"), // i18n-ignore: keymap row label
            ),
            Page::Formatting => t!(
                "help-formatting",
                bar = key("Formatting bar"), // i18n-ignore: keymap row label
                bold = key("Bold"),          // i18n-ignore: keymap row label
                italic = key("Italic"),      // i18n-ignore: keymap row label
                preview = key("Preview message"), // i18n-ignore: keymap row label
            ),
            Page::Mentions => t!("help-mentions"),
            Page::Files => t!("help-files", upload = key("Upload files")),
            Page::Commands => t!("help-commands"),
            Page::Matty => t!(
                "help-matty",
                palette = key("Command palette"), // i18n-ignore: keymap row label
            ),
        }
    }
}

pub struct MessagingHelpView {
    handle: DialogHandle,
    page: Page,
    /// The page's scroll position, back at the top for each page.
    scroll: ScrollHandle,
}

impl Default for MessagingHelpView {
    fn default() -> Self {
        Self::new()
    }
}

impl MessagingHelpView {
    pub fn new() -> Self {
        Self {
            handle: DialogHandle::new(false),
            page: Page::default(),
            scroll: ScrollHandle::new(),
        }
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    pub fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.scroll = ScrollHandle::new();
        self.handle.open(window, cx);
        cx.notify();
    }
}

/// The dialog that shows `help`, for each window that has one.
pub(crate) fn help_dialog(
    help: &Entity<MessagingHelpView>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let handle = help.read(cx).handle().clone();
    let popup = dialog_popup("messaging-help.popup", t!("help-label"), cx)
        .max_w(UiTheme::read(cx).space(180.))
        .child(help.clone());
    dialog("messaging-help", &handle, popup, window, cx)
}

impl Render for MessagingHelpView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let view = cx.weak_entity();
        let pages = Page::ALL.into_iter().fold(
            ToggleGroup::new("messaging-help.pages")
                .aria_label(t!("help-pages"))
                .segmented(true)
                .value([SharedString::from(self.page.key())]),
            |group, page| {
                group.item(
                    ToggleGroupItem::new(
                        SharedString::from(format!("messaging-help.page.{}", page.key())),
                        page.key(),
                    )
                    .child(page.label()),
                )
            },
        );
        let pages = pages.on_change(move |next, _, cx| {
            let Some(page) = next.first().and_then(|value| {
                Page::ALL
                    .into_iter()
                    .find(|page| page.key() == value.as_ref())
            }) else {
                return;
            };
            view.update(cx, |this, cx| {
                this.page = page;
                this.scroll = ScrollHandle::new();
                cx.notify();
            })
            .ok();
        });
        div()
            .flex()
            .flex_col()
            .gap(theme.space(3.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.))
                    .child(dialog_title("messaging-help.title", cx).child(t!("help-title")))
                    .child(
                        dialog_description("messaging-help.description", cx)
                            .child(t!("help-description")),
                    ),
            )
            .child(pages)
            // A ScrollArea, as Settings' pages: a bare scrolling div draws
            // no scrollbar, so a long page gave no sign there was more.
            .child(
                div()
                    .debug_selector(|| "messaging-help.body".into())
                    .h(theme.space(110.))
                    .child(
                        ScrollArea::new("messaging-help.body")
                            .track_scroll(&self.scroll)
                            .aria_label(self.page.label())
                            .size_full()
                            .type_style(style::UI, &theme)
                            .child(markdown(
                                SharedString::from(format!("messaging-help.{}", self.page.key())),
                                self.page.text(),
                                cx,
                            )),
                    ),
            )
            .child(
                div().flex().justify_end().child(
                    Button::new("messaging-help.close")
                        .variant(ButtonVariant::Default)
                        .label(t!("help-close"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.handle.close(window, cx);
                        })),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pages are taller than the dialog. Scrolling one shows its
    /// scrollbar, as in every other scrolling pane, and dragging the thumb
    /// scrolls the page on.
    #[gpui_kit::test]
    fn a_long_page_shows_a_scrollbar_that_drags(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{Modifiers, MouseButton, point, px};
        cx.update(crate::test_support::init);
        let (view, cx) = cx.add_window_view(|_, _| {
            let mut help = MessagingHelpView::new();
            help.page = Page::Formatting;
            help
        });
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        draw(cx);
        let scrolled = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| -view.read(cx).scroll.offset().y)
        };
        let page = cx.debug_bounds("messaging-help.body").expect("the page");
        assert_eq!(scrolled(cx), px(0.));

        cx.simulate_mouse_move(page.center(), None, Modifiers::none());
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: page.center(),
            delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-8.))),
            ..Default::default()
        });
        draw(cx);
        let wheeled = scrolled(cx);
        assert!(wheeled > px(0.), "the wheel scrolls the page");

        // The thumb, near the top of the page's right edge.
        let thumb = point(page.right() - px(4.), page.top() + px(16.));
        cx.simulate_mouse_move(thumb, None, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_down(thumb, MouseButton::Left, Modifiers::none());
        let below = point(thumb.x, thumb.y + px(120.));
        cx.simulate_mouse_move(below, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(below, MouseButton::Left, Modifiers::none());
        draw(cx);
        assert!(
            scrolled(cx) > wheeled + px(40.),
            "dragging the thumb scrolled the page on"
        );
    }

    #[test]
    fn every_page_has_text_and_keys_filled_in() {
        for page in Page::ALL {
            let text = page.text();
            assert!(!text.is_empty(), "{page:?}");
            assert!(!text.contains('{'), "{page:?} left a placeable: {text}");
        }
        assert!(Page::Formatting.text().contains("**bold**"));
    }
}
