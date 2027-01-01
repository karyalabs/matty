//! What a screen reader says of the main window (#171, #217), read from the
//! accessibility tree the window sends to the platform. How VoiceOver, NVDA,
//! Narrator and Orca then put it takes a person:
//! `docs/journeys/m2-screen-readers.md`.

use crate::common::{
    self, Drive,
    reader::{self, Tree},
};
use gpui_kit::{TestAppContext, VisualTestContext};

fn open(cx: &mut TestAppContext) -> VisualTestContext {
    let (_, mut cx) = common::active_view(cx, "priority");
    reader::tree(&mut cx);
    cx.settle();
    cx.press_and_settle("secondary-shift-l");
    cx
}

/// The role and the name of what has the focus.
fn focus(tree: &Tree) -> (String, String) {
    let node = tree.focused();
    (node.role().to_owned(), node.label().to_owned())
}

/// Moving through the messages with the keyboard reads each one: who wrote
/// it, when, its words, and what came of it.
#[gpui_kit::test]
fn picking_a_message_reads_it(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let composer = ("TextInput".to_owned(), "Message".to_owned());
    assert_eq!(focus(&reader::tree(&mut cx)), composer);

    let mut said = Vec::new();
    cx.press_and_settle("shift-tab");
    for _ in 0..40 {
        let (role, name) = focus(&reader::tree(&mut cx));
        assert_eq!(role, "Article", "{name}");
        if said.last() == Some(&name) {
            break;
        }
        said.push(name);
        cx.press_and_settle("up");
    }
    assert!(said.len() > 5, "Up goes on through the messages: {said:#?}");
    let asked = "Priya Nair, 08:05, @arya @sam.okafor could you take a look at the title bar on \
                 Windows when you get a minute? The controls overlap the switcher at 480px wide., \
                 3 reactions, 2 replies";
    assert!(said.iter().any(|said| said == asked), "{said:#?}");
    let urgent = said.iter().any(|said| said.starts_with("Urgent, "));
    assert!(urgent, "a priority comes first: {said:#?}");

    cx.press_and_settle("escape");
    assert_eq!(focus(&reader::tree(&mut cx)), composer);
}

/// What an integration lays out with Mattermost Blocks is read with the
/// message, and a button in the words of one goes by its name.
#[gpui_kit::test]
fn blocks_and_buttons_in_text_are_read(cx: &mut TestAppContext) {
    let (_, mut cx) = common::active_view(cx, "blocks");
    reader::tree(&mut cx);
    cx.settle();
    cx.press_and_settle("secondary-shift-l");
    cx.press_and_settle("shift-tab");
    let (_, incident) = focus(&reader::tree(&mut cx));
    for words in [
        "New incident",
        "Checkout is slow in eu-central-1",
        "Status: Degraded",
    ] {
        assert!(incident.contains(words), "{words}: {incident}");
    }
    // The curve is folded away.
    assert!(incident.contains("Latency, last hour"), "{incident}");
    assert!(!incident.contains("over the last hour"), "{incident}");
    cx.press_and_settle("up");
    let tree = reader::tree(&mut cx);
    let (_, deploy) = focus(&tree);
    assert!(
        deploy.contains("eu-central-1: Approve or Ask for changes"),
        "{deploy}"
    );
    let buttons = tree
        .reached()
        .into_iter()
        .filter(|node| node.role() == "Button");
    let names: Vec<_> = buttons.map(|node| node.label()).collect();
    for name in [
        "Approve",
        "Ask for changes",
        "Acknowledge",
        "Timeline (3 events)",
    ] {
        assert!(names.contains(&name), "{name}: {names:?}");
    }
}

/// Replying to the picked message moves the focus into the thread's box, in
/// the middle of a frame that drew the picked message with it.
#[gpui_kit::test]
fn a_reply_moves_the_reader_into_the_thread(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.press_and_settle("shift-tab");
    cx.press_and_settle("r");
    let tree = reader::tree(&mut cx);
    let field = tree.focused();
    assert_eq!(field.role(), "TextInput");
    assert_eq!(field.label(), "Reply to thread");
    assert_eq!(field.placeholder(), "Reply to this thread…");
}

/// A dialog is announced by its title, and what it says can be read.
#[gpui_kit::test]
fn a_dialog_reads_its_title_and_its_words(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.press_and_settle("shift-tab");
    cx.press_and_settle("delete");
    let tree = reader::tree(&mut cx);
    let nodes = tree.reached();
    let dialog = nodes
        .iter()
        .find(|node| node.role().ends_with("Dialog"))
        .expect("a dialog opened");
    assert!(!dialog.label().is_empty());
    let words = tree.text_of(dialog.role(), dialog.label());
    assert!(!words.is_empty(), "the question itself is read");
}

/// The invisible marks that let Copy find who wrote what (gpuicn#362) are
/// kept from a screen reader.
#[gpui_kit::test]
fn copy_marks_are_not_read(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let tree = reader::tree(&mut cx);
    let read = tree.reached();
    let marked = |text: &str| text.contains('\u{a4}');
    assert!(read.iter().any(|node| node.role() == "Article"));
    for node in read {
        assert!(!marked(node.label()) && !marked(node.value()), "{node:?}");
    }
}

/// The emoji button opens on the mouse press, which a screen reader can ask
/// for too.
#[gpui_kit::test]
fn a_popover_opens_without_the_pointer(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let dialogs = |cx: &mut VisualTestContext| {
        let tree = reader::tree(cx);
        let nodes = tree.reached().into_iter();
        nodes.filter(|node| node.role() == "Dialog").count()
    };
    assert_eq!(dialogs(&mut cx), 0);
    reader::press("Button", "Emoji", &mut cx);
    assert_eq!(dialogs(&mut cx), 1);
}
