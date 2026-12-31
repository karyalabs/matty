//! G and then a letter go to a place (#2136), and every other G is typed
//! where it is without the go-to keys. GPUI holds the first key of a pair
//! back, so these look at what the text fields hold after each key.
//! `keymap_reach.rs` presses each pair from each place focus rests.

use crate::common::{self, Drive, click};
use std::time::Duration;

use gpui_kit::{TestAppContext, VisualTestContext};

/// The main window, with the go-to keys on or off and focus on the window
/// itself, as after a click on a header button.
fn open(on: bool, cx: &mut TestAppContext) -> VisualTestContext {
    let (_, mut cx) = common::active_view(cx, "1");
    cx.settle();
    turn(on, &mut cx);
    rest(&mut cx);
    cx
}

/// As the switch in Settings > Keyboard does, in the open window.
fn turn(on: bool, cx: &mut VisualTestContext) {
    cx.update(|_, cx| matty_app::settings::change(cx, |settings| settings.go_to_keys = on));
    cx.redraw();
}

fn rest(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.blur(cx));
    cx.redraw();
    assert!(!cx.in_text_field());
}

fn waiting(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.has_pending_keystrokes())
}

/// What the field with the caret holds.
#[track_caller]
fn typed(cx: &mut VisualTestContext) -> String {
    assert!(cx.in_text_field(), "the caret is in a field");
    let seen = cx.seen();
    let mut focused = seen
        .iter()
        .filter(|element| matches!(element.try_focused(), Ok(Some(true))));
    let value = focused.find_map(|element| element.value());
    value.unwrap_or_default().to_owned()
}

/// Presses `text` one key at a time in the field with the caret: each
/// letter is there at once.
#[track_caller]
fn types_at_once(text: &str, cx: &mut VisualTestContext) {
    let before = typed(cx);
    for (index, letter) in text.char_indices() {
        cx.press(&letter.to_string());
        let wanted = format!("{before}{}", &text[..=index]);
        assert!(!waiting(cx), "a letter was held back at {wanted:?}");
        assert_eq!(typed(cx), wanted);
    }
}

/// Every pair in a row, as a word.
const PAIRS: &str = "gtgdgmgsgugg";

#[gpui_kit::test]
fn each_pair_goes_to_its_place(cx: &mut TestAppContext) {
    let mut cx = open(true, cx);
    cx.press("g");
    assert!(waiting(&mut cx));
    cx.press_and_settle("t");
    assert_eq!(cx.open_row(), "Threads");
    // Straight on from there.
    cx.press_and_settle("g d");
    assert_eq!(cx.open_row(), "Drafts");
    for (keys, mentions, saved) in [
        ("g m", true, false),
        ("g s", false, true),
        // All unreads, which has no button there.
        ("g u", false, false),
    ] {
        cx.press_and_settle(keys);
        assert!(cx.has("Expand"), "{keys} opens the right pane");
        assert_eq!(cx.pressed("Recent mentions"), Some(mentions), "{keys}");
        assert_eq!(cx.pressed("Saved messages"), Some(saved), "{keys}");
        assert_eq!(cx.message(), "", "{keys} typed nothing");
    }
}

#[gpui_kit::test]
fn off_as_at_first_g_is_typed_at_once(cx: &mut TestAppContext) {
    let (_, mut cx) = common::active_view(cx, "1");
    cx.settle();
    rest(&mut cx);
    let open = cx.open_row();
    cx.press("g");
    assert!(!waiting(&mut cx));
    cx.redraw();
    assert_eq!(cx.message(), "g");
    types_at_once(PAIRS, &mut cx);
    assert_eq!(cx.open_row(), open);
}

/// The switch works in the open window, without a restart.
#[gpui_kit::test]
fn the_switch_takes_effect_at_once(cx: &mut TestAppContext) {
    let mut cx = open(false, cx);
    turn(true, &mut cx);
    cx.press_and_settle("g t");
    assert_eq!(cx.open_row(), "Threads");
    click(&mut cx, "general");
    turn(false, &mut cx);
    rest(&mut cx);
    cx.press("g");
    cx.redraw();
    assert_eq!(cx.message(), "g");
    cx.press_and_settle("t");
    assert_eq!(cx.message(), "gt");
    assert_eq!(cx.open_row(), "general");
}

#[gpui_kit::test]
fn a_text_field_gets_every_letter_at_once(cx: &mut TestAppContext) {
    let mut cx = open(true, cx);
    cx.dispatch_action(matty_app::actions::FocusComposer);
    cx.redraw();
    types_at_once(PAIRS, &mut cx);

    // The quick switcher.
    cx.press_and_settle("secondary-k");
    types_at_once(PAIRS, &mut cx);
    cx.press_and_settle("escape");

    // Search, in the right pane.
    cx.press_and_settle("secondary-shift-f");
    types_at_once(PAIRS, &mut cx);

    // The filter over saved messages, in the right pane.
    rest(&mut cx);
    cx.press_and_settle("g s");
    let filter = cx.seen().into_iter();
    let mut filter = filter.filter(|element| element.placeholder() == Some("Type to filter"));
    let at = filter.next().unwrap().bounds().center();
    cx.click_at(at);
    types_at_once(PAIRS, &mut cx);

    // The New message dialog.
    cx.press_and_settle("secondary-shift-k");
    cx.click_last("Search people");
    types_at_once(PAIRS, &mut cx);
}

/// Typing with focus on the window goes to the composer, whichever letters
/// it starts with.
#[gpui_kit::test]
fn a_g_that_goes_nowhere_is_typed(cx: &mut TestAppContext) {
    let mut cx = open(true, cx);
    for (keys, typed) in [
        ("g x", "gx"),
        ("g g", "gg"),
        ("g o o d", "good"),
        ("g space o", "g o"),
        // Never twice, nor lost, with a shifted letter.
        ("g shift-t", "gT"),
        ("e g g", "egg"),
    ] {
        cx.press(keys);
        cx.redraw();
        assert!(!waiting(&mut cx), "{keys}");
        assert_eq!(cx.message(), typed, "{keys}");
        assert!(cx.in_text_field(), "{keys}: the caret follows");
        cx.press("secondary-a backspace");
        rest(&mut cx);
        assert_eq!(cx.message(), "");
    }
}

/// A G and nothing after it is typed once the wait is over.
#[gpui_kit::test]
fn a_g_alone_is_typed_after_a_moment(cx: &mut TestAppContext) {
    let mut cx = open(true, cx);
    cx.press("g");
    cx.redraw();
    assert_eq!(cx.message(), "");
    cx.executor().advance_clock(Duration::from_millis(1100));
    cx.redraw();
    assert_eq!(cx.message(), "g");
    types_at_once("t", &mut cx);
}

#[gpui_kit::test]
fn backspace_and_escape_take_a_waiting_g_back(cx: &mut TestAppContext) {
    let mut cx = open(true, cx);
    for keys in ["g backspace", "g escape"] {
        cx.press_and_settle(keys);
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.redraw();
        assert_eq!(cx.message(), "", "{keys}");
        rest(&mut cx);
    }
}

/// A shortcut after a G still runs, and the G is typed as without the
/// go-to keys.
#[gpui_kit::test]
fn a_shortcut_after_a_g_runs(cx: &mut TestAppContext) {
    let mut cx = open(true, cx);
    cx.press_and_settle("g secondary-shift-m");
    assert!(cx.has("Recent mentions"));
    assert_eq!(cx.message(), "g");
}

/// In a thread's pane typing goes to the reply, and so does a G there.
#[gpui_kit::test]
fn typing_in_a_thread_pane_goes_to_the_reply(cx: &mut TestAppContext) {
    for on in [false, true] {
        let mut cx = open(on, cx);
        cx.dispatch_action(matty_app::actions::FocusComposer);
        cx.redraw();
        cx.press_and_settle("shift-up");
        assert!(cx.in_text_field());
        cx.press("g t");
        cx.redraw();
        assert_eq!(typed(&mut cx), "gt");
        assert_eq!(cx.message(), "", "not the channel's box");
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

/// A menu finds its row by the letters typed: G is a letter there.
#[gpui_kit::test]
fn a_menu_keeps_its_letters(cx: &mut TestAppContext) {
    let mut cx = open(true, cx);
    let open = cx.open_row();
    cx.right_click_last("random");
    cx.settle();
    cx.press("g");
    assert!(!waiting(&mut cx));
    cx.press_and_settle("t");
    assert_eq!(cx.open_row(), open);
}
