//! Starting a direct or group message from New message over the preview
//! fixtures: clicking a person, or Enter on a search, closes the dialog and
//! opens the conversation (matty#955); ticking several people and Go opens
//! their group message.

use crate::common::{self, Drive};
use gpui_kit::{MouseButton, VisualTestContext};

fn open_new_message(cx: &mut gpui_kit::TestAppContext) -> VisualTestContext {
    let mut cx = common::main_window(cx, "1");
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(900.)));
    cx.run_until_parked();
    cx.click_last("New message in Direct messages");
    assert!(cx.has("Search people"), "the dialog opened");
    cx
}

/// Clicks a person's picture in the dialog. The transcript and the sidebar,
/// left of the dialog, show the same picture.
fn click_in_dialog(cx: &mut VisualTestContext, picture: &str) {
    let seen = cx.seen();
    let bounds = |label| {
        let found = seen.iter().filter(move |e| e.label() == Some(label));
        found.map(|e| e.bounds())
    };
    let search = bounds("Search people").next().unwrap();
    let person = bounds(picture).find(|at| at.left() > search.left());
    cx.mouse(person.unwrap().center(), MouseButton::Left);
}

/// The sidebar marks the open conversation.
fn shows_conversation_with(cx: &mut VisualTestContext, name: &str) -> bool {
    cx.labels()
        .iter()
        .any(|label| label.starts_with(name) && label.ends_with("current destination"))
}

#[gpui_kit::test]
fn clicking_a_person_opens_their_direct_message(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open_new_message(cx);
    click_in_dialog(&mut cx, "Lena Fischer, do not disturb");
    assert!(!cx.has("Search people"), "the dialog closed");
    assert!(shows_conversation_with(&mut cx, "Lena Fischer"));
}

#[gpui_kit::test]
fn enter_messages_the_first_match(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open_new_message(cx);
    cx.click_last("Search people");
    cx.simulate_input("lena");
    cx.press("enter");
    assert!(!cx.has("Search people"), "the dialog closed");
    assert!(shows_conversation_with(&mut cx, "Lena Fischer"));
}

#[gpui_kit::test]
fn ticking_people_and_go_opens_their_group_message(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open_new_message(cx);
    cx.click_last("Add Lena Fischer to the group");
    assert!(cx.has("Search people"), "ticking keeps the dialog open");
    // Once a group is being picked, a click on the row ticks too.
    click_in_dialog(&mut cx, "Sam Okafor, away");
    assert!(cx.has("Search people"), "the row ticked Sam");
    assert!(cx.has("Remove Lena Fischer"), "Lena shows as picked");
    assert!(cx.has("Remove Sam Okafor"), "Sam shows as picked");
    cx.click_last("Message 2 people");
    assert!(!cx.has("Search people"), "the dialog closed");
    assert!(shows_conversation_with(&mut cx, "Lena Fischer, Sam Okafor"));
}

#[gpui_kit::test]
fn enter_ticks_the_first_match_then_opens_the_group(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open_new_message(cx);
    cx.click_last("Add Jonas Weber to the group");
    cx.click_last("Search people");
    cx.simulate_input("priya");
    cx.press("enter");
    assert!(cx.has("Remove Priya Nair"), "Enter ticked Priya");
    assert!(cx.has("Search people"), "the dialog is still open");
    // The search emptied, so Enter now starts the conversation.
    cx.press("enter");
    assert!(!cx.has("Search people"), "the dialog closed");
    assert!(shows_conversation_with(&mut cx, "Jonas Weber, Priya Nair"));
}

#[gpui_kit::test]
fn removing_the_last_tick_returns_to_one_click_messages(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open_new_message(cx);
    cx.click_last("Add Sam Okafor to the group");
    cx.click_last("Remove Sam Okafor");
    assert!(!cx.has("Remove Sam Okafor"));
    cx.click_last("Search people");
    cx.simulate_input("lena");
    cx.press("enter");
    assert!(!cx.has("Search people"), "the dialog closed");
    assert!(shows_conversation_with(&mut cx, "Lena Fischer"));
}

#[gpui_kit::test]
fn add_members_on_a_group_starts_a_bigger_one(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open_new_message(cx);
    cx.click_last("Add Lena Fischer to the group");
    cx.click_last("Add Sam Okafor to the group");
    cx.click_last("Message 2 people");
    assert!(shows_conversation_with(&mut cx, "Lena Fischer, Sam Okafor"));
    cx.click_last("Channel menu");
    // The menu scrolls in gpuicn 0.15.1. Reveal the last group actions
    // before clicking, since the label query also finds clipped rows.
    cx.press("end");
    cx.click_last("Add members…");
    assert!(cx.has("Search people"), "New message opened");
    assert!(cx.has("Remove Lena Fischer"), "the members come ticked");
    assert!(cx.has("Remove Sam Okafor"), "the members come ticked");
    cx.click_last("Add Jonas Weber to the group");
    cx.click_last("Message 3 people");
    assert!(shows_conversation_with(
        &mut cx,
        "Lena Fischer, Sam Okafor, Jonas Weber"
    ));
}
