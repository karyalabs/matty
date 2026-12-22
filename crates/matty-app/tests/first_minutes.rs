//! What someone does in the first minutes with the window, done the way
//! they do it: with the pointer and the keyboard, not by dispatching an
//! action. Each of these was broken while every test that dispatched its
//! action passed. `docs/journeys/first-minutes.md` lists the same walk for a
//! person.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui_kit::test::ElementSnapshot;
use gpui_kit::{
    AnyView, IntoElement, Modifiers, MouseButton, Pixels, Point, Render, TestAppContext,
    VisualTestContext, point, px,
};
use matty_app::actions::Platform;

struct Root(AnyView);

impl Render for Root {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        self.0.clone()
    }
}

fn open(cx: &mut TestAppContext) -> VisualTestContext {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(&mut cx);
    cx
}

/// Lets timers and animations run out, then draws.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.executor().advance_clock(Duration::from_millis(400));
    }
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn find(cx: &mut VisualTestContext, label: &str) -> Option<ElementSnapshot> {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .find(|element| element.label() == Some(label))
    })
}

fn center(cx: &mut VisualTestContext, label: &str) -> Point<Pixels> {
    find(cx, label)
        .unwrap_or_else(|| panic!("nothing is labelled {label:?}"))
        .bounds()
        .center()
}

fn hover(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    settle(cx);
}

fn click_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    settle(cx);
}

fn click(cx: &mut VisualTestContext, label: &str) {
    let at = center(cx, label);
    click_at(cx, at);
}

/// The sidebar is in the window's layout (its resize handle is there), not
/// hidden and not floating over the channel.
fn pinned(cx: &mut VisualTestContext) -> bool {
    find(cx, "Resize sidebar").is_some()
}

/// The sidebar's rows are on screen, pinned or peeking.
fn listed(cx: &mut VisualTestContext) -> bool {
    find(cx, "general, current destination").is_some()
}

fn message(cx: &mut VisualTestContext) -> String {
    find(cx, "Message")
        .and_then(|composer| composer.value().map(|value| value.to_string()))
        .unwrap_or_default()
}

fn in_text_field(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| {
        window
            .context_stack()
            .iter()
            .any(|context| context.contains("Input"))
    })
}

/// Cmd on macOS, Ctrl elsewhere.
fn primary(key: &str) -> String {
    match Platform::current() {
        Platform::MacOs => format!("cmd-{key}"),
        Platform::Other => format!("ctrl-{key}"),
    }
}

/// The pointer far from the sidebar, its edge and the header.
const AWAY: Point<Pixels> = point(px(1200.), px(600.));

/// History stays at the opposite edge from the toggle across a peek. Click
/// their original positions to exercise the history state in both hosts.
#[gpui_kit::test]
fn navigation_stays_at_both_edges_when_the_sidebar_moves(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let positions = |cx: &mut VisualTestContext| {
        ["Toggle sidebar", "Back", "Forward"].map(|label| center(cx, label))
    };
    let pinned_positions = positions(&mut cx);
    let [toggle, back, forward] = pinned_positions;
    assert_eq!(toggle.y, back.y);
    assert_eq!(back.y, forward.y);
    assert_eq!(forward.x - back.x, px(30.));
    // macOS reserves space for the traffic lights only on the left.
    let right = px(matty_app::settings::SIDEBAR_DEFAULT);
    let arrow = find(&mut cx, "Forward").unwrap();
    assert_eq!(right - arrow.bounds().right(), px(8.));
    click(&mut cx, "random");
    click_at(&mut cx, back);
    assert!(listed(&mut cx));
    click_at(&mut cx, toggle);
    hover(&mut cx, AWAY);
    assert_eq!(positions(&mut cx), pinned_positions);
    click_at(&mut cx, forward);
    hover(&mut cx, toggle);
    assert_eq!(positions(&mut cx), pinned_positions);
    assert!(find(&mut cx, "random, current destination").is_some());
    click_at(&mut cx, toggle);
    assert!(pinned(&mut cx));
    assert_eq!(positions(&mut cx), pinned_positions);
}

/// Hiding the sidebar with its button left no way back with the pointer:
/// resting on the button peeked the sidebar over the button itself, so the
/// click that should pin it landed on the sidebar.
#[gpui_kit::test]
fn the_button_that_hides_the_sidebar_brings_it_back(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    assert!(pinned(&mut cx) && listed(&mut cx));

    click(&mut cx, "Toggle sidebar");
    hover(&mut cx, AWAY);
    assert!(!pinned(&mut cx), "the button hides the sidebar");
    assert!(!listed(&mut cx), "nothing peeks with the pointer away");

    // Resting on the button peeks the sidebar, and the button stays
    // clear of it.
    let toggle = center(&mut cx, "Toggle sidebar");
    hover(&mut cx, toggle);
    assert!(listed(&mut cx), "resting on the button peeks the sidebar");
    assert!(!pinned(&mut cx), "a peek floats; it does not pin");
    let row = find(&mut cx, "general, current destination").unwrap();
    let button = find(&mut cx, "Toggle sidebar").unwrap();
    assert_eq!(
        button.bounds().center(),
        toggle,
        "the button did not move under the pointer"
    );
    assert!(
        row.bounds().origin.y >= button.bounds().bottom(),
        "the peeked sidebar hangs under the header"
    );

    // The click it was always meant to take.
    click_at(&mut cx, toggle);
    assert!(pinned(&mut cx), "a click on the button pins the sidebar");
    assert!(listed(&mut cx));

    // Pinned, the button is still under the pointer (#906): a second click
    // hides the sidebar again instead of opening the server menu.
    let docked = find(&mut cx, "Toggle sidebar").unwrap();
    assert!(
        docked.bounds().contains(&toggle),
        "the docked sidebar's toggle is where the pointer pinned it"
    );
    // On one line with Back and Forward, docked or hidden: on macOS the
    // docked toggle once sat 8 px above them in the traffic-light strip.
    let back = center(&mut cx, "Back");
    let docked = docked.bounds().center();
    assert!(
        (docked.y - back.y).abs() <= px(1.) && (toggle.y - back.y).abs() <= px(1.),
        "Toggle sidebar ({docked:?} docked, {toggle:?} hidden) and Back ({back:?}) share a line"
    );
    click_at(&mut cx, toggle);
    hover(&mut cx, AWAY);
    assert!(!pinned(&mut cx), "the second click hides the sidebar");
}

/// A peek ends when the pointer leaves, and a row clicked in it opens.
#[gpui_kit::test]
fn a_peeked_sidebar_leaves_with_the_pointer_and_opens_what_is_clicked(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Toggle sidebar");
    hover(&mut cx, AWAY);

    let toggle = center(&mut cx, "Toggle sidebar");
    hover(&mut cx, toggle);
    // From the button down onto the sidebar: it stays.
    let row = center(&mut cx, "random");
    hover(&mut cx, row);
    assert!(listed(&mut cx), "the peek holds while the pointer is on it");

    click_at(&mut cx, row);
    assert!(
        find(&mut cx, "random, current destination").is_some() || !listed(&mut cx),
        "the clicked channel opened"
    );
    hover(&mut cx, AWAY);
    assert!(!listed(&mut cx), "the peek leaves with the pointer");
    assert!(!pinned(&mut cx));
}

/// Cmd/Ctrl+B is Bold in a message and shows or hides the sidebar anywhere
/// else, and Cmd/Ctrl+Shift+D does so from anywhere.
#[gpui_kit::test]
fn the_sidebar_keys_hide_and_show_it(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let (b, shift_d) = (primary("b"), primary("shift-d"));

    cx.update(|window, cx| window.blur(cx));
    settle(&mut cx);
    cx.simulate_keystrokes(&b);
    settle(&mut cx);
    assert!(!pinned(&mut cx), "{b} hides the sidebar");
    cx.simulate_keystrokes(&b);
    settle(&mut cx);
    assert!(pinned(&mut cx), "{b} shows it again");

    // With the caret in the composer the key is Bold.
    cx.dispatch_action(matty_app::actions::FocusComposer);
    settle(&mut cx);
    assert!(in_text_field(&mut cx));
    cx.simulate_keystrokes(&b);
    settle(&mut cx);
    assert!(pinned(&mut cx), "{b} is Bold while typing");
    assert_eq!(message(&mut cx), "****");

    cx.simulate_keystrokes(&shift_d);
    settle(&mut cx);
    assert!(!pinned(&mut cx), "{shift_d} hides the sidebar while typing");
    cx.simulate_keystrokes(&shift_d);
    settle(&mut cx);
    assert!(pinned(&mut cx), "{shift_d} shows it again");
}

/// After a click on a header button focus rests on the window, and what is
/// typed next went nowhere. It goes to the composer.
#[gpui_kit::test]
fn typing_after_a_click_on_a_button_goes_to_the_composer(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Channel info");
    assert!(!in_text_field(&mut cx), "the click left the composer");

    cx.simulate_input("hi");
    settle(&mut cx);
    assert_eq!(message(&mut cx), "hi");
    assert!(in_text_field(&mut cx), "and the caret is in the composer");
}

/// A click on the right pane leaves focus resting on the pane. Typing then
/// goes to the composer in reach: the channel's beside a listing, the
/// reply box in a thread.
#[gpui_kit::test]
fn typing_after_a_click_on_the_right_pane_goes_to_the_composer_in_reach(cx: &mut TestAppContext) {
    let in_pane = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            window
                .context_stack()
                .iter()
                .any(|context| context.contains(matty_app::actions::RIGHT_PANE))
        })
    };
    // An empty stretch of the pane's header, left of its Expand button.
    let header = |cx: &mut VisualTestContext| {
        let expand = center(cx, "Expand");
        point(expand.x - px(120.), expand.y)
    };

    let mut cx = open(cx);
    click(&mut cx, "Channel info");
    let at = header(&mut cx);
    click_at(&mut cx, at);
    assert!(in_pane(&mut cx) && !in_text_field(&mut cx));
    cx.simulate_input("hi");
    settle(&mut cx);
    assert_eq!(message(&mut cx), "hi", "beside a listing: the channel");
    assert!(!in_pane(&mut cx) && in_text_field(&mut cx));

    cx.simulate_keystrokes(&primary("a"));
    cx.simulate_keystrokes("backspace shift-up");
    settle(&mut cx);
    let at = header(&mut cx);
    click_at(&mut cx, at);
    assert!(in_pane(&mut cx) && !in_text_field(&mut cx));
    cx.simulate_input("ok");
    settle(&mut cx);
    assert!(
        in_pane(&mut cx) && in_text_field(&mut cx),
        "in a thread: its reply box"
    );
    assert_eq!(message(&mut cx), "", "and not the channel's composer");
}

/// The right pane's Expand button and its shortcut did nothing.
#[gpui_kit::test]
fn the_right_pane_expands_over_the_channel_and_back(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let destinations = |cx: &mut VisualTestContext| {
        ["Recent mentions", "Saved messages"].map(|label| center(cx, label))
    };
    let original = destinations(&mut cx);
    click(&mut cx, "Channel info");
    assert!(find(&mut cx, "Message").is_some());
    assert_eq!(destinations(&mut cx), original);

    let expand = center(&mut cx, "Expand");
    click_at(&mut cx, expand);
    assert!(
        find(&mut cx, "Message").is_none(),
        "the pane takes the channel's place"
    );
    assert_eq!(
        center(&mut cx, "Collapse"),
        expand,
        "Collapse is where Expand was, so a second click undoes the first"
    );
    assert_eq!(destinations(&mut cx), original);
    click(&mut cx, "Collapse");
    assert!(find(&mut cx, "Message").is_some(), "and gives it back");

    // Shift with the period key arrives as ">" without Shift on macOS and
    // Linux, and as ">" with Shift in a browser.
    for keys in [primary(">"), primary("shift->")] {
        cx.simulate_keystrokes(&keys);
        settle(&mut cx);
        assert!(
            find(&mut cx, "Message").is_none(),
            "{keys} expands the pane"
        );
        cx.simulate_keystrokes(&keys);
        settle(&mut cx);
        assert!(find(&mut cx, "Message").is_some(), "{keys} collapses it");
    }
}

/// A thread opened to reply puts the caret in its reply box.
#[gpui_kit::test]
fn opening_a_thread_to_reply_focuses_the_reply_box(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.dispatch_action(matty_app::actions::FocusComposer);
    settle(&mut cx);
    // A post added after startup is absent from the original fixtures.
    cx.simulate_input("A new conversation");
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    cx.simulate_keystrokes("shift-up");
    settle(&mut cx);
    let stack = cx.update(|window, _| window.context_stack());
    let has = |name: &str| stack.iter().any(|context| context.contains(name));
    assert!(
        has(matty_app::actions::RIGHT_PANE) && has("Input"),
        "focus is not in the reply box: {stack:?}"
    );
    cx.simulate_input("on it");
    settle(&mut cx);
    assert_eq!(message(&mut cx), "", "the channel's composer is untouched");
}

/// The text of every message box with text in it: an edit shows its
/// message's text in one.
fn message_texts(cx: &mut VisualTestContext) -> Vec<String> {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .filter(|element| element.label() == Some("Message"))
            .filter_map(|element| element.value().map(str::to_owned))
            .filter(|value| !value.is_empty())
            .collect()
    })
}

/// Up in a thread's empty reply box edits the user's latest reply there,
/// as Up in the channel's empty composer edits their latest message:
/// right after sending, with the caret still in the reply box. While only
/// the root is theirs it edits nothing here (the root is edited in its
/// channel), and with text typed Up stays in the text.
#[gpui_kit::test]
fn up_in_an_empty_reply_box_edits_my_latest_reply(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Message");
    cx.simulate_input("A thread to reply in");
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    // Shift+Up opens the thread of the latest message, caret in its reply box.
    cx.simulate_keystrokes("shift-up");
    settle(&mut cx);
    cx.simulate_keystrokes("up");
    settle(&mut cx);
    assert!(message_texts(&mut cx).is_empty(), "only the root is mine");
    for reply in ["First reply", "Second reply"] {
        cx.simulate_input(reply);
        cx.simulate_keystrokes("enter");
        settle(&mut cx);
    }
    cx.simulate_keystrokes("up");
    settle(&mut cx);
    assert_eq!(
        message_texts(&mut cx),
        ["Second reply"],
        "Up edits the latest reply"
    );
    cx.simulate_keystrokes("escape");
    settle(&mut cx);
    assert!(message_texts(&mut cx).is_empty(), "Escape leaves the edit");
    cx.simulate_input("not yet");
    cx.simulate_keystrokes("up");
    settle(&mut cx);
    assert!(
        !message_texts(&mut cx).contains(&"Second reply".to_owned()),
        "with text typed, Up stays in it"
    );
}

/// The same from a thread picked in Threads, which shows its own reply box
/// beside the list: clicked into while empty, Up edits the user's latest
/// reply in that thread. (One thread holds a draft, where Up stays in the
/// text; one has no reply of the user's.)
#[gpui_kit::test]
fn up_in_a_threads_reply_box_edits_my_latest_reply(cx: &mut TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    let mut cx = open(cx);
    click(&mut cx, "Threads");
    settle(&mut cx);
    let rows = cx.update(|window, _| window.find_all_by_label("Thread options").len());
    assert!(rows >= 2, "threads are listed");
    let mut edited = None;
    for row in 0..rows {
        // The row, left of its options button.
        let at = cx.update(|window, _| {
            window.find_all_by_label("Thread options")[row]
                .bounds()
                .center()
                - point(px(160.), px(0.))
        });
        click_at(&mut cx, at);
        settle(&mut cx);
        // The first is the header's options, which opens no thread.
        if find(&mut cx, "Message").is_none() {
            continue;
        }
        click(&mut cx, "Message");
        if !message_texts(&mut cx).is_empty() {
            continue; // a draft: Up is the text's
        }
        cx.simulate_keystrokes("up");
        settle(&mut cx);
        let texts = message_texts(&mut cx);
        if !texts.is_empty() {
            edited = Some(texts);
            break;
        }
    }
    let edited = edited.expect("Up edited the user's latest reply in a thread");
    assert_eq!(edited.len(), 1, "{edited:?}");
}

/// A thread's reply box previews the reply as the channel's composer does,
/// by its shortcut and by its toolbar button (#906).
#[gpui_kit::test]
fn a_reply_previews_like_a_message(cx: &mut TestAppContext) {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let mut main = None;
    let window = cx.add_window(|window, cx| {
        let view = matty_app::test_support::main_window(window, cx);
        main = Some(view.clone());
        Root(view)
    });
    let main = main.unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(&mut cx);
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| matty_app::test_support::reply_previewed(&main, cx))
    };

    cx.dispatch_action(matty_app::actions::FocusComposer);
    settle(&mut cx);
    cx.simulate_keystrokes("shift-up");
    settle(&mut cx);
    cx.simulate_input("**hi**");
    settle(&mut cx);
    assert!(!shown(&mut cx));

    cx.simulate_keystrokes(&primary("alt-p"));
    settle(&mut cx);
    assert!(shown(&mut cx), "the shortcut previews the reply");
    assert!(
        in_text_field(&mut cx),
        "with the caret still in the reply box"
    );

    // The reply box's own Preview button, right of the channel's.
    let button = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .filter(|element| element.label() == Some("Preview"))
            .map(|element| element.bounds().center())
            .max_by(|a, b| f32::from(a.x).total_cmp(&f32::from(b.x)))
            .expect("a Preview button")
    });
    click_at(&mut cx, button);
    assert!(!shown(&mut cx), "the button turns it off");
}

/// Cmd/Ctrl+Shift+P from the composer runs the command picked by name and
/// hands focus back to the composer, also after a second press of the
/// keys while the palette is open.
#[gpui_kit::test]
fn the_command_palette_runs_a_command_and_returns_to_the_composer(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.simulate_input("hi");
    settle(&mut cx);
    assert!(pinned(&mut cx));

    let palette = primary("shift-p");
    cx.simulate_keystrokes(&palette);
    settle(&mut cx);
    cx.simulate_keystrokes(&palette);
    settle(&mut cx);
    // The field takes focus on a frame a test window never asks for.
    click(&mut cx, "Search commands");
    assert!(
        find(&mut cx, "Mark channel read").is_none(),
        "Escape's rows stay out"
    );
    cx.simulate_input("toggle side");
    settle(&mut cx);
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert!(!pinned(&mut cx), "the sidebar is hidden");
    assert!(
        find(&mut cx, "Search commands").is_none(),
        "the palette closed"
    );

    cx.simulate_input("!");
    settle(&mut cx);
    assert_eq!(message(&mut cx), "hi!");
}

/// Cmd/Ctrl+Alt+F opens find in channel; typing finds, Enter steps to the
/// next older match, and Escape closes it and hands focus back to the
/// composer.
#[gpui_kit::test]
fn find_in_channel_opens_finds_and_closes_with_the_keyboard(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let keys = match Platform::current() {
        Platform::MacOs => "cmd-alt-f",
        Platform::Other => "ctrl-alt-f",
    };
    cx.simulate_keystrokes(keys);
    settle(&mut cx);
    assert!(find_open(&mut cx), "the find bar opened");
    // The field takes focus on a frame a test window never asks for.
    click(&mut cx, "Find in this channel");
    cx.simulate_input("design");
    settle(&mut cx);
    assert!(
        find(&mut cx, "1 of 2").is_some(),
        "two matches, the newest shown"
    );
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert!(
        find(&mut cx, "2 of 2").is_some(),
        "Enter went to the older one"
    );
    cx.simulate_keystrokes("escape");
    settle(&mut cx);
    assert!(!find_open(&mut cx), "Escape closed it");
    cx.simulate_input("hi");
    settle(&mut cx);
    assert_eq!(message(&mut cx), "hi");
}

fn find_open(cx: &mut VisualTestContext) -> bool {
    find(cx, "Find in this channel").is_some()
}

/// The composer's saved replies menu puts a reply at the cursor, and
/// saves what the composer holds as a new one.
#[gpui_kit::test]
fn a_saved_reply_goes_into_the_composer_and_a_draft_can_be_saved(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let replies = |cx: &mut VisualTestContext| {
        click(cx, "More formatting options");
        click(cx, "Saved replies");
    };
    replies(&mut cx);
    click(&mut cx, "Thanks, I'm on it!");
    assert_eq!(message(&mut cx), "Thanks, I'm on it!");

    cx.simulate_input(" Back at 3.");
    settle(&mut cx);
    replies(&mut cx);
    click(&mut cx, "Save message as a reply");
    replies(&mut cx);
    assert!(
        find(&mut cx, "Thanks, I'm on it! Back at 3.").is_some(),
        "the draft is a saved reply now"
    );
}

#[gpui_kit::test]
fn a_sent_preview_message_survives_a_channel_switch(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Message");
    cx.simulate_input("Review the mockups today");
    settle(&mut cx);
    click(&mut cx, "Send");
    assert!(message(&mut cx).is_empty());
    click(&mut cx, "random");
    click(&mut cx, "general");
    cx.simulate_keystrokes(match Platform::current() {
        Platform::MacOs => "cmd-alt-f",
        Platform::Other => "ctrl-alt-f",
    });
    settle(&mut cx);
    click(&mut cx, "Find in this channel");
    cx.simulate_input("Review the mockups today");
    settle(&mut cx);
    assert!(find(&mut cx, "1 of 1").is_some());
}

#[gpui_kit::test]
fn preview_drafts_include_new_messages_and_remove_deleted_ones(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Message");
    cx.simulate_input("An unsent message");
    settle(&mut cx);
    click(&mut cx, "Drafts");
    assert!(find(&mut cx, "Drafts (3)").is_some());
    click(&mut cx, "Draft options");
    click(&mut cx, "Delete");
    click(&mut cx, "Yes, delete");
    click(&mut cx, "general");
    assert!(message(&mut cx).is_empty());
}

#[gpui_kit::test]
fn send_stays_clickable_beside_saved_in_a_narrow_window(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.simulate_resize(gpui_kit::size(px(960.), px(680.)));
    settle(&mut cx);
    click(&mut cx, "Message");
    cx.simulate_input("Check the layout");
    settle(&mut cx);
    click(&mut cx, "Saved messages");
    assert_eq!(message(&mut cx), "Check the layout");
    click(&mut cx, "Send");
    assert_eq!(message(&mut cx), "");
}

#[gpui_kit::test]
fn hovering_my_message_keeps_the_transcript_still(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    // Arya's saved post sits immediately above Priya's message.
    let positions =
        |cx: &mut VisualTestContext| ["Arya, online", "Priya Nair"].map(|label| center(cx, label));
    let before = positions(&mut cx);
    hover(&mut cx, before[0] + point(px(180.), px(0.)));
    assert!(find(&mut cx, "Unsave").is_some());
    assert_eq!(positions(&mut cx), before);
    hover(&mut cx, AWAY);
    assert!(find(&mut cx, "Unsave").is_none());
    assert_eq!(positions(&mut cx), before);
}

#[gpui_kit::test]
fn my_messages_runs_a_search_and_clear_returns_to_the_field(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.simulate_keystrokes(&primary("shift-f"));
    settle(&mut cx);
    click(&mut cx, "My messages");
    assert_eq!(
        find(&mut cx, "Search messages")
            .and_then(|field| field.value().map(str::to_owned))
            .as_deref(),
        Some("from:arya")
    );
    click(&mut cx, "Clear search");
    assert!(find(&mut cx, "My messages").is_some());
    cx.simulate_input("design");
    settle(&mut cx);
    assert_eq!(
        find(&mut cx, "Search messages")
            .and_then(|field| field.value().map(str::to_owned))
            .as_deref(),
        Some("design")
    );
}

/// A thread's footer says when the last reply came, on screen and in its
/// name, as it did before it took Mattermost's look.
#[gpui_kit::test]
fn a_thread_footer_names_its_last_reply(cx: &mut TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    let mut cx = open(cx);
    let named = cx.update(|window, _| {
        window.elements().into_iter().any(|element| {
            element
                .label()
                .is_some_and(|label| label.starts_with("Open thread, 2 replies, Last reply "))
        })
    });
    assert!(named, "the footer's name includes when the last reply came");
}

/// The text being edited: the "Message" field that isn't the empty
/// composer.
fn editing(cx: &mut VisualTestContext) -> Option<String> {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .filter(|element| element.label() == Some("Message"))
            .filter_map(|element| element.value().map(str::to_owned))
            .find(|value| !value.is_empty())
    })
}

/// Clicks into the text being edited.
fn click_editing(cx: &mut VisualTestContext) {
    use gpui_kit::test::TestQueryExt as _;
    let at = cx
        .update(|window, _| {
            window
                .elements()
                .into_iter()
                .filter(|element| element.label() == Some("Message"))
                .find(|element| element.value().is_some_and(|value| !value.is_empty()))
                .map(|element| element.bounds().center())
        })
        .expect("a message is being edited");
    click_at(cx, at);
}

/// The post Undo is offered beside, after an edit.
fn undo_offered(cx: &mut VisualTestContext) -> Option<gpui_kit::SharedString> {
    cx.update(|_, cx| matty_app::edit_undo::offered_post(cx))
}

/// Undo for an edit is offered beside the message, not in a toast over the
/// composer (the toast is gone), and Cmd/Ctrl+Z in the empty composer
/// does the same; a screen reader hears so. It puts the old text back,
/// and goes by itself after a while or when the user moves on. (The Undo
/// button sits inside the message's text, where element queries don't
/// reach; the keys run the same undo.)
#[gpui_kit::test]
fn an_edit_offers_undo_beside_the_message(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Message");
    cx.simulate_keystrokes("up");
    settle(&mut cx);
    let original = editing(&mut cx).expect("Up edits the last message");
    click_editing(&mut cx);
    cx.simulate_keystrokes(&primary("a"));
    cx.simulate_input("Moved to Thursday");
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert!(editing(&mut cx).is_none(), "Enter saved the edit");
    assert!(find(&mut cx, "Message edited").is_none(), "no toast");
    assert!(undo_offered(&mut cx).is_some(), "Undo is offered");
    let keys = matty_app::actions::shortcut_for("Undo edit").unwrap();
    let notice = format!("Message edited. {keys} in the empty message box undoes it.");
    assert!(find(&mut cx, &notice).is_some(), "a screen reader hears it");
    click(&mut cx, "Message");
    cx.simulate_keystrokes(&primary("z"));
    settle(&mut cx);
    assert!(undo_offered(&mut cx).is_none(), "Undo is used once");
    assert!(find(&mut cx, &notice).is_none());
    click(&mut cx, "Message");
    cx.simulate_keystrokes("up");
    settle(&mut cx);
    assert_eq!(editing(&mut cx), Some(original), "the old text is back");

    click_editing(&mut cx);
    cx.simulate_keystrokes(&primary("a"));
    cx.simulate_input("Moved to Friday");
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert!(undo_offered(&mut cx).is_some());
    cx.executor()
        .advance_clock(matty_app::edit_undo::SHOWN_FOR + Duration::from_secs(1));
    settle(&mut cx);
    assert!(undo_offered(&mut cx).is_none(), "Undo goes by itself");

    // Sending a message is moving on.
    cx.simulate_keystrokes("up");
    settle(&mut cx);
    click_editing(&mut cx);
    cx.simulate_keystrokes(&primary("a"));
    cx.simulate_input("Moved to Monday");
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert!(undo_offered(&mut cx).is_some());
    click(&mut cx, "Message");
    cx.simulate_input("See you then");
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert!(undo_offered(&mut cx).is_none(), "sending takes Undo away");
}

/// Undo can't put back the text from before an edit over a newer one made
/// in a pop-out (A to B here, then B to C there, within the ten seconds):
/// the pop-out's edit takes the main window's Undo away.
#[gpui_kit::test]
fn an_edit_in_a_pop_out_takes_the_main_windows_undo_away(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Message");
    cx.simulate_keystrokes("up");
    settle(&mut cx);
    click_editing(&mut cx);
    cx.simulate_keystrokes(&primary("a"));
    cx.simulate_input("Moved to Thursday");
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert!(undo_offered(&mut cx).is_some(), "A to B offers Undo");

    let before = cx.update(|_, cx| cx.windows());
    click(&mut cx, "Message");
    cx.simulate_keystrokes(&primary("shift-o"));
    settle(&mut cx);
    let popped = cx
        .update(|_, cx| cx.windows())
        .into_iter()
        .find(|window| !before.contains(window))
        .expect("the channel popped out");
    let mut pop = VisualTestContext::from_window(popped, &cx.cx);
    pop.update(|window, _| window.activate_window());
    settle(&mut pop);
    click(&mut pop, "Message");
    pop.simulate_keystrokes("up");
    settle(&mut pop);
    click_editing(&mut pop);
    pop.simulate_keystrokes(&primary("a"));
    pop.simulate_input("Moved to Friday");
    pop.simulate_keystrokes("enter");
    settle(&mut pop);
    assert!(
        undo_offered(&mut cx).is_none(),
        "B to C in the pop-out takes Undo away"
    );

    cx.update(|window, _| window.activate_window());
    click(&mut cx, "Message");
    cx.simulate_keystrokes(&primary("z"));
    settle(&mut cx);
    cx.simulate_keystrokes("up");
    settle(&mut cx);
    assert_eq!(
        editing(&mut cx).as_deref(),
        Some("Moved to Thursday"),
        "Ctrl/Cmd+Z put nothing back"
    );
}

/// The last control labelled `label`: a dialog draws over the window, after
/// it.
fn last(cx: &mut VisualTestContext, label: &str) -> Point<Pixels> {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .rev()
            .find(|element| element.label() == Some(label))
            .map(|element| element.bounds().center())
    })
    .unwrap_or_else(|| panic!("nothing is labelled {label:?}"))
}

/// Settings is a panel over the window, not a window of its own: Ctrl+,
/// from the composer opens it with its sections beside the page; Esc
/// clears a search before it closes it; a click beside the panel and its
/// close button close it too, and the composer has the caret again.
#[gpui_kit::test]
fn settings_opens_over_the_window_and_closes_like_a_dialog(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.simulate_resize(gpui_kit::size(px(1200.), px(800.)));
    settle(&mut cx);
    let windows = cx.update(|_, cx| cx.windows().len());
    let open_settings = |cx: &mut VisualTestContext| {
        click(cx, "Message");
        cx.simulate_keystrokes(&primary(","));
        settle(cx);
        assert!(find(cx, "Search settings").is_some(), "Settings opened");
    };
    let shown = |cx: &mut VisualTestContext| find(cx, "Search settings").is_some();

    open_settings(&mut cx);
    assert_eq!(cx.update(|_, cx| cx.windows().len()), windows);
    // The sections sit beside the page at this size, not behind a menu.
    assert!(find(&mut cx, "Appearance").is_some());
    cx.simulate_keystrokes(&primary("f"));
    cx.simulate_input("theme");
    settle(&mut cx);
    assert_eq!(
        find(&mut cx, "Search settings")
            .and_then(|field| field.value().map(str::to_owned))
            .as_deref(),
        Some("theme")
    );
    cx.simulate_keystrokes("escape");
    settle(&mut cx);
    assert!(shown(&mut cx), "the first Esc clears the search");
    cx.simulate_keystrokes("escape");
    settle(&mut cx);
    assert!(!shown(&mut cx), "the second closes Settings");
    assert!(in_text_field(&mut cx), "the caret is back in the composer");

    open_settings(&mut cx);
    click_at(&mut cx, point(px(30.), px(400.)));
    assert!(!shown(&mut cx), "a click beside the panel closes it");

    open_settings(&mut cx);
    let close = last(&mut cx, "Close");
    click_at(&mut cx, close);
    assert!(!shown(&mut cx), "its close button closes it");
}

#[gpui_kit::test]
fn dismissing_emoji_over_a_reply_footer_only_closes_the_picker(cx: &mut TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    let mut cx = open(cx);
    let footer = cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .find(|el| {
                el.label()
                    .is_some_and(|name| name.starts_with("Open thread, 2 replies"))
            })
            .expect("a thread footer")
            .bounds()
            .center()
    });
    click(&mut cx, "Emoji");
    assert!(find(&mut cx, ":grinning:").is_some());
    click_at(&mut cx, footer);
    assert!(find(&mut cx, ":grinning:").is_none());
    assert!(find(&mut cx, "Expand").is_none());
    click_at(&mut cx, footer);
    assert!(find(&mut cx, "Expand").is_some());
}

fn right_click_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    settle(cx);
}

fn copied_image(cx: &mut VisualTestContext) -> bool {
    cx.read_from_clipboard().is_some_and(|item| {
        item.entries()
            .iter()
            .any(|entry| matches!(entry, gpui_kit::ClipboardEntry::Image(_)))
    })
}

/// In the image viewer a right-click on the picture offers Copy image,
/// which puts the picture on the clipboard, and the viewer stays open.
#[gpui_kit::test]
fn a_right_click_in_the_image_viewer_copies_the_image(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    // The newest message, Lena's, has the pictures: select it from the
    // composer and open its images.
    click(&mut cx, "Message");
    cx.simulate_keystrokes("shift-tab enter");
    settle(&mut cx);
    assert!(find(&mut cx, "Close").is_some(), "the viewer opened");
    let viewport = cx.update(|window, _| window.viewport_size());
    right_click_at(&mut cx, point(viewport.width / 2., viewport.height / 2.));
    let copy = last(&mut cx, "Copy image");
    click_at(&mut cx, copy);
    assert!(
        copied_image(&mut cx),
        "Copy image put the picture on the clipboard"
    );
    assert!(find(&mut cx, "Close").is_some(), "the viewer stays open");
}

/// The viewer opened from the keyboard has the picture focused: Shift+F10
/// offers Copy image there and then, Escape closes only the menu, and Copy
/// image chosen with Enter copies the picture.
#[gpui_kit::test]
fn the_image_viewers_menu_opens_from_the_keyboard(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Message");
    cx.simulate_keystrokes("shift-tab enter");
    settle(&mut cx);
    assert!(find(&mut cx, "Close").is_some(), "the viewer opened");
    cx.simulate_keystrokes("shift-f10");
    settle(&mut cx);
    assert!(
        find(&mut cx, "Copy image").is_some(),
        "Shift+F10 offers Copy image"
    );
    cx.simulate_keystrokes("escape");
    settle(&mut cx);
    assert!(
        find(&mut cx, "Copy image").is_none(),
        "Escape closes the menu"
    );
    assert!(
        find(&mut cx, "Close").is_some(),
        "and leaves the viewer open"
    );
    cx.simulate_keystrokes("shift-f10");
    settle(&mut cx);
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert!(
        copied_image(&mut cx),
        "Copy image put the picture on the clipboard"
    );
    cx.simulate_keystrokes("escape");
    settle(&mut cx);
    assert!(find(&mut cx, "Close").is_none(), "Escape closes the viewer");
}
