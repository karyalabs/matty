//! Typing through an input method (#170): Japanese and Chinese show a word
//! before it is chosen, Korean a syllable before it is finished, and a dead
//! key an accent before its letter. Until then the text is marked, and the
//! keys that choose it are the input method's: Matty never sees them.
//!
//! That last part is each platform's, and no test here covers it: docs/journeys/input-methods.md is the check by hand, and
//! `scripts/web-ime.mjs` the one for the browser.

use crate::common::{self, Drive, click};
use gpui_kit::{Role, TestAppContext, VisualTestContext, px, size};

fn open(cx: &mut TestAppContext, preview: &str) -> VisualTestContext {
    let (_, mut cx) = common::active_view(cx, preview);
    cx.simulate_resize(size(px(1400.), px(800.)));
    cx.settle();
    cx
}

/// Shows each of `steps` in turn, as typing a word does.
#[track_caller]
fn compose(cx: &mut VisualTestContext, steps: &[&str]) {
    for step in steps {
        assert!(cx.simulate_composition(step), "no field takes {step:?}");
        cx.redraw();
    }
}

#[track_caller]
fn commit(cx: &mut VisualTestContext, text: &str) {
    assert!(cx.simulate_commit(text), "no field takes {text:?}");
    cx.settle();
}

/// What the field with focus holds.
fn typed(cx: &mut VisualTestContext) -> Option<String> {
    let mut seen = cx.seen().into_iter();
    let focused = seen.find(|e| e.value().is_some() && e.focused() == Some(true));
    focused?.value().map(str::to_owned)
}

fn rows(cx: &mut VisualTestContext) -> Vec<String> {
    cx.seen()
        .into_iter()
        .filter(|element| element.role() == Some(Role::ListBoxOption))
        .filter_map(|element| element.label().map(str::to_owned))
        .collect()
}

/// Choosing a word doesn't send it; the next Enter does, from the channel's
/// box and from the reply box.
#[gpui_kit::test]
fn enter_sends_only_what_is_chosen(cx: &mut TestAppContext) {
    let mut cx = open(cx, "1");
    let cx = &mut cx;
    click(cx, "Message");
    for word in ["漢字", "返事"] {
        compose(cx, &["k", "か", "かん", "かんじ"]);
        assert_eq!(typed(cx).as_deref(), Some("かんじ"));
        commit(cx, word);
        assert_eq!(typed(cx).as_deref(), Some(word));
        cx.press_and_settle("enter");
        assert_eq!(typed(cx).as_deref(), Some(""), "sent");
        // The reply box for the second word.
        cx.press_and_settle("shift-up");
    }
}

/// Going to another channel in the middle of a word keeps it, in the channel
/// it was typed in.
#[gpui_kit::test]
fn a_half_typed_word_stays_in_its_channel(cx: &mut TestAppContext) {
    let mut cx = open(cx, "servers");
    let cx = &mut cx;
    click(cx, "Message");
    compose(cx, &["お", "おは", "おはよう"]);
    click(cx, "random");
    assert_eq!(cx.open_row(), "random");
    assert_eq!(cx.message(), "", "the word came along");
    click(cx, "general");
    assert_eq!(cx.message(), "おはよう");
}

/// Undo takes back a chosen word, not the letters it was typed with.
#[gpui_kit::test]
fn undo_takes_back_the_word(cx: &mut TestAppContext) {
    let mut cx = open(cx, "1");
    let cx = &mut cx;
    click(cx, "Message");
    compose(cx, &["n", "ni", "nih", "niha", "nihao"]);
    commit(cx, "你好");
    cx.press_and_settle("secondary-z");
    assert_eq!(cx.message(), "");
    let redo = if cfg!(target_os = "macos") {
        "cmd-shift-z"
    } else {
        "ctrl-y"
    };
    cx.press_and_settle(redo);
    assert_eq!(cx.message(), "你好");
}

/// A dead key's accent goes away under its letter, and letting go of a word
/// leaves the text as it was.
#[gpui_kit::test]
fn an_accent_and_a_word_given_up_leave_nothing_behind(cx: &mut TestAppContext) {
    let mut cx = open(cx, "1");
    let cx = &mut cx;
    click(cx, "Message");
    cx.write("caf");
    compose(cx, &["´"]);
    commit(cx, "é");
    assert_eq!(cx.message(), "café");
    compose(cx, &["k", "か", ""]);
    assert_eq!(cx.message(), "café");
    cx.write("!");
    assert_eq!(cx.message(), "café!");
}

/// The switcher looks for a word once it is chosen, and Enter opens what it
/// found then.
#[gpui_kit::test]
fn the_switcher_looks_for_the_chosen_word(cx: &mut TestAppContext) {
    let mut cx = open(cx, "servers");
    let cx = &mut cx;
    cx.press_and_settle("secondary-k");
    let all = rows(cx);
    compose(cx, &["c", "cr", "crit", "critiq"]);
    assert_eq!(rows(cx), all, "half a word finds nothing yet");
    commit(cx, "critiq");
    assert_eq!(rows(cx).first().map(String::as_str), Some("critique"));
    cx.press_and_settle("enter");
    assert_eq!(cx.open_row(), "critique");
}

/// Search takes the chosen word, and Enter then looks for it.
#[gpui_kit::test]
fn search_takes_a_word_once_it_is_chosen(cx: &mut TestAppContext) {
    let mut cx = open(cx, "1");
    let cx = &mut cx;
    cx.press_and_settle("secondary-shift-f");
    cx.click("Search messages");
    cx.settle();
    let before = cx.labels();
    compose(cx, &["り", "りり", "リリース"]);
    let results = |labels: Vec<String>| -> Vec<String> {
        let mut new = labels;
        new.retain(|label| !before.contains(label));
        new
    };
    let during = results(cx.labels());
    commit(cx, "リリース");
    assert_eq!(typed(cx).as_deref(), Some("リリース"));
    cx.press_and_settle("enter");
    let after = results(cx.labels());
    assert_ne!(during, after, "Enter searched");
}
