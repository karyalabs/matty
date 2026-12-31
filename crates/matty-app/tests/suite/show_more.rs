//! A long message the reader expanded stays expanded when they leave its
//! channel and come back, and its Show more button takes the whole row.

use crate::common::{self, Drive};

#[gpui_kit::test]
fn an_expanded_message_stays_expanded_across_a_channel_switch(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");

    // #gpui's last message, Lena's notes, is collapsed behind Show more.
    cx.click_starting("gpui");
    // The long message is collapsed.
    let toggle = cx.place_of("Show more", |label| label.starts_with("Show more"));
    // The whole row under the message takes the click, not a small link.
    assert!(toggle.size.height >= gpui_kit::px(32.), "{toggle:?}");
    assert!(toggle.size.width >= gpui_kit::px(300.), "{toggle:?}");
    cx.click_starting("Show more");
    assert!(cx.has("Show less"), "Show more expanded it");

    // Away and back: still expanded.
    cx.click_starting("general");
    cx.click_starting("gpui");
    assert!(
        cx.has("Show less"),
        "the message collapsed again after a channel switch"
    );
}
