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

/// Presses `text` one key at a time in the focused field labelled `field`:
/// each letter is there at once.
#[track_caller]
fn types_at_once(field: &str, text: &str, cx: &mut VisualTestContext) {
    assert!(cx.in_text_field(), "the caret is in {field}");
    let before = cx.value(field).unwrap_or_default();
    for (index, letter) in text.char_indices() {
        cx.press(&letter.to_string());
        let typed = format!("{before}{}", &text[..=index]);
        assert!(!waiting(cx), "{field} held a letter back at {typed:?}");
        assert_eq!(cx.value(field).as_deref(), Some(typed.as_str()));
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
    for (keys, title) in [
        ("g m", "Recent mentions"),
        ("g s", "Saved messages"),
        ("g u", "All unreads"),
    ] {
        cx.press_and_settle(keys);
        assert!(cx.has(title), "{keys}: {:?}", cx.labels());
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
    types_at_once("Message", PAIRS, &mut cx);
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
    types_at_once("Message", PAIRS, &mut cx);

    // The quick switcher.
    cx.press_and_settle("secondary-k");
    let field = focused_field(&mut cx);
    types_at_once(&field, PAIRS, &mut cx);
    cx.press_and_settle("escape");

    // Search, in the right pane.
    cx.press_and_settle("secondary-shift-f");
    let field = focused_field(&mut cx);
    types_at_once(&field, PAIRS, &mut cx);

    // The filter over saved messages, in the right pane.
    rest(&mut cx);
    cx.press_and_settle("g s");
    click(&mut cx, "Filter saved messages");
    let field = focused_field(&mut cx);
    types_at_once(&field, PAIRS, &mut cx);

    // A dialog's field.
    cx.press_and_settle("secondary-shift-n");
    let field = focused_field(&mut cx);
    types_at_once(&field, PAIRS, &mut cx);
}

/// The label of the field the caret is in.
fn focused_field(cx: &mut VisualTestContext) -> String {
    let seen = cx.seen();
    let field = seen.iter().find(|element| element.is_focused());
    let field = field.and_then(|element| element.label());
    field.expect("a field has the caret").to_owned()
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
    types_at_once("Message", "t", &mut cx);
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
        let reply = focused_field(&mut cx);
        assert_eq!(cx.value(&reply).as_deref(), Some("gt"));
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
