//! Dragging text into the message box, from another app and from Matty's own
//! messages, with the pointer and through the events the platform sends.
use gpui_kit::test::ElementSnapshot;
use gpui_kit::{
    Bounds, DraggedText, ExternalPaths, FileDropEvent, Modifiers, MouseButton, Pixels, Point,
    TestAppContext, VisualTestContext, point, px, size,
};

use super::common::{self, Drive as _};

fn open(cx: &mut TestAppContext) -> VisualTestContext {
    let (_, mut cx) = common::active_view(cx, "1");
    cx.simulate_resize(size(px(1400.), px(900.)));
    cx.settle();
    cx
}

/// The message boxes on screen: the channel's, and an edit's above it.
fn boxes(cx: &mut VisualTestContext) -> Vec<ElementSnapshot> {
    let mut boxes = cx.all("Message");
    boxes.sort_by(|a, b| a.bounds().top().partial_cmp(&b.bounds().top()).unwrap());
    boxes
}

fn draft(cx: &mut VisualTestContext) -> String {
    let composer = boxes(cx).pop().expect("the message box is there");
    composer.value().unwrap_or_default().to_string()
}

fn composer(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    boxes(cx).pop().expect("the message box is there").bounds()
}

fn message(cx: &mut VisualTestContext, text: &str) -> Bounds<Pixels> {
    cx.update(|window, cx| {
        // One whole frame: what is painted stays recorded, wherever it was.
        gpui_kit::base::test_support::begin_frame(window);
        window.refresh();
        window.draw(cx).clear(cx);
        let texts = gpui_kit::base::test_support::texts(window);
        texts
            .iter()
            .find(|snapshot| snapshot.text().contains(text) && snapshot.visible())
            .unwrap_or_else(|| {
                let shown: Vec<&str> = texts.iter().map(|text| text.text()).collect();
                panic!("no message says {text:?}, only {shown:#?}")
            })
            .bounds()
    })
}

fn focus_composer(cx: &mut VisualTestContext) {
    let at = composer(cx).center();
    click(cx, at, 1);
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, click_count: usize) {
    common::press(cx, at, click_count);
    cx.settle();
}

fn release(cx: &mut VisualTestContext, at: Point<Pixels>, click_count: usize) {
    common::release(cx, at, click_count);
    cx.settle();
}

fn click(cx: &mut VisualTestContext, at: Point<Pixels>, click_count: usize) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    press(cx, at, click_count);
    release(cx, at, click_count);
}

fn drag_to(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
    cx.settle();
}

fn drag_in(cx: &mut VisualTestContext, text: &str, at: Point<Pixels>) {
    cx.simulate_event(FileDropEvent::TextEntered {
        position: at,
        text: DraggedText::new(text.to_string()),
    });
    cx.settle();
}

fn drop_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_event(FileDropEvent::Submit { position: at });
    cx.settle();
}

/// Whether another app is told that a drop at `at` would do something.
fn accepts(cx: &mut VisualTestContext, at: Point<Pixels>) -> bool {
    use gpui_kit::InputEvent as _;
    cx.update(|window, cx| {
        window
            .dispatch_event(
                FileDropEvent::Pending { position: at }.to_platform_input(),
                cx,
            )
            .accepts_drop
    })
}

fn is_dragging(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| cx.has_active_drag())
}

#[gpui_kit::test]
fn text_from_another_app_goes_in_where_it_is_dropped(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    focus_composer(&mut cx);
    cx.simulate_input("one two");
    cx.settle();

    // The start of the box is before its first letter.
    let start = point(
        composer(&mut cx).left() + px(1.),
        composer(&mut cx).center().y,
    );
    drag_in(&mut cx, "zero ", start);
    assert!(accepts(&mut cx, start));
    drop_at(&mut cx, start);
    assert_eq!(draft(&mut cx), "zero one two");
    // It is typed in, not sent.
    cx.simulate_input("and a half ");
    assert_eq!(draft(&mut cx), "zero and a half one two");
    cx.simulate_keystrokes("secondary-z");
    cx.simulate_keystrokes("secondary-z");
    cx.settle();
    assert_eq!(draft(&mut cx), "one two", "one step takes the drop back");
}

#[gpui_kit::test]
fn text_dropped_on_the_channel_goes_in_at_the_caret(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    focus_composer(&mut cx);
    cx.simulate_input("see ");
    cx.settle();
    let transcript = message(&mut cx, "Here is the doc Jonas").center();
    drag_in(
        &mut cx,
        "https://example.com/post?id=7&fbclid=abc",
        transcript,
    );
    assert!(accepts(&mut cx, transcript));
    // The sidebar takes no text.
    assert!(!accepts(&mut cx, point(px(60.), px(500.))));
    assert!(accepts(&mut cx, transcript));
    drop_at(&mut cx, transcript);
    assert_eq!(
        draft(&mut cx),
        "see https://example.com/post?id=7",
        "an address loses its tracking, as when it is pasted"
    );
}

#[gpui_kit::test]
fn files_are_still_uploaded(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let path = std::env::temp_dir().join("matty-text-drag-test.txt");
    std::fs::write(&path, "notes").unwrap();
    let transcript = message(&mut cx, "Here is the doc Jonas").center();
    cx.simulate_event(FileDropEvent::Entered {
        position: transcript,
        paths: ExternalPaths(vec![path.clone()].into()),
    });
    cx.settle();
    assert!(accepts(&mut cx, transcript));
    drop_at(&mut cx, transcript);
    assert_eq!(draft(&mut cx), "");
    let name = "matty-text-drag-test";
    let painted = cx.update(|window, _| {
        let texts = gpui_kit::base::test_support::texts(window);
        texts.iter().any(|text| text.text().contains(name))
    });
    let labelled = cx.labels().iter().any(|label| label.contains(name));
    assert!(painted || labelled, "the file is in the tray");
    std::fs::remove_file(path).ok();
}

#[gpui_kit::test]
fn selected_text_of_a_message_drags_into_the_box(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let body = message(&mut cx, "Here is the doc Jonas");
    let word = point(body.left() + px(12.), body.top() + px(8.));
    click(&mut cx, word, 2);
    let selected = |cx: &mut VisualTestContext| {
        let text = cx.update(gpui_kit::base::TextSelection::selected_text);
        text.trim().to_string()
    };
    assert_eq!(selected(&mut cx), "Here");

    // Let go over the messages, it does nothing.
    let nearby = word + point(px(60.), px(-40.));
    press(&mut cx, word, 1);
    drag_to(&mut cx, nearby);
    assert!(is_dragging(&mut cx));
    release(&mut cx, nearby, 1);
    assert_eq!(draft(&mut cx), "");
    assert_eq!(selected(&mut cx), "Here", "still selected");

    let into = composer(&mut cx).center();
    press(&mut cx, word, 1);
    drag_to(&mut cx, into);
    cx.simulate_keystrokes("escape");
    cx.settle();
    assert!(!is_dragging(&mut cx));
    release(&mut cx, into, 1);
    assert_eq!(draft(&mut cx), "");

    press(&mut cx, word, 1);
    drag_to(&mut cx, into);
    release(&mut cx, into, 1);
    assert_eq!(draft(&mut cx), "Here");
    cx.simulate_input("!");
    assert_eq!(draft(&mut cx), "Here!", "the box has the focus");
}

/// A selection over several messages carries what Copy writes: names and
/// times, and no trace of the markers that carry them.
#[gpui_kit::test]
fn a_selection_of_messages_drags_as_it_copies(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let first = message(&mut cx, "Here is the doc Jonas");
    let last = message(&mut cx, "On it. Code blocks");
    let from = point(first.left() + px(1.), first.top() + px(8.));
    let to = point(last.left() + px(120.), last.top() + px(8.));
    press(&mut cx, from, 1);
    drag_to(&mut cx, to);
    release(&mut cx, to, 1);
    cx.simulate_keystrokes("secondary-c");
    let copied = cx
        .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
        .unwrap();
    assert!(copied.contains("Here") && copied.contains("On it"));

    let into = composer(&mut cx).center();
    press(&mut cx, from + point(px(12.), px(0.)), 1);
    drag_to(&mut cx, into);
    release(&mut cx, into, 1);
    assert_eq!(draft(&mut cx), copied);
}

#[gpui_kit::test]
fn an_edited_message_and_a_draft_take_text_where_it_is_dropped(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    focus_composer(&mut cx);
    cx.simulate_keystrokes("up");
    cx.settle();
    let edit = boxes(&mut cx).remove(0);
    let before = edit.value().unwrap().to_string();
    assert!(!before.is_empty(), "the edit box opened");
    let start = point(edit.bounds().left() + px(1.), edit.bounds().top() + px(10.));
    drag_in(&mut cx, "Note: ", start);
    drop_at(&mut cx, start);
    let after = boxes(&mut cx).remove(0).value().unwrap().to_string();
    assert_eq!(after, format!("Note: {before}"));
}

/// The box to reply in a thread takes text as the channel's does, and only
/// it: the channel's draft stays as it is.
#[gpui_kit::test]
fn a_reply_takes_text_where_it_is_dropped(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    focus_composer(&mut cx);
    cx.write_and_settle("for the channel");
    cx.click_starting("Open thread, 2 replies");
    cx.settle();
    let reply = |cx: &mut VisualTestContext| {
        let mut boxes = cx.all("Reply to thread");
        assert_eq!(boxes.len(), 1, "one box to reply in");
        boxes.remove(0)
    };
    cx.write_and_settle("one two");
    assert_eq!(reply(&mut cx).value(), Some("one two"));

    let bounds = reply(&mut cx).bounds();
    let start = point(bounds.left() + px(1.), bounds.center().y);
    drag_in(&mut cx, "zero ", start);
    assert!(accepts(&mut cx, start));
    drop_at(&mut cx, start);
    assert_eq!(reply(&mut cx).value(), Some("zero one two"));

    // On the thread's messages it goes in at the caret, which is where the
    // last drop left it.
    let above = point(bounds.center().x, bounds.top() - px(200.));
    drag_in(&mut cx, "and ", above);
    assert!(accepts(&mut cx, above));
    drop_at(&mut cx, above);
    assert_eq!(reply(&mut cx).value(), Some("zero and one two"));
    assert_eq!(
        cx.all("Message")
            .iter()
            .filter(|one| one.value() == Some("for the channel"))
            .count(),
        1,
        "the channel's draft is as it was"
    );
}

/// Words selected in a message bring up a button that quotes them in the
/// box below; anything else done sends it away.
#[gpui_kit::test]
fn selected_words_offer_to_be_quoted(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let offered = |cx: &mut VisualTestContext| {
        for _ in 0..2 {
            cx.settle();
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        cx.has("Quote selection")
    };
    let body = message(&mut cx, "Here is the doc Jonas");
    let word = point(body.left() + px(12.), body.top() + px(8.));

    click(&mut cx, word, 2);
    assert!(offered(&mut cx));
    cx.simulate_keystrokes("escape");
    assert!(!offered(&mut cx));

    click(&mut cx, word, 2);
    assert!(offered(&mut cx));
    click(&mut cx, body.bottom_right() + point(px(-4.), px(-4.)), 1);
    assert!(!offered(&mut cx), "a press elsewhere");

    click(&mut cx, word, 2);
    assert!(offered(&mut cx));
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: word,
        delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(1.))),
        ..Default::default()
    });
    assert!(!offered(&mut cx), "the words move from under it");

    // Words of two messages are no one's quote. The press lets go of the
    // words selected, which it would drag.
    click(&mut cx, body.bottom_right() + point(px(-4.), px(-4.)), 1);
    let body = message(&mut cx, "Here is the doc Jonas");
    let word = point(body.left() + px(12.), body.top() + px(8.));
    let next = message(&mut cx, "On it. Code blocks");
    press(&mut cx, word, 1);
    drag_to(&mut cx, point(next.left() + px(60.), next.top() + px(8.)));
    release(
        &mut cx,
        point(next.left() + px(60.), next.top() + px(8.)),
        1,
    );
    assert!(!offered(&mut cx));

    click(&mut cx, word, 2);
    assert!(offered(&mut cx));
    let button = cx.center("Quote selection");
    click(&mut cx, button, 1);
    assert_eq!(draft(&mut cx).trim_end(), "> Here");
    assert!(!offered(&mut cx));
}

/// The menu and Quote read the selection while the view that draws the
/// messages is updated, also when it takes in whole ones.
#[gpui_kit::test]
fn the_menu_opens_over_a_selection_of_whole_messages(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let first = message(&mut cx, "Here is the doc Jonas");
    let last = message(&mut cx, "Sidebar mockups for the review");
    let to = point(last.left() + px(120.), last.top() + px(8.));
    press(
        &mut cx,
        point(first.left() + px(1.), first.top() + px(8.)),
        1,
    );
    drag_to(&mut cx, to);
    release(&mut cx, to, 1);

    let whole = message(&mut cx, "On it. Code blocks");
    let at = point(whole.left() + px(60.), whole.top() + px(8.));
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    cx.settle();
    assert!(cx.has("Copy link"), "the menu is open");
    let below = cx.bounds("Copy link").bottom();
    let more = cx
        .all("More")
        .into_iter()
        .map(|item| item.bounds().center());
    let more = more
        .into_iter()
        .find(|at| at.y > below)
        .expect("the menu's More");
    click(&mut cx, more, 1);
    let quote = cx.center("Quote");
    click(&mut cx, quote, 1);
    let draft = draft(&mut cx);
    assert!(draft.starts_with("> On it. Code blocks"), "{draft}");
    assert!(draft.contains("> let theme"), "{draft}");
}
