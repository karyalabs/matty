//! Keys that move through the transcript: Go to my last message (#1553)
//! and Jump to new messages (#1554), pressed where a user has focus.

use crate::common::{self, Drive};
use gpui_kit::{MouseButton, Pixels, VisualTestContext, px};

fn open(cx: &mut gpui_kit::TestAppContext) -> VisualTestContext {
    let cx = common::main_window(cx, "activity");
    cx.run_until_parked();
    cx
}

/// Wheels the transcript back to the channel's first message.
fn scroll_to_top(cx: &mut VisualTestContext) {
    for _ in 0..30 {
        cx.wheel_back();
    }
    // The channel's intro, above its first message.
    assert!(cx.labels().iter().any(|label| label == "Add members"));
}

#[gpui_kit::test]
fn go_to_my_last_message_scrolls_to_it(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open(cx);
    scroll_to_top(&mut cx);
    // Only the account button in the sidebar shows Arya.
    let mine = |cx: &mut VisualTestContext| {
        cx.labels()
            .iter()
            .filter(|label| *label == "Arya, online")
            .count()
    };
    assert_eq!(mine(&mut cx), 1);
    assert!(!cx.has("Back to where you were"));

    cx.press("secondary-shift-g");
    assert!(mine(&mut cx) > 1, "{:?}", cx.labels());
    assert!(!cx.has("Add members"));
    assert!(cx.has("Back to where you were"));
}

#[gpui_kit::test]
fn jump_to_new_messages_goes_back_to_the_line(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open(cx);
    // The channel opens at its "New messages" line.
    let at_line = cx.labels();
    assert!(at_line.iter().any(|label| label == "Copy code"));
    scroll_to_top(&mut cx);
    assert!(!cx.has("Copy code"));

    cx.press("secondary-alt-u");
    assert!(cx.has("Copy code"));
    assert!(!cx.has("Add members"));

    // Back, with the pointer, returns to the first message.
    cx.click("Back to where you were");
    assert!(!cx.has("Copy code"));
    assert!(!cx.has("Back to where you were"));
}

/// Clicking the open channel's row again keeps the transcript where the
/// reader left it, as in Mattermost, rather than building it anew at the
/// "New messages" line.
#[gpui_kit::test]
fn clicking_the_open_channel_keeps_the_readers_place(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open(cx);
    scroll_to_top(&mut cx);
    let open = cx.label_ending(", current destination").unwrap();
    cx.click(&open);
    assert!(cx.has("Add members"), "{:?}", cx.labels());
    assert!(!cx.has("Copy code"));
}

/// The space between the transcript's lowest labelled element and the
/// composer.
fn gap_above_composer(cx: &mut VisualTestContext) -> Pixels {
    let composers = cx.all("Message");
    let tops = composers.iter().map(|composer| composer.bounds().top());
    let composer = tops.fold(px(f32::MAX), Pixels::min);
    let mut seen = cx.seen();
    seen.retain(|element| element.label().is_some());
    let transcript = seen
        .iter()
        .map(|element| element.bounds())
        .filter(|bounds| {
            bounds.left() > px(260.) && bounds.top() > px(60.) && bounds.bottom() <= composer
        });
    let lowest = transcript.map(|bounds| bounds.bottom());
    composer - lowest.fold(px(0.), Pixels::max)
}

/// A channel too short to fill the view sits right above the composer, as
/// in Mattermost, from the first frame it shows; a long one opens where it
/// did.
#[gpui_kit::test]
fn a_short_channel_sits_above_the_composer(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open(cx);
    let long = gap_above_composer(&mut cx);
    assert!(long < px(120.), "a long channel: {long:?}");
    let sidebar = px(240.);
    let row = cx.seen().into_iter().find(|element| {
        let label = element.label().unwrap_or_default();
        element.bounds().left() < sidebar && label.starts_with("Jonas Weber")
    });
    cx.mouse(row.unwrap().bounds().center(), MouseButton::Left);
    assert!(cx.has("Set a header"), "{:?}", cx.labels());
    let short = gap_above_composer(&mut cx);
    assert!(short < px(120.), "a short channel: {short:?}");
}
