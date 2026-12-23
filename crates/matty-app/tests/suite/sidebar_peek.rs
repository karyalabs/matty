//! An unread sidebar row's peek card (spec sidebar-and-full-height-window
//! §2.5) opens from the keyboard too: Space on the focused row opens it with
//! focus inside, and Escape closes it and gives focus back to the row.

use crate::common::{self, Drive};
use gpui_kit::{Modifiers, MouseButton, VisualTestContext};

/// Whether something labelled `label` is drawn, and whether it has focus.
fn drawn(cx: &mut VisualTestContext, label: &str) -> Option<bool> {
    Some(cx.find(label)?.focused() == Some(true))
}

#[gpui_kit::test]
fn space_on_an_unread_row_opens_its_card_and_escape_returns(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");

    // Tab into the list, at the open channel, and step down to the unread
    // town-square row under it.
    let reached = (0..200).any(|_| {
        cx.update(|window, cx| window.focus_next(cx));
        drawn(&mut cx, "general, current destination") == Some(true)
    });
    assert!(reached, "Tab never reached the sidebar");
    cx.press("down");
    assert_eq!(
        drawn(&mut cx, "town-square"),
        Some(true),
        "Down reaches town-square"
    );
    assert_eq!(drawn(&mut cx, "Mark read"), None, "no card yet");

    cx.press("space");
    assert!(
        drawn(&mut cx, "Mark read").is_some(),
        "Space opens the card"
    );
    assert_eq!(
        drawn(&mut cx, "town-square"),
        Some(false),
        "focus is in the card"
    );

    cx.press("escape");
    assert_eq!(drawn(&mut cx, "Mark read"), None, "Escape closes it");
    assert_eq!(
        drawn(&mut cx, "town-square"),
        Some(true),
        "focus is back on the row"
    );
}

#[gpui_kit::test]
fn no_card_opens_while_a_sidebar_menu_is_open(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    let random = cx.center("random");
    cx.mouse(random, MouseButton::Right);
    assert!(
        cx.has("Leave channel"),
        "the row menu did not open: {:?}",
        cx.labels()
    );
    let town_square = cx.center("town-square");
    cx.rest_at(town_square);
    assert_eq!(
        drawn(&mut cx, "Mark read"),
        None,
        "no card over an open menu"
    );

    // With the menu closed, the same rest opens it.
    cx.press("escape");
    cx.rest_at(town_square);
    cx.rest_at(town_square);
    assert!(
        drawn(&mut cx, "Mark read").is_some(),
        "the card opens once the menu is gone"
    );
}

#[gpui_kit::test]
fn no_card_opens_while_a_row_is_dragged(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    let (random, town_square) = (cx.center("random"), cx.center("town-square"));
    cx.simulate_mouse_down(random, MouseButton::Left, Modifiers::none());
    let step = gpui_kit::point(random.x, random.y - gpui_kit::px(10.));
    cx.simulate_mouse_move(step, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.update(|_, cx| cx.has_active_drag()),
        "the row is being dragged"
    );
    cx.simulate_mouse_move(town_square, MouseButton::Left, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(drawn(&mut cx, "Mark read"), None, "no card while dragging");
    cx.simulate_mouse_up(town_square, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}
