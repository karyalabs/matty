//! What the window tests share: the main window over the preview fixtures,
//! and what it draws.
#![allow(dead_code, clippy::unwrap_used)]

use std::time::Duration;

use gpui_kit::test::ElementSnapshot;
use gpui_kit::{
    AnyView, IntoElement, Modifiers, MouseButton, Pixels, Point, Render, TestAppContext,
    VisualTestContext,
};
use matty_app::actions::Platform;

/// The window's root: the view alone.
pub struct Root(pub AnyView);

impl Render for Root {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        self.0.clone()
    }
}

/// The main window over the fixtures `preview` names (`MATTY_PREVIEW`).
/// Preview mode is set once per process, so the tests of a file share one.
pub fn main_window(cx: &mut TestAppContext, preview: &str) -> VisualTestContext {
    matty_app::preview::set(preview.into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    VisualTestContext::from_window(window.into(), cx)
}

/// The accessible name of everything drawn, and its middle.
pub fn placed(cx: &mut VisualTestContext) -> Vec<(String, Point<Pixels>)> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .iter()
            .filter_map(|element| {
                let label = element.label()?.to_string();
                Some((label, element.bounds().center()))
            })
            .collect()
    })
}

/// The accessible name of everything drawn, in paint order.
pub fn labels(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .filter_map(|element| element.label().map(|label| label.to_string()))
            .collect()
    })
}

/// Lets timers and animations run out, then draws.
pub fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.executor().advance_clock(Duration::from_millis(400));
    }
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

pub fn click_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    settle(cx);
}

/// What drew first as `label`, without drawing again.
pub fn find(cx: &mut VisualTestContext, label: &str) -> Option<ElementSnapshot> {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .find(|element| element.label() == Some(label))
    })
}

/// What the composer holds.
pub fn message(cx: &mut VisualTestContext) -> String {
    find(cx, "Message")
        .and_then(|composer| composer.value().map(|value| value.to_string()))
        .unwrap_or_default()
}

pub fn in_text_field(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| {
        window
            .context_stack()
            .iter()
            .any(|context| context.contains("Input"))
    })
}

/// Cmd on macOS, Ctrl elsewhere.
pub fn primary(key: &str) -> String {
    match Platform::current() {
        Platform::MacOs => format!("cmd-{key}"),
        Platform::Other => format!("ctrl-{key}"),
    }
}

pub fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// Where the last control named `name` drew.
pub fn middle(cx: &mut VisualTestContext, name: &str) -> Point<Pixels> {
    let drawn = placed(cx);
    drawn
        .iter()
        .rev()
        .find(|(label, _)| label == name)
        .map(|(_, at)| *at)
        .unwrap_or_else(|| {
            let names: Vec<_> = drawn.iter().map(|(label, _)| label).collect();
            panic!("{name} did not draw: {names:?}")
        })
}

pub fn drew(cx: &mut VisualTestContext, name: &str) -> bool {
    placed(cx).iter().any(|(label, _)| label == name)
}

pub fn has(cx: &mut VisualTestContext, label: &str) -> bool {
    labels(cx).iter().any(|drawn| drawn == label)
}

/// The sidebar row marked open.
pub fn open_row(cx: &mut VisualTestContext) -> String {
    labels(cx)
        .into_iter()
        .find_map(|label| {
            label
                .strip_suffix(", current destination")
                .map(str::to_owned)
        })
        .unwrap_or_default()
}
