//! Keys that move through the transcript: Go to my last message (#1553)
//! and Jump to new messages (#1554), pressed where a user has focus.
#![allow(clippy::unwrap_used)]

use gpui_kit::{AnyView, IntoElement, Render, VisualTestContext};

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

fn labels(cx: &mut VisualTestContext) -> Vec<String> {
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

fn open(cx: &mut gpui_kit::TestAppContext) -> VisualTestContext {
    matty_app::preview::set("activity".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    cx
}

/// Wheels the transcript back to the channel's first message.
fn scroll_to_top(cx: &mut VisualTestContext) {
    let transcript = cx.update(|window, _| {
        let size = window.viewport_size();
        gpui_kit::point(size.width * 0.6, size.height * 0.5)
    });
    for _ in 0..30 {
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: transcript,
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                gpui_kit::px(0.),
                gpui_kit::px(300.),
            )),
            ..Default::default()
        });
        cx.run_until_parked();
    }
    // The channel's intro, above its first message.
    assert!(labels(cx).iter().any(|label| label == "Add members"));
}

fn has(cx: &mut VisualTestContext, wanted: &str) -> bool {
    labels(cx).iter().any(|label| label == wanted)
}

#[gpui_kit::test]
fn go_to_my_last_message_scrolls_to_it(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open(cx);
    scroll_to_top(&mut cx);
    // Only the account button in the sidebar shows Arya.
    let mine = |cx: &mut VisualTestContext| {
        labels(cx)
            .iter()
            .filter(|label| *label == "Arya, online")
            .count()
    };
    assert_eq!(mine(&mut cx), 1);
    assert!(!has(&mut cx, "Back to where you were"));

    cx.simulate_keystrokes("secondary-shift-g");
    cx.run_until_parked();
    assert!(mine(&mut cx) > 1, "{:?}", labels(&mut cx));
    assert!(!has(&mut cx, "Add members"));
    assert!(has(&mut cx, "Back to where you were"));
}

#[gpui_kit::test]
fn jump_to_new_messages_goes_back_to_the_line(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open(cx);
    // The channel opens at its "New messages" line.
    let at_line = labels(&mut cx);
    assert!(at_line.iter().any(|label| label == "Copy code"));
    scroll_to_top(&mut cx);
    assert!(!has(&mut cx, "Copy code"));

    cx.simulate_keystrokes("secondary-alt-u");
    cx.run_until_parked();
    assert!(has(&mut cx, "Copy code"));
    assert!(!has(&mut cx, "Add members"));

    // Back, with the pointer, returns to the first message.
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let back = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .find(|element| {
                element
                    .label()
                    .is_some_and(|l| l == "Back to where you were")
            })
            .unwrap()
            .bounds()
            .center()
    });
    cx.simulate_click(back, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert!(!has(&mut cx, "Copy code"));
    assert!(!has(&mut cx, "Back to where you were"));
}

/// Clicking the open channel's row again keeps the transcript where the
/// reader left it, as in Mattermost, rather than building it anew at the
/// "New messages" line.
#[gpui_kit::test]
fn clicking_the_open_channel_keeps_the_readers_place(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open(cx);
    scroll_to_top(&mut cx);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let row = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .find(|element| {
                element
                    .label()
                    .is_some_and(|l| l.ends_with(", current destination"))
            })
            .unwrap()
            .bounds()
            .center()
    });
    cx.simulate_click(row, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert!(has(&mut cx, "Add members"), "{:?}", labels(&mut cx));
    assert!(!has(&mut cx, "Copy code"));
}

/// The space between the transcript's lowest labelled element and the
/// composer.
fn gap_above_composer(cx: &mut VisualTestContext) -> gpui_kit::Pixels {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        let elements: Vec<_> = window
            .elements()
            .into_iter()
            .filter_map(|element| Some((element.label()?.to_string(), element.bounds())))
            .collect();
        let composer = elements
            .iter()
            .filter(|(label, _)| label == "Message")
            .map(|(_, bounds)| bounds.top())
            .fold(gpui_kit::px(f32::MAX), gpui_kit::Pixels::min);
        let lowest = elements
            .iter()
            .map(|(_, bounds)| *bounds)
            .filter(|bounds| {
                bounds.left() > gpui_kit::px(260.)
                    && bounds.top() > gpui_kit::px(60.)
                    && bounds.bottom() <= composer
            })
            .map(|bounds| bounds.bottom())
            .fold(gpui_kit::px(0.), gpui_kit::Pixels::max);
        composer - lowest
    })
}

/// A channel too short to fill the view sits right above the composer, as
/// in Mattermost, from the first frame it shows; a long one opens where it
/// did.
#[gpui_kit::test]
fn a_short_channel_sits_above_the_composer(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open(cx);
    let long = gap_above_composer(&mut cx);
    assert!(long < gpui_kit::px(120.), "a long channel: {long:?}");
    let row = cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .find(|element| {
                element.bounds().left() < gpui_kit::px(240.)
                    && element
                        .label()
                        .is_some_and(|l| l.starts_with("Jonas Weber"))
            })
            .unwrap()
            .bounds()
            .center()
    });
    cx.simulate_click(row, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert!(has(&mut cx, "Set a header"), "{:?}", labels(&mut cx));
    let short = gap_above_composer(&mut cx);
    assert!(short < gpui_kit::px(120.), "a short channel: {short:?}");
}
