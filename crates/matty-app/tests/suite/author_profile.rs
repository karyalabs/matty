//! A post's author name opens the same profile card as its avatar (#212):
//! a click pins it open, and a click elsewhere closes it.

use crate::common::{self, Drive};

/// What a profile card shows while it is open.
const CARD: &str = "View profile";

#[gpui_kit::test]
fn the_author_name_opens_the_profile_card(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    // The newest post in #general is Lena Fischer's.
    let name = "Lena Fischer";
    assert!(!cx.has(CARD));

    cx.click_last(name);
    assert!(cx.has(CARD), "a click on the name opens the card");

    // A click elsewhere closes it.
    cx.click_last("Message");
    assert!(!cx.has(CARD), "a click elsewhere closes it");
}
