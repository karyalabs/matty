//! Clicking a sidebar channel puts focus in the composer, so Alt+Shift+Up
//! and Down keep walking unread channels after a click, and only move a row
//! when the list was reached from the keyboard (#505).

use crate::common::{self, Drive};
use gpui_kit::{MouseButton, VisualTestContext};

/// The sidebar row named `name`; the open one is "name, current destination".
fn row(cx: &mut VisualTestContext, name: &str) -> gpui_kit::test::ElementSnapshot {
    let open = format!("{name}, current destination");
    let row = cx.find(name).or_else(|| cx.find(&open));
    row.unwrap_or_else(|| panic!("no row {name}: {:?}", cx.labels()))
}

fn row_top(cx: &mut VisualTestContext, name: &str) -> gpui_kit::Pixels {
    row(cx, name).bounds().origin.y
}

fn is_open(cx: &mut VisualTestContext, name: &str) -> bool {
    row(cx, name)
        .label()
        .is_some_and(|label| label.ends_with("current destination"))
}

#[gpui_kit::test]
fn a_clicked_channel_focuses_the_composer_and_keeps_its_place(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");

    let (random, town_square) = (row_top(&mut cx, "random"), row_top(&mut cx, "town-square"));
    assert!(town_square < random, "the fixtures list town-square first");
    let center = row(&mut cx, "random").bounds().center();
    cx.mouse(center, MouseButton::Left);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    // Focus sits in a text input (the composer) and not in the sidebar.
    let contexts = cx.update(|window, _| format!("{:?}", window.context_stack()));
    let composer_focused = contexts.contains("Input") && !contexts.contains("SidebarSortable");
    assert!(composer_focused, "focus is not in the composer: {contexts}");

    // From the composer the keys walk unreads; the row stays where it was.
    cx.press("alt-shift-up");
    assert!(
        is_open(&mut cx, "town-square"),
        "the previous unread opened"
    );
    assert_eq!(row_top(&mut cx, "random"), random);
    assert_eq!(row_top(&mut cx, "town-square"), town_square);
}

/// Losing focus, as when the menu or channel that held it closes, hands it
/// back to the window, so its shortcuts (Settings, the quick switcher) keep
/// working without a click in the composer first.
#[gpui_kit::test]
fn shortcuts_keep_working_after_focus_is_lost(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    cx.update(|window, cx| window.draw(cx).clear(cx));

    cx.update(|window, cx| window.blur(cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let contexts = cx.update(|window, _| format!("{:?}", window.context_stack()));
    assert!(
        contexts.contains("MainWindow"),
        "the window did not take focus back: {contexts}"
    );

    // Cmd/Ctrl+K opens the quick switcher and its list of channels.
    let quick_switcher = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    cx.press(quick_switcher);
    let option = Some(gpui_kit::Role::ListBoxOption);
    let options = cx.seen().iter().filter(|e| e.role() == option).count();
    assert!(options > 0, "Cmd/Ctrl+K did not open the quick switcher");
}

/// A channel picked in the quick switcher opens with the caret in its
/// composer, as in the official clients, so Shift+Up right after it
/// replies to the last message: the benchmark's large-thread step pressed
/// it and Matty, with focus handed back to the window, did nothing.
#[gpui_kit::test]
fn a_switcher_pick_focuses_the_composer_for_shift_up(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    // Nothing in the window holds focus, as after launch or a closed menu.
    cx.update(|window, cx| window.blur(cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let quick_switcher = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    cx.press(quick_switcher);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.write("random");
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.press("enter");
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        is_open(&mut cx, "random"),
        "the switcher did not open random"
    );
    let contexts = cx.update(|window, _| format!("{:?}", window.context_stack()));
    assert!(
        contexts.contains("Composer"),
        "focus is not in the composer: {contexts}"
    );

    assert!(!cx.labels().iter().any(|label| label == "Reply"));
    cx.press("shift-up");
    assert!(
        cx.labels().iter().any(|label| label == "Reply"),
        "Shift+Up did not open the last message's thread"
    );
}
