//! The window with the mouse unplugged (docs/journeys/m1-alpha.md §2):
//! every key lands somewhere, and leaving a pane, a dialog or a picker puts
//! the keys back where they were.

use crate::common::{self, Drive};
use gpui_kit::{KeyUpEvent, Keystroke, TestAppContext, VisualTestContext, px, size};
use matty_app::actions;

fn open(cx: &mut TestAppContext) -> VisualTestContext {
    let (_, mut cx) = common::active_view(cx, "1");
    cx.settle();
    cx.press_and_settle("secondary-shift-l");
    assert!(cx.in_text_field(), "the caret is in the composer");
    cx
}

fn in_pane(cx: &mut VisualTestContext) -> bool {
    let stack = cx.update(|window, _| window.context_stack());
    stack
        .iter()
        .any(|context| context.contains(actions::RIGHT_PANE))
}

/// Opens Search, whose field takes focus on a frame a test window never
/// asks for.
fn open_search(cx: &mut VisualTestContext) {
    cx.press_and_settle("secondary-shift-f");
    cx.click("Search messages");
    cx.settle();
    assert!(in_pane(cx) && cx.in_text_field(), "in the search field");
}

/// The dialog that asks before a message is deleted is open.
fn asks_to_delete(cx: &mut VisualTestContext) -> bool {
    cx.has("Cancel") && cx.has("Delete")
}

/// Escape on the question about a picked message goes back to the message,
/// whose keys work again.
#[gpui_kit::test]
fn escape_from_the_delete_question_goes_back_to_the_message(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.press_and_settle("shift-tab");
    cx.press_and_settle("delete");
    assert!(asks_to_delete(&mut cx));
    cx.press_and_settle("escape");
    assert!(!asks_to_delete(&mut cx));
    cx.press_and_settle("delete");
    assert!(asks_to_delete(&mut cx), "the message still takes keys");
}

/// Escape in a thread leaves the picked reply first, for the reply box, and
/// the thread stays open.
#[gpui_kit::test]
fn escape_on_a_picked_reply_goes_back_to_the_reply_box(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.press_and_settle("shift-tab");
    cx.press_and_settle("r");
    cx.write_and_settle("on it");
    cx.press_and_settle("enter");
    cx.press_and_settle("shift-tab");
    assert!(in_pane(&mut cx) && !cx.in_text_field(), "a reply is picked");
    cx.press_and_settle("escape");
    assert!(
        in_pane(&mut cx) && cx.in_text_field(),
        "Escape goes back to the reply box"
    );
    cx.press_and_settle("escape");
    assert!(!cx.has("Expand"), "the next Escape closes the thread");
}

/// Closing the right pane from inside it puts the caret back in the
/// channel's composer, where Up edits and Shift+Tab picks a message.
#[gpui_kit::test]
fn closing_the_right_pane_goes_back_to_the_composer(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    for close in ["escape", "secondary-."] {
        open_search(&mut cx);
        cx.press_and_settle(close);
        assert!(!cx.has("Expand"), "{close} closes the pane");
        assert!(
            cx.in_text_field() && !in_pane(&mut cx),
            "{close} leaves the caret in the composer"
        );
    }
}

/// Closing a thread opened from a picked message goes back to the message.
#[gpui_kit::test]
fn closing_a_thread_goes_back_to_the_message_it_was_opened_from(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.press_and_settle("shift-tab");
    cx.press_and_settle("r");
    assert!(in_pane(&mut cx) && cx.in_text_field());
    cx.press_and_settle("escape");
    assert!(!cx.has("Expand"), "the thread closed");
    assert!(!cx.in_text_field(), "the message has the keys");
    cx.press_and_settle("delete");
    assert!(asks_to_delete(&mut cx));
}

/// Leaving the emoji picker of a picked message, with a reaction or
/// without, goes back to that message.
#[gpui_kit::test]
fn the_reaction_picker_goes_back_to_the_message(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    for leave in ["escape", "enter"] {
        cx.press_and_settle("secondary-shift-l");
        cx.press_and_settle("shift-tab");
        cx.press_and_settle("+");
        assert!(cx.has("Search emoji"), "the picker opened");
        cx.press_and_settle(leave);
        assert!(!cx.has("Search emoji"), "{leave} closes it");
        cx.press_and_settle("delete");
        assert!(asks_to_delete(&mut cx), "{leave}: the message has the keys");
        cx.press_and_settle("escape");
    }
}

/// Going to the composer leaves the picked message, so it does not look as
/// if it still took the keys.
#[gpui_kit::test]
fn the_composer_key_leaves_the_picked_message(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.press_and_settle("shift-tab");
    cx.press_and_settle("secondary-shift-l");
    open_search(&mut cx);
    cx.press_and_settle("escape");
    assert!(cx.in_text_field(), "nothing is picked to go back to");
}

/// Shift+Tab from a composer under an older part of the channel brings the
/// newest message, which it picks, into view.
#[gpui_kit::test]
fn picking_the_newest_message_brings_it_into_view(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    // #random opens at its first unread message, above the newest.
    cx.click("random");
    cx.settle();
    assert!(cx.has("Jump to latest"), "the newest message is below");
    cx.press_and_settle("secondary-shift-l");
    cx.press_and_settle("shift-tab");
    cx.settle();
    assert!(!cx.has("Jump to latest"), "the picked message is on screen");
}

/// Jump on a search result, pressed with the keyboard, goes to the message.
#[gpui_kit::test]
fn a_jump_by_key_lands_on_the_message(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    open_search(&mut cx);
    cx.write_and_settle("theme");
    cx.press_and_settle("enter");
    assert!(cx.has("Jump"), "there are results");
    // Clear, Filters, Save as a file, Copy results, then the first Jump.
    for _ in 0..5 {
        cx.press_and_settle("tab");
    }
    // A button acts as the key comes up.
    let keystroke = Keystroke::parse("enter").unwrap();
    cx.press("enter");
    cx.simulate_event(KeyUpEvent { keystroke });
    cx.settle();
    assert!(!in_pane(&mut cx), "focus left the results");
    assert!(!cx.in_text_field());
    cx.press_and_settle("r");
    assert!(
        in_pane(&mut cx) && cx.in_text_field(),
        "the message takes its keys: R opened its thread"
    );
}

/// Tab in Threads stops at the threads themselves, Enter opens one with the
/// caret in its reply box, and Escape goes back to its row.
#[gpui_kit::test]
fn tab_reaches_a_thread_in_threads(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.click("Threads");
    cx.settle();
    cx.click("Filter threads");
    assert!(cx.in_text_field(), "in the filter field");
    // Filters, then the first thread.
    cx.press_and_settle("tab");
    cx.press_and_settle("tab");
    for from in ["Tab", "Escape"] {
        assert!(!cx.has("Expand"), "no thread is open");
        let keystroke = Keystroke::parse("enter").unwrap();
        cx.press("enter");
        cx.simulate_event(KeyUpEvent { keystroke });
        cx.settle();
        assert!(
            cx.has("Expand") && cx.in_text_field(),
            "after {from}, Enter opens the thread to reply"
        );
        cx.press_and_settle("escape");
    }
}

/// In a window too short for the list, Tab scrolls on to the last thread.
#[gpui_kit::test]
fn tab_scrolls_through_the_threads(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.click("Threads");
    cx.simulate_resize(size(px(1200.), px(420.)));
    cx.settle();
    cx.click("Filter threads");
    // Filters, then the four threads.
    for _ in 0..5 {
        cx.press_and_settle("tab");
    }
    let keystroke = Keystroke::parse("enter").unwrap();
    cx.press("enter");
    cx.simulate_event(KeyUpEvent { keystroke });
    cx.settle();
    assert!(
        cx.has("Expand") && cx.in_text_field(),
        "the last thread opened"
    );
}
