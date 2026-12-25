//! Every row of the keymap reaches its action from each place focus rests
//! in the main window, pressed the way a keyboard sends it.
//!
//! A shortcut can be bound, listed in Settings and shown in a tooltip and
//! still do nothing: no view handles its action, a text field binds the
//! same key deeper and wins while the caret is in the composer, or the row
//! names Shift with a symbol key, which no platform reports as written.
//! Tests that dispatch the action, or replay the row's keys from the
//! window's root, pass through all three. This one presses the keys with
//! focus where a user has it and asks GPUI which action ran.

use crate::common::{self, Drive};
use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{
    KeyBinding, KeyBindingContextPredicate, KeyContext, TestAppContext, VisualTestContext,
};
use matty_app::actions::{self, Binding, KeyGroup, Platform};

/// Rows that are not expected to run an action here, and why.
const ELSEWHERE: &[(&str, &str)] = &[
    // The composer reads these keys itself, so that the same keys format
    // an edit and a reply (`channel::format_shortcut`, tested there).
    ("Bold", "the composer handles the key"),
    ("Italic", "the composer handles the key"),
    ("Link", "the composer handles the key"),
    ("Strikethrough", "the composer handles the key"),
    ("Inline code", "the composer handles the key"),
    ("Code block", "the composer handles the key"),
    // Shift+Alt and a digit, the line formats (`channel::line_shortcut`).
    ("Quote", "the composer handles the key"),
    ("Bulleted list", "the composer handles the key"),
    ("Numbered list", "the composer handles the key"),
    // Up and Shift+Up in an empty composer, read the same way
    // (`Place::Reply` gets to the reply box with Shift+Up).
    ("Edit last message", "the composer handles the key"),
    ("Reply to last message", "the composer handles the key"),
    // Cmd/Ctrl+Z in an empty composer, only while an edit's Undo shows.
    ("Undo edit", "the composer handles the key"),
    // Ctrl+Up and Ctrl+Down walk the sent messages (`composer_history`).
    ("Previous sent message", "the composer handles the key"),
    ("Next sent message", "the composer handles the key"),
    // Handled for every window by `menu::init`, which tests leave out, and
    // by the main window where closing hides Matty (close_keeps_running.rs).
    ("Close window", "handled app-wide"),
    // Handled app-wide by `menu::init`; app_menu.rs presses it.
    ("Quit Matty", "handled app-wide"),
];

/// Where focus rests when the keys are pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// On the window itself, as after a click on a header button or a
    /// closed menu.
    Window,
    /// In the channel's composer, where it is nearly all the time.
    Composer,
    /// In the composer with a message typed, so the rows of an empty
    /// composer are out and its editing keys are live.
    Draft,
    /// In a thread's reply composer, in the right pane.
    Reply,
    /// On a row of the sidebar's list.
    Sidebar,
}

fn open(cx: &mut TestAppContext) -> VisualTestContext {
    let (_, mut cx) = common::open_active(cx);
    cx.redraw();
    cx
}

/// Puts focus at `place` and returns the key contexts from the window down
/// to it.
fn settle(place: Place, cx: &mut VisualTestContext) -> Vec<KeyContext> {
    focus(place, cx);
    let stack = contexts(cx);
    let has = |name: &str| stack.iter().any(|context| context.contains(name));
    let there = match place {
        Place::Window => stack.len() == 1 && has(actions::MAIN_WINDOW),
        Place::Composer => has("Input") && has("empty") && has(actions::CHANNEL_VIEW),
        Place::Draft => has("Input") && !has("empty") && has(actions::CHANNEL_VIEW),
        Place::Reply => has("Input") && has(actions::RIGHT_PANE),
        Place::Sidebar => has(actions::SIDEBAR_SORTABLE),
    };
    assert!(there, "focus is not at {place:?}: {stack:?}");
    stack
}

/// Asks for focus at `place`, which a window with something open over it
/// may not give.
fn focus(place: Place, cx: &mut VisualTestContext) {
    match place {
        Place::Window => cx.update(|window, cx| window.blur(cx)),
        Place::Composer => cx.dispatch_action(actions::FocusComposer),
        Place::Draft => {
            cx.dispatch_action(actions::FocusComposer);
            cx.redraw();
            cx.simulate_input("h");
        }
        Place::Reply => {
            cx.dispatch_action(actions::FocusComposer);
            cx.redraw();
            // Shift+Up in an empty composer replies to the last message.
            cx.simulate_keystrokes("shift-up");
        }
        Place::Sidebar if cx.has("Channels") => cx.click("Channels"),
        Place::Sidebar => {}
    }
    cx.redraw();
    cx.redraw();
}

/// The key contexts from the window down to what has focus.
fn contexts(cx: &mut VisualTestContext) -> Vec<KeyContext> {
    cx.update(|window, _| window.context_stack())
}

/// Presses every row's keys at `place` and checks the row's action ran, or
/// did not where the row's context leaves the place out.
///
/// Opening a window takes most of the time here, so the next row gets the
/// same window while focus is still at `place`, or goes back there once
/// Escape closed what the last row opened, in the very same key contexts.
/// Otherwise it gets a new one, and no shortcut is called dead before it
/// failed in a new window.
fn reach(place: Place, cx: &mut TestAppContext) {
    common::init(cx, "1");
    reach_rows(place, |_| true, cx);
}

/// [`reach`] for the go-to keys, turned on (#2136); there it checks, with
/// them off, that they stay out of the way.
fn reach_go_to(place: Place, cx: &mut TestAppContext) {
    common::init(cx, "1");
    cx.update(|cx| matty_app::settings::change(cx, |settings| settings.go_to_keys = true));
    reach_rows(place, |row| row.group() == KeyGroup::GoTo, cx);
}

fn reach_rows(place: Place, only: fn(&Binding) -> bool, cx: &mut TestAppContext) {
    let platform = Platform::current();
    let ran: Rc<RefCell<Option<String>>> = Rc::default();
    let _watch = cx.update(|cx| {
        let ran = ran.clone();
        cx.observe_keystrokes(move |event, _, _| {
            *ran.borrow_mut() = event.action.as_ref().map(|action| action.name().to_owned());
        })
    });
    let mut dead = Vec::new();
    let mut settled = None;
    for row in actions::bindings().into_iter().filter(only) {
        if ELSEWHERE.iter().any(|(label, _)| *label == row.label) {
            continue;
        }
        let wanted = (row.action)().name();
        for keys in actions::spellings(row.keys(platform)) {
            loop {
                let used = settled.is_some();
                let (mut window, stack) = settled.take().unwrap_or_else(|| {
                    let mut window = open(cx);
                    let stack = settle(place, &mut window);
                    (window, stack)
                });
                let applies = row.context.is_none_or(|context| {
                    KeyBindingContextPredicate::parse(context)
                        .unwrap()
                        .depth_of(&stack)
                        .is_some()
                });
                *ran.borrow_mut() = None;
                window.simulate_keystrokes(keys);
                let ran = ran.borrow().clone();
                // A row that leaves this place out stays out of it: Focus
                // search is not for a text field, nor the unread jump for
                // the sidebar's list.
                let right = applies == (ran.as_deref() == Some(wanted));
                window.redraw();
                if right && contexts(&mut window) != stack {
                    window.simulate_keystrokes("escape");
                    focus(place, &mut window);
                }
                if right && contexts(&mut window) == stack {
                    settled = Some((window, stack));
                    break;
                }
                window.update(|window, _| window.remove_window());
                window.run_until_parked();
                if right {
                    break;
                }
                if !used {
                    let ran = ran.as_deref().unwrap_or("nothing");
                    dead.push(match applies {
                        true => format!("{} ({keys}) ran {ran} instead of {wanted}", row.label),
                        false => format!(
                            "{} ({keys}) ran {wanted}, which its row keeps out of here",
                            row.label
                        ),
                    });
                    break;
                }
            }
        }
    }
    assert!(
        dead.is_empty(),
        "with focus at {place:?}, these shortcuts do not reach their action:\n  {}",
        dead.join("\n  ")
    );
}

#[gpui_kit::test]
fn every_shortcut_works_with_focus_on_the_window(cx: &mut TestAppContext) {
    reach(Place::Window, cx);
}

#[gpui_kit::test]
fn every_shortcut_works_from_the_composer(cx: &mut TestAppContext) {
    reach(Place::Composer, cx);
}

#[gpui_kit::test]
fn every_shortcut_works_while_typing_a_message(cx: &mut TestAppContext) {
    reach(Place::Draft, cx);
}

#[gpui_kit::test]
fn every_shortcut_works_from_a_reply(cx: &mut TestAppContext) {
    reach(Place::Reply, cx);
}

#[gpui_kit::test]
fn every_shortcut_works_from_the_sidebar(cx: &mut TestAppContext) {
    reach(Place::Sidebar, cx);
}

#[gpui_kit::test]
fn the_go_to_keys_work_outside_text_fields_only(cx: &mut TestAppContext) {
    for place in [
        Place::Window,
        Place::Sidebar,
        Place::Composer,
        Place::Draft,
        Place::Reply,
    ] {
        reach_go_to(place, cx);
    }
}

/// A text field that binds a window shortcut's key for its own editing
/// does not take the shortcut away: on the web Alt+Left and Alt+Right move
/// by word in a field, and they stayed Back and Forward only outside it.
#[gpui_kit::test]
fn a_window_shortcut_beats_a_text_field_that_binds_its_key(cx: &mut TestAppContext) {
    use gpui_kit::base::input::MoveToPreviousWord;
    common::init(cx, "1");
    cx.update(|cx| {
        // As GPUI Kit and gpuicn bind their fields' keys: before Matty's.
        cx.bind_keys([KeyBinding::new(
            "alt-left",
            MoveToPreviousWord,
            Some("Input"),
        )]);
        actions::bind(cx);
    });
    let ran: Rc<RefCell<Option<String>>> = Rc::default();
    let _watch = cx.update(|cx| {
        let ran = ran.clone();
        cx.observe_keystrokes(move |event, _, _| {
            *ran.borrow_mut() = event.action.as_ref().map(|action| action.name().to_owned());
        })
    });
    let mut cx = open(cx);
    settle(Place::Draft, &mut cx);
    let back = actions::bindings()
        .into_iter()
        .find(|row| row.label == "Back")
        .unwrap();
    // Only where Back is Alt+Left; macOS has Cmd+[.
    if back.keys(Platform::current()) == "alt-left" {
        cx.simulate_keystrokes("alt-left");
        assert_eq!(ran.borrow().as_deref(), Some("matty::HistoryBack"));
    }
}

/// Ctrl+Enter (Cmd+Enter on macOS) sends from the composer and from a
/// reply; the composer hands the key over from inside its own update, so a
/// send that read it right there panicked (#1558).
#[gpui_kit::test]
fn mod_enter_sends_without_a_crash(cx: &mut TestAppContext) {
    common::init(cx, "1");
    for place in [Place::Draft, Place::Reply] {
        let mut cx = open(cx);
        settle(place, &mut cx);
        if place == Place::Reply {
            cx.simulate_input("hello");
        }
        cx.simulate_keystrokes("secondary-enter");
        cx.redraw();
        let stack = cx.update(|window, _| window.context_stack());
        assert!(
            stack.iter().any(|context| context.contains("empty")) || place == Place::Reply,
            "{place:?}: the draft was not sent"
        );
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}
