//! A long message the reader expanded stays expanded when they leave its
//! channel and come back, and its Show more button takes the whole row.
#![allow(clippy::unwrap_used)]

use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{AnyView, IntoElement, Modifiers, MouseButton, Render, VisualTestContext};

struct Root(AnyView);

impl Render for Root {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        self.0.clone()
    }
}

/// The bounds of the first element whose accessible label starts with
/// `label`, as drawn.
fn find(cx: &mut VisualTestContext, label: &str) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .find(|element| element.label().is_some_and(|l| l.starts_with(label)))
            .map(|element| element.bounds())
    })
}

fn click(cx: &mut VisualTestContext, label: &str) {
    let center = find(cx, label)
        .unwrap_or_else(|| panic!("no element labelled {label}"))
        .center();
    cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

#[gpui_kit::test]
fn an_expanded_message_stays_expanded_across_a_channel_switch(cx: &mut gpui_kit::TestAppContext) {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();

    // #gpui's last message, Lena's notes, is collapsed behind Show more.
    click(&mut cx, "gpui");
    let toggle = find(&mut cx, "Show more").expect("the long message is collapsed");
    // The whole row under the message takes the click, not a small link.
    assert!(toggle.size.height >= gpui_kit::px(32.), "{toggle:?}");
    assert!(toggle.size.width >= gpui_kit::px(300.), "{toggle:?}");
    click(&mut cx, "Show more");
    assert!(
        find(&mut cx, "Show less").is_some(),
        "Show more expanded it"
    );

    // Away and back: still expanded.
    click(&mut cx, "general");
    click(&mut cx, "gpui");
    assert!(
        find(&mut cx, "Show less").is_some(),
        "the message collapsed again after a channel switch"
    );
}
