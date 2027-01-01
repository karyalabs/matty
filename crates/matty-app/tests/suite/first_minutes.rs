//! What someone does in the first minutes with the window, done the way
//! they do it: with the pointer and the keyboard, not by dispatching an
//! action. Each of these was broken while every test that dispatched its
//! action passed. `docs/journeys/first-minutes.md` lists the same walk for a
//! person.

use crate::common::{self, Drive, click, reader};
use std::time::Duration;

use gpui_kit::{
    Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
};

fn open(cx: &mut TestAppContext) -> VisualTestContext {
    let (_, mut cx) = common::active_view(cx, "1");
    cx.settle();
    cx
}

fn hover(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.settle();
}

/// The sidebar is in the window's layout (its resize handle is there), not
/// hidden and not floating over the channel.
fn pinned(cx: &mut VisualTestContext) -> bool {
    cx.find("Resize sidebar").is_some()
}

/// The sidebar's rows are on screen, pinned or peeking.
fn listed(cx: &mut VisualTestContext) -> bool {
    cx.find("general, current destination").is_some()
}

/// The pointer far from the sidebar, its edge and the header.
const AWAY: Point<Pixels> = point(px(1200.), px(600.));

/// History stays at the opposite edge from the toggle across a peek. Click
/// their original positions to exercise the history state in both hosts.
#[gpui_kit::test]
fn navigation_stays_at_both_edges_when_the_sidebar_moves(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let positions = |cx: &mut VisualTestContext| {
        ["Toggle sidebar", "Back", "Forward"].map(|label| cx.center(label))
    };
    let pinned_positions = positions(&mut cx);
    let [toggle, back, forward] = pinned_positions;
    assert_eq!(toggle.y, back.y);
    assert_eq!(back.y, forward.y);
    assert_eq!(forward.x - back.x, px(30.));
    // macOS reserves space for the traffic lights only on the left.
    let right = px(matty_app::settings::SIDEBAR_DEFAULT);
    let arrow = cx.find("Forward").unwrap();
    assert_eq!(right - arrow.bounds().right(), px(8.));
    click(&mut cx, "random");
    cx.click_at(back);
    assert!(listed(&mut cx));
    cx.click_at(toggle);
    hover(&mut cx, AWAY);
    assert_eq!(positions(&mut cx), pinned_positions);
    cx.click_at(forward);
    hover(&mut cx, toggle);
    assert_eq!(positions(&mut cx), pinned_positions);
    assert!(cx.find("random, current destination").is_some());
    cx.click_at(toggle);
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
    let toggle = cx.center("Toggle sidebar");
    hover(&mut cx, toggle);
    assert!(listed(&mut cx), "resting on the button peeks the sidebar");
    assert!(!pinned(&mut cx), "a peek floats; it does not pin");
    let row = cx.find("general, current destination").unwrap();
    let button = cx.find("Toggle sidebar").unwrap();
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
    cx.click_at(toggle);
    assert!(pinned(&mut cx), "a click on the button pins the sidebar");
    assert!(listed(&mut cx));

    // Pinned, the button is still under the pointer (#906): a second click
    // hides the sidebar again instead of opening the server menu.
    let docked = cx.find("Toggle sidebar").unwrap();
    assert!(
        docked.bounds().contains(&toggle),
        "the docked sidebar's toggle is where the pointer pinned it"
    );
    // On one line with Back and Forward, docked or hidden: on macOS the
    // docked toggle once sat 8 px above them in the traffic-light strip.
    let back = cx.center("Back");
    let docked = docked.bounds().center();
    assert!(
        (docked.y - back.y).abs() <= px(1.) && (toggle.y - back.y).abs() <= px(1.),
        "Toggle sidebar ({docked:?} docked, {toggle:?} hidden) and Back ({back:?}) share a line"
    );
    cx.click_at(toggle);
    hover(&mut cx, AWAY);
    assert!(!pinned(&mut cx), "the second click hides the sidebar");
}

/// A peek ends when the pointer leaves, and a row clicked in it opens.
#[gpui_kit::test]
fn a_peeked_sidebar_leaves_with_the_pointer_and_opens_what_is_clicked(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Toggle sidebar");
    hover(&mut cx, AWAY);

    let toggle = cx.center("Toggle sidebar");
    hover(&mut cx, toggle);
    // From the button down onto the sidebar: it stays.
    let row = cx.center("random");
    hover(&mut cx, row);
    assert!(listed(&mut cx), "the peek holds while the pointer is on it");

    cx.click_at(row);
    assert!(
        cx.find("random, current destination").is_some(),
        "the clicked channel opened"
    );
    hover(&mut cx, AWAY);
    assert!(
        cx.find("random, current destination").is_none(),
        "the peek leaves with the pointer"
    );
    assert!(!pinned(&mut cx));
}

/// Cmd/Ctrl+B is Bold in a message and shows or hides the sidebar anywhere
/// else, and Cmd/Ctrl+Shift+D does so from anywhere.
#[gpui_kit::test]
fn the_sidebar_keys_hide_and_show_it(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let (b, shift_d) = ("secondary-b", "secondary-shift-d");

    cx.update(|window, cx| window.blur(cx));
    cx.settle();
    cx.press_and_settle(b);
    assert!(!pinned(&mut cx), "{b} hides the sidebar");
    cx.press_and_settle(b);
    assert!(pinned(&mut cx), "{b} shows it again");

    // With the caret in the composer the key is Bold.
    cx.dispatch_action(matty_app::actions::FocusComposer);
    cx.settle();
    assert!(cx.in_text_field());
    cx.press_and_settle(b);
    assert!(pinned(&mut cx), "{b} is Bold while typing");
    assert_eq!(cx.message(), "****");

    cx.press_and_settle(shift_d);
    assert!(!pinned(&mut cx), "{shift_d} hides the sidebar while typing");
    cx.press_and_settle(shift_d);
    assert!(pinned(&mut cx), "{shift_d} shows it again");
}

/// After a click on a header button focus rests on the window, and what is
/// typed next went nowhere. It goes to the composer.
#[gpui_kit::test]
fn typing_after_a_click_on_a_button_goes_to_the_composer(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Channel info");
    assert!(!cx.in_text_field(), "the click left the composer");

    cx.write_and_settle("hi");
    assert_eq!(cx.message(), "hi");
    assert!(cx.in_text_field(), "and the caret is in the composer");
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
        let expand = cx.center("Expand");
        point(expand.x - px(120.), expand.y)
    };

    let mut cx = open(cx);
    click(&mut cx, "Channel info");
    let at = header(&mut cx);
    cx.click_at(at);
    assert!(in_pane(&mut cx) && !cx.in_text_field());
    cx.write_and_settle("hi");
    assert_eq!(cx.message(), "hi", "beside a listing: the channel");
    assert!(!in_pane(&mut cx) && cx.in_text_field());

    cx.simulate_keystrokes("secondary-a");
    cx.press_and_settle("backspace shift-up");
    let at = header(&mut cx);
    cx.click_at(at);
    assert!(in_pane(&mut cx) && !cx.in_text_field());
    cx.write_and_settle("ok");
    assert!(
        in_pane(&mut cx) && cx.in_text_field(),
        "in a thread: its reply box"
    );
    assert_eq!(cx.message(), "", "and not the channel's composer");
}

/// The right pane's Expand button and its shortcut did nothing.
#[gpui_kit::test]
fn the_right_pane_expands_over_the_channel_and_back(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let destinations = |cx: &mut VisualTestContext| {
        ["Recent mentions", "Saved messages"].map(|label| cx.center(label))
    };
    let original = destinations(&mut cx);
    click(&mut cx, "Channel info");
    assert!(cx.find("Message").is_some());
    assert_eq!(destinations(&mut cx), original);

    let expand = cx.center("Expand");
    cx.click_at(expand);
    assert!(
        cx.find("Message").is_none(),
        "the pane takes the channel's place"
    );
    assert_eq!(
        cx.center("Collapse"),
        expand,
        "Collapse is where Expand was, so a second click undoes the first"
    );
    assert_eq!(destinations(&mut cx), original);
    click(&mut cx, "Collapse");
    assert!(cx.find("Message").is_some(), "and gives it back");

    // Shift with the period key arrives as ">" without Shift on macOS and
    // Linux, and as ">" with Shift in a browser.
    for keys in ["secondary->", "secondary-shift->"] {
        cx.press_and_settle(keys);
        assert!(cx.find("Message").is_none(), "{keys} expands the pane");
        cx.press_and_settle(keys);
        assert!(cx.find("Message").is_some(), "{keys} collapses it");
    }
}

/// A thread opened to reply puts the caret in its reply box.
#[gpui_kit::test]
fn opening_a_thread_to_reply_focuses_the_reply_box(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.dispatch_action(matty_app::actions::FocusComposer);
    cx.settle();
    // A post added after startup is absent from the original fixtures.
    cx.simulate_input("A new conversation");
    cx.press_and_settle("enter");
    cx.press_and_settle("shift-up");
    let stack = cx.update(|window, _| window.context_stack());
    let has = |name: &str| stack.iter().any(|context| context.contains(name));
    assert!(
        has(matty_app::actions::RIGHT_PANE) && has("Input"),
        "focus is not in the reply box: {stack:?}"
    );
    cx.write_and_settle("on it");
    assert_eq!(cx.message(), "", "the channel's composer is untouched");
}

/// The text of every message box with text in it: an edit shows its
/// message's text in one.
fn message_texts(cx: &mut VisualTestContext) -> Vec<String> {
    let mut boxes = cx.all("Message");
    boxes.extend(cx.all("Reply to thread"));
    let texts = boxes.iter().filter_map(|element| element.value());
    let texts = texts.filter(|text| !text.is_empty());
    texts.map(str::to_owned).collect()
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
    cx.press_and_settle("enter");
    // Shift+Up opens the thread of the latest message, caret in its reply box.
    cx.press_and_settle("shift-up");
    cx.press_and_settle("up");
    assert!(message_texts(&mut cx).is_empty(), "only the root is mine");
    for reply in ["First reply", "Second reply"] {
        cx.simulate_input(reply);
        cx.press_and_settle("enter");
    }
    cx.press_and_settle("up");
    assert_eq!(
        message_texts(&mut cx),
        ["Second reply"],
        "Up edits the latest reply"
    );
    cx.press_and_settle("escape");
    assert!(message_texts(&mut cx).is_empty(), "Escape leaves the edit");
    cx.simulate_input("not yet");
    cx.press_and_settle("up");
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
    let mut cx = open(cx);
    click(&mut cx, "Threads");
    cx.settle();
    let rows = cx.all("Thread options").len();
    assert!(rows >= 2, "threads are listed");
    let mut edited = None;
    for row in 0..rows {
        // The row, left of its options button.
        let options = cx.all("Thread options")[row].bounds().center();
        cx.click_at(options - point(px(160.), px(0.)));
        cx.settle();
        // The first is the header's options, which opens no thread.
        if cx.find("Reply to thread").is_none() {
            continue;
        }
        click(&mut cx, "Reply to thread");
        if !message_texts(&mut cx).is_empty() {
            continue; // a draft: Up is the text's
        }
        cx.press_and_settle("up");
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
    let (main, mut cx) = common::active_view(cx, "1");
    cx.settle();
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| matty_app::test_support::reply_previewed(&main, cx))
    };

    cx.dispatch_action(matty_app::actions::FocusComposer);
    cx.settle();
    cx.press_and_settle("shift-up");
    cx.write_and_settle("**hi**");
    assert!(!shown(&mut cx));

    cx.press_and_settle("secondary-alt-p");
    assert!(shown(&mut cx), "the shortcut previews the reply");
    assert!(cx.in_text_field(), "with the caret still in the reply box");

    // The reply box's own Preview button, right of the channel's.
    let buttons = cx.all("Preview");
    let places = buttons.iter().map(|button| button.bounds().center());
    let button = places.max_by(|a, b| f32::from(a.x).total_cmp(&f32::from(b.x)));
    cx.click_at(button.expect("a Preview button"));
    assert!(!shown(&mut cx), "the button turns it off");
}

/// Cmd/Ctrl+Shift+P from the composer runs the command picked by name and
/// hands focus back to the composer, also after a second press of the
/// keys while the palette is open.
#[gpui_kit::test]
fn the_command_palette_runs_a_command_and_returns_to_the_composer(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.write_and_settle("hi");
    assert!(pinned(&mut cx));

    let palette = "secondary-shift-p";
    cx.press_and_settle(palette);
    cx.press_and_settle(palette);
    // The field takes focus on a frame a test window never asks for.
    click(&mut cx, "Search commands");
    assert!(
        cx.find("Mark channel read").is_none(),
        "Escape's rows stay out"
    );
    cx.write_and_settle("toggle side");
    cx.press_and_settle("enter");
    assert!(!pinned(&mut cx), "the sidebar is hidden");
    assert!(cx.find("Search commands").is_none(), "the palette closed");

    cx.write_and_settle("!");
    assert_eq!(cx.message(), "hi!");
}

/// The names of the open dialogs.
fn dialogs(cx: &mut VisualTestContext) -> Vec<String> {
    let tree = reader::tree(cx);
    let nodes = tree.reached().into_iter();
    let dialogs = nodes.filter(|node| node.role().ends_with("Dialog"));
    dialogs.map(|node| node.label().to_owned()).collect()
}

/// The palette shows the keys beside each command, so they are pressed while
/// it is open. What they open takes its place and the typing, and is not
/// drawn behind it.
#[gpui_kit::test]
fn a_shortcut_closes_the_palette_or_switcher_it_is_pressed_in(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    for list in ["secondary-shift-p", "secondary-k"] {
        for (keys, dialog) in [
            ("secondary-shift-n", "Create channel"),
            ("secondary-shift-j", "Browse channels"),
            ("secondary-shift-k", "New message"),
        ] {
            cx.press_and_settle(list);
            assert_eq!(dialogs(&mut cx).len(), 1, "{list} opened");
            cx.press_and_settle(keys);
            assert_eq!(dialogs(&mut cx), [dialog], "{keys} in {list}");
            cx.press_and_settle("escape");
            assert!(dialogs(&mut cx).is_empty(), "Escape closes {dialog}");
        }
    }
    for (first, second, name) in [
        ("secondary-shift-p", "secondary-k", "Quick switcher"),
        ("secondary-k", "secondary-shift-p", "Command palette"),
    ] {
        cx.press_and_settle(first);
        cx.press_and_settle(second);
        assert_eq!(dialogs(&mut cx), [name]);
        cx.press_and_settle("escape");
    }
}

/// Cmd/Ctrl+Alt+F opens find in channel; typing finds, Enter steps to the
/// next older match, and Escape closes it and hands focus back to the
/// composer.
#[gpui_kit::test]
fn find_in_channel_opens_finds_and_closes_with_the_keyboard(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.press_and_settle("secondary-alt-f");
    assert!(find_open(&mut cx), "the find bar opened");
    // The field takes focus on a frame a test window never asks for.
    click(&mut cx, "Find in this channel");
    cx.write_and_settle("design");
    assert!(cx.find("1 of 2").is_some(), "two matches, the newest shown");
    cx.press_and_settle("enter");
    assert!(cx.find("2 of 2").is_some(), "Enter went to the older one");
    cx.press_and_settle("escape");
    assert!(!find_open(&mut cx), "Escape closed it");
    cx.write_and_settle("hi");
    assert_eq!(cx.message(), "hi");
}

fn find_open(cx: &mut VisualTestContext) -> bool {
    cx.find("Find in this channel").is_some()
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
    assert_eq!(cx.message(), "Thanks, I'm on it!");

    cx.write_and_settle(" Back at 3.");
    replies(&mut cx);
    click(&mut cx, "Save message as a reply");
    replies(&mut cx);
    assert!(
        cx.find("Thanks, I'm on it! Back at 3.").is_some(),
        "the draft is a saved reply now"
    );
}

#[gpui_kit::test]
fn a_sent_preview_message_survives_a_channel_switch(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Message");
    cx.write_and_settle("Review the mockups today");
    click(&mut cx, "Send");
    assert!(cx.message().is_empty());
    click(&mut cx, "random");
    click(&mut cx, "general");
    cx.press_and_settle("secondary-alt-f");
    click(&mut cx, "Find in this channel");
    cx.write_and_settle("Review the mockups today");
    assert!(cx.find("1 of 1").is_some());
}

#[gpui_kit::test]
fn preview_drafts_include_new_messages_and_remove_deleted_ones(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Message");
    cx.write_and_settle("An unsent message");
    click(&mut cx, "Drafts");
    assert!(cx.find("Drafts (3)").is_some());
    click(&mut cx, "Draft options");
    click(&mut cx, "Delete");
    click(&mut cx, "Yes, delete");
    click(&mut cx, "general");
    assert!(cx.message().is_empty());
}

#[gpui_kit::test]
fn send_stays_clickable_beside_saved_in_a_narrow_window(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.simulate_resize(gpui_kit::size(px(960.), px(680.)));
    cx.settle();
    click(&mut cx, "Message");
    cx.write_and_settle("Check the layout");
    click(&mut cx, "Saved messages");
    assert_eq!(cx.message(), "Check the layout");
    click(&mut cx, "Send");
    assert_eq!(cx.message(), "");
}

#[gpui_kit::test]
fn hovering_my_message_keeps_the_transcript_still(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    // Arya's saved post sits immediately above Priya's message.
    let positions =
        |cx: &mut VisualTestContext| ["Arya, online", "Priya Nair"].map(|label| cx.center(label));
    let before = positions(&mut cx);
    hover(&mut cx, before[0] + point(px(180.), px(0.)));
    assert!(cx.find("Unsave").is_some());
    assert_eq!(positions(&mut cx), before);
    hover(&mut cx, AWAY);
    assert!(cx.find("Unsave").is_none());
    assert_eq!(positions(&mut cx), before);
}

#[gpui_kit::test]
fn the_find_key_opens_an_empty_search_field(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    assert!(cx.find("Search messages").is_none());
    cx.press_and_settle("secondary-f");
    let field = cx.find("Search messages").expect("the search opened");
    assert_eq!(field.value(), Some(""));
}

#[gpui_kit::test]
fn my_messages_runs_a_search_and_clear_returns_to_the_field(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.press_and_settle("secondary-shift-f");
    click(&mut cx, "My messages");
    assert_eq!(cx.value("Search messages").as_deref(), Some("from:arya"));
    click(&mut cx, "Clear search");
    assert!(cx.find("My messages").is_some());
    cx.write_and_settle("design");
    assert_eq!(cx.value("Search messages").as_deref(), Some("design"));
}

/// A thread's footer says when the last reply came, on screen and in its
/// name, as it did before it took Mattermost's look.
#[gpui_kit::test]
fn a_thread_footer_names_its_last_reply(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let named = |label: &String| label.starts_with("Open thread, 2 replies, Last reply ");
    assert!(
        cx.labels().iter().any(named),
        "the footer's name includes when the last reply came"
    );
}

/// The text being edited: the "Message" field that isn't the empty
/// composer.
fn editing(cx: &mut VisualTestContext) -> Option<String> {
    message_texts(cx).into_iter().next()
}

/// Clicks into the text being edited.
fn click_editing(cx: &mut VisualTestContext) {
    let mut boxes = cx.all("Message").into_iter();
    let edited = boxes.find(|element| element.value().is_some_and(|value| !value.is_empty()));
    cx.click_at(edited.expect("a message is being edited").bounds().center());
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
    cx.press_and_settle("up");
    let original = editing(&mut cx).expect("Up edits the last message");
    click_editing(&mut cx);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Moved to Thursday");
    cx.press_and_settle("enter");
    assert!(editing(&mut cx).is_none(), "Enter saved the edit");
    assert!(undo_offered(&mut cx).is_some(), "Undo is offered");
    let keys = matty_app::actions::shortcut_for("Undo edit").unwrap();
    let notice = format!("Message edited. {keys} in the empty message box undoes it.");
    assert!(cx.find(&notice).is_some(), "a screen reader hears it");
    click(&mut cx, "Message");
    cx.press_and_settle("secondary-z");
    assert!(undo_offered(&mut cx).is_none(), "Undo is used once");
    assert!(cx.find(&notice).is_none());
    click(&mut cx, "Message");
    cx.press_and_settle("up");
    assert_eq!(editing(&mut cx), Some(original), "the old text is back");

    click_editing(&mut cx);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Moved to Friday");
    cx.press_and_settle("enter");
    assert!(undo_offered(&mut cx).is_some());
    cx.executor()
        .advance_clock(matty_app::edit_undo::SHOWN_FOR + Duration::from_secs(1));
    cx.settle();
    assert!(undo_offered(&mut cx).is_none(), "Undo goes by itself");

    // Sending a message is moving on.
    cx.press_and_settle("up");
    click_editing(&mut cx);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Moved to Monday");
    cx.press_and_settle("enter");
    assert!(undo_offered(&mut cx).is_some());
    click(&mut cx, "Message");
    cx.simulate_input("See you then");
    cx.press_and_settle("enter");
    assert!(undo_offered(&mut cx).is_none(), "sending takes Undo away");
}

/// Undo can't put back the text from before an edit over a newer one made
/// in a pop-out (A to B here, then B to C there, within the ten seconds):
/// the pop-out's edit takes the main window's Undo away.
#[gpui_kit::test]
fn an_edit_in_a_pop_out_takes_the_main_windows_undo_away(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Message");
    cx.press_and_settle("up");
    click_editing(&mut cx);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Moved to Thursday");
    cx.press_and_settle("enter");
    assert!(undo_offered(&mut cx).is_some(), "A to B offers Undo");

    let before = cx.update(|_, cx| cx.windows());
    click(&mut cx, "Message");
    cx.press_and_settle("secondary-shift-o");
    let popped = cx
        .update(|_, cx| cx.windows())
        .into_iter()
        .find(|window| !before.contains(window))
        .expect("the channel popped out");
    let mut pop = VisualTestContext::from_window(popped, &cx.cx);
    pop.update(|window, _| window.activate_window());
    pop.settle();
    click(&mut pop, "Message");
    pop.simulate_keystrokes("up");
    pop.settle();
    click_editing(&mut pop);
    pop.simulate_keystrokes("secondary-a");
    pop.simulate_input("Moved to Friday");
    pop.simulate_keystrokes("enter");
    pop.settle();
    assert!(
        undo_offered(&mut cx).is_none(),
        "B to C in the pop-out takes Undo away"
    );

    cx.update(|window, _| window.activate_window());
    click(&mut cx, "Message");
    cx.press_and_settle("secondary-z");
    cx.press_and_settle("up");
    assert_eq!(
        editing(&mut cx).as_deref(),
        Some("Moved to Thursday"),
        "Ctrl/Cmd+Z put nothing back"
    );
}

/// Settings is a panel over the window, not a window of its own: Ctrl+,
/// from the composer opens it with its sections beside the page; Esc
/// clears a search before it closes it; a click beside the panel and its
/// close button close it too, and the composer has the caret again.
#[gpui_kit::test]
fn settings_opens_over_the_window_and_closes_like_a_dialog(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.simulate_resize(gpui_kit::size(px(1200.), px(800.)));
    cx.settle();
    let windows = cx.update(|_, cx| cx.windows().len());
    let open_settings = |cx: &mut VisualTestContext| {
        click(cx, "Message");
        cx.press_and_settle("secondary-,");
        assert!(cx.find("Search settings").is_some(), "Settings opened");
    };
    let shown = |cx: &mut VisualTestContext| cx.find("Search settings").is_some();

    open_settings(&mut cx);
    assert_eq!(cx.update(|_, cx| cx.windows().len()), windows);
    // The sections sit beside the page at this size, not behind a menu.
    assert!(cx.find("Appearance").is_some());
    cx.simulate_keystrokes("secondary-f");
    cx.write_and_settle("theme");
    assert_eq!(cx.value("Search settings").as_deref(), Some("theme"));
    cx.press_and_settle("escape");
    assert!(shown(&mut cx), "the first Esc clears the search");
    cx.press_and_settle("escape");
    assert!(!shown(&mut cx), "the second closes Settings");
    assert!(cx.in_text_field(), "the caret is back in the composer");

    open_settings(&mut cx);
    cx.click_at(point(px(30.), px(400.)));
    assert!(!shown(&mut cx), "a click beside the panel closes it");

    open_settings(&mut cx);
    let close = cx.last("Close");
    cx.click_at(close);
    assert!(!shown(&mut cx), "its close button closes it");
}

#[gpui_kit::test]
fn dismissing_emoji_over_a_reply_footer_only_closes_the_picker(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let footer = cx.place_of("a thread footer", |name| {
        name.starts_with("Open thread, 2 replies")
    });
    let footer = footer.center();
    click(&mut cx, "Emoji");
    assert!(cx.find(":grinning:").is_some());
    cx.click_at(footer);
    assert!(cx.find(":grinning:").is_none());
    assert!(cx.find("Expand").is_none());
    cx.click_at(footer);
    assert!(cx.find("Expand").is_some());
}

/// A shortcut over the open emoji picker: the picker closes, what the
/// shortcut opens has the keys, and the message box has them after.
#[gpui_kit::test]
fn a_shortcut_over_the_emoji_picker_closes_it(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    for keys in [
        "secondary-k",
        "secondary-shift-k",
        "secondary-/",
        "secondary-shift-l",
        "secondary-alt-f",
        "shift-escape",
    ] {
        for tab in [false, true] {
            click(&mut cx, "Emoji");
            assert!(cx.find(":grinning:").is_some(), "{keys}: the picker opened");
            if tab {
                cx.press_and_settle("tab");
            }
            cx.press_and_settle(keys);
            assert!(cx.find(":grinning:").is_none(), "{keys}: the picker closed");
            cx.press_and_settle("escape");
            assert!(cx.in_text_field(), "{keys}: back in the message box");
        }
    }
    // The picker's own keys leave it open.
    click(&mut cx, "Emoji");
    cx.write_and_settle("grin");
    cx.press_and_settle("secondary-a");
    cx.press_and_settle("shift-left");
    assert!(cx.find("Search emoji").is_some());

    cx.press_and_settle("secondary-k");
    cx.write_and_settle("random");
    cx.press_and_settle("enter");
    assert_eq!(cx.open_row(), "random", "the switcher had the keys");
}

fn right_click_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    cx.settle();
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
    cx.press_and_settle("shift-tab enter");
    assert!(cx.find("Close").is_some(), "the viewer opened");
    let viewport = cx.update(|window, _| window.viewport_size());
    right_click_at(&mut cx, point(viewport.width / 2., viewport.height / 2.));
    let copy = cx.last("Copy image");
    cx.click_at(copy);
    assert!(
        copied_image(&mut cx),
        "Copy image put the picture on the clipboard"
    );
    assert!(cx.find("Close").is_some(), "the viewer stays open");
}

/// The viewer opened from the keyboard has the picture focused: Shift+F10
/// offers Copy image there and then, Escape closes only the menu, and Copy
/// image chosen with Enter copies the picture.
#[gpui_kit::test]
fn the_image_viewers_menu_opens_from_the_keyboard(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    click(&mut cx, "Message");
    cx.press_and_settle("shift-tab enter");
    assert!(cx.find("Close").is_some(), "the viewer opened");
    cx.press_and_settle("shift-f10");
    assert!(
        cx.find("Copy image").is_some(),
        "Shift+F10 offers Copy image"
    );
    cx.press_and_settle("escape");
    assert!(cx.find("Copy image").is_none(), "Escape closes the menu");
    assert!(cx.find("Close").is_some(), "and leaves the viewer open");
    cx.press_and_settle("shift-f10");
    cx.press_and_settle("enter");
    assert!(
        copied_image(&mut cx),
        "Copy image put the picture on the clipboard"
    );
    cx.press_and_settle("escape");
    assert!(cx.find("Close").is_none(), "Escape closes the viewer");
}

/// A click on a PDF's card opens it (#2086). With the focus on its pages,
/// the window's own Find shortcut finds in the document and its zoom keys
/// zoom it; Escape closes the search first, then the viewer.
#[cfg(pdf)]
#[gpui_kit::test]
fn a_pdf_opens_with_a_click_and_takes_the_windows_keys(cx: &mut TestAppContext) {
    // The PDF is read and drawn on threads of its own.
    cx.executor().allow_parking();
    let mut cx = open(cx);
    let wait = |cx: &mut VisualTestContext| {
        for _ in 0..30 {
            cx.settle();
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // The card is the part beside its Download button.
    let download = cx.bounds("Download");
    cx.click_at(point(download.left() - px(60.), download.center().y));
    wait(&mut cx);
    assert!(cx.find("Pages and outline").is_some(), "the PDF opened");
    let zoom = |cx: &mut VisualTestContext, percent: u32| {
        cx.find(&format!("Zoom {percent}%, fit to width")).is_some()
    };
    assert!(zoom(&mut cx, 125));
    // This one has no links, so Tab goes past its last. The keys still go to
    // the document, not to the channel behind it.
    cx.press_and_settle("tab");
    wait(&mut cx);
    cx.press_and_settle("secondary--");
    wait(&mut cx);
    assert!(!zoom(&mut cx, 125), "the key zooms the document");

    cx.press_and_settle("secondary-f");
    wait(&mut cx);
    assert!(cx.find("Close the search").is_some());
    cx.press_and_settle("escape");
    wait(&mut cx);
    assert!(cx.find("Close the search").is_none());
    assert!(cx.find("Pages and outline").is_some(), "still open");
    cx.press_and_settle("escape");
    wait(&mut cx);
    assert!(cx.find("Pages and outline").is_none(), "Escape closes it");
}
