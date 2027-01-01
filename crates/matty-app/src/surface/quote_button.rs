//! The button that comes up beside words selected in a message and quotes
//! them in the box below, as Mattermost's does.

use gpui_icons::LucideIcon;
use gpui_kit::{
    AnyElement, App, ClickEvent, DispatchPhase, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, Point, ScrollEvent, SharedString, Styled as _, Window, anchored,
    canvas, deferred, div, point, px,
};

use crate::style::{metrics, muted_icon, scaled};
use crate::t;
use crate::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::ui::theme::UiTheme;

/// What the button would quote.
pub(crate) struct Offer {
    pub post: SharedString,
    pub text: String,
    /// Where the pointer let go of the selection.
    pub at: Point<Pixels>,
}

/// Calls `on_scroll` as the pointer scrolls anything drawn after this.
/// What scrolls may keep the event from whatever is drawn after it.
pub(crate) fn scrolls(
    on_scroll: impl Fn((), &mut Window, &mut App) + 'static,
) -> impl gpui_kit::IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    on_scroll((), window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// The button for `offer`, under the pointer. A press outside it calls
/// `on_dismiss`.
pub(crate) fn button(
    offer: &Offer,
    on_quote: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_dismiss: impl Fn((), &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = UiTheme::read(cx);
    // Clear of the line the selection ends on.
    let under = scaled(theme, 14.);
    deferred(
        anchored()
            .position(point(offer.at.x, offer.at.y + under))
            .snap_to_window_with_margin(px(8.))
            .child(
                div()
                    .id("quote-selection")
                    .occlude()
                    .rounded_md()
                    .shadow_md()
                    .bg(theme.colors.background)
                    .on_mouse_down_out(move |_, window, cx| on_dismiss((), window, cx))
                    .child(
                        Button::new("quote-selection.button")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .aria_label(t!("chan-quote-selection"))
                            .child(muted_icon(
                                LucideIcon::TextQuote,
                                metrics::ICON_SMALL,
                                theme,
                            ))
                            .child(t!("chan-quote"))
                            .on_click(on_quote),
                    ),
            ),
    )
    .with_priority(1)
    .into_any_element()
}
