//! The message box laid out as Mattermost's (#219), used the way people use
//! it: the formatting bar under the text, Aa and its keys to hide it, the
//! bar folding what does not fit into "More formatting options" in the
//! frame the box narrows, the reply box alike, and Help under both.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui_kit::test::ElementSnapshot;
use gpui_kit::{
    AnyView, Bounds, IntoElement, Modifiers, MouseButton, Pixels, Point, Render, TestAppContext,
    VisualTestContext, px, size,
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

fn open(cx: &mut TestAppContext, width: f32) -> VisualTestContext {
    open_main(cx, width).1
}

fn open_main(cx: &mut TestAppContext, width: f32) -> (AnyView, VisualTestContext) {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let mut main = None;
    let window = cx.add_window(|window, cx| {
        let view = matty_app::test_support::main_window(window, cx);
        main = Some(view.clone());
        Root(view)
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(size(px(width), px(800.)));
    settle(&mut cx);
    (main.unwrap(), cx)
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

fn all(cx: &mut VisualTestContext, label: &str) -> Vec<ElementSnapshot> {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .filter(|element| element.label() == Some(label))
            .collect()
    })
}

fn find(cx: &mut VisualTestContext, label: &str) -> Option<ElementSnapshot> {
    all(cx, label).into_iter().next()
}

fn bounds(cx: &mut VisualTestContext, label: &str) -> Bounds<Pixels> {
    find(cx, label)
        .unwrap_or_else(|| panic!("nothing is labelled {label:?}"))
        .bounds()
}

fn click_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    settle(cx);
}

fn click(cx: &mut VisualTestContext, label: &str) {
    let at = bounds(cx, label).center();
    click_at(cx, at);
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

/// The channel's message box.
fn composer_box(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("composer.box").expect("the message box")
}

/// Whether the channel's box draws its focus ring.
fn ringed(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("composer.box.focused").is_some()
}

#[gpui_kit::test]
fn the_formatting_bar_sits_under_the_text_and_aa_or_its_keys_hide_it(cx: &mut TestAppContext) {
    let mut cx = open(cx, 1400.);
    click(&mut cx, "Message");
    let text = bounds(&mut cx, "Message");
    let bold = bounds(&mut cx, "Bold");
    assert!(
        bold.top() >= text.bottom() - px(1.),
        "the bar is under the text: {bold:?} under {text:?}"
    );
    let send = bounds(&mut cx, "Send");
    assert!(
        send.top() >= text.bottom() - px(1.),
        "Send ends the bar's row"
    );
    let aa = bounds(&mut cx, "Hide formatting");
    let paperclip = bounds(&mut cx, "Attach files");
    assert!(
        aa.right() <= paperclip.left() && paperclip.right() <= send.left(),
        "Aa, then the paperclip, then Send, at the right end"
    );

    let insets = |cx: &mut VisualTestContext| {
        let frame = composer_box(cx);
        let text = bounds(cx, "Message");
        let send = bounds(cx, "Send");
        (text.top() - frame.top(), frame.bottom() - send.bottom())
    };
    let shown = insets(&mut cx);
    cx.simulate_keystrokes(&primary("alt-t"));
    settle(&mut cx);
    assert!(find(&mut cx, "Bold").is_none(), "the key hid the bar");
    let hidden = insets(&mut cx);
    assert!(
        (shown.0 - hidden.0).abs() <= px(0.5) && (shown.1 - hidden.1).abs() <= px(0.5),
        "Aa only takes the bar's row away: the room over the text and under Send stay {shown:?}, not {hidden:?}"
    );
    assert!(in_text_field(&mut cx), "with the caret still in the text");
    let text = bounds(&mut cx, "Message");
    let send = bounds(&mut cx, "Send");
    assert!(
        send.top() < text.bottom() && send.bottom() > text.top() && send.left() >= text.right(),
        "the text shares its row with Send: {send:?} beside {text:?}"
    );
    // Its line is centered on the buttons, with as much room over it as
    // under it.
    let frame = composer_box(&mut cx);
    assert!(
        (text.center().y - send.center().y).abs() <= px(1.),
        "the line is centered on Send: {text:?} beside {send:?}"
    );
    assert!(
        ((text.top() - frame.top()) - (frame.bottom() - text.bottom())).abs() <= px(1.),
        "as much room over the text as under it: {text:?} in {frame:?}"
    );
    // Help is in the bar (#2156): nothing sits under the box but the
    // typing line.
    assert!(
        all(&mut cx, "Messaging help")
            .iter()
            .all(|help| help.bounds().bottom() <= frame.bottom()),
        "no Help row under the box"
    );

    // Two short lines still share the row: the box grows up, Send stays
    // at its foot on the right.
    let one = composer_box(&mut cx);
    cx.simulate_input("first line");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("second");
    settle(&mut cx);
    let text = bounds(&mut cx, "Message");
    let send = bounds(&mut cx, "Send");
    assert!(
        send.left() >= text.right() && send.bottom() <= text.bottom() + px(8.),
        "two short lines keep Send beside them: {send:?} beside {text:?}"
    );
    assert_eq!(message(&mut cx), "first line\nsecond");
    let two = composer_box(&mut cx);
    assert!(
        two.size.height > one.size.height + px(10.),
        "the box grew a line: {two:?} from {one:?}"
    );
    cx.simulate_keystrokes(&primary("a"));
    cx.simulate_keystrokes("backspace");
    settle(&mut cx);

    // A line too long for the room left of the buttons takes the row.
    cx.simulate_input(&"a long line of text ".repeat(12));
    settle(&mut cx);
    let text = bounds(&mut cx, "Message");
    let send = bounds(&mut cx, "Send");
    assert!(send.top() >= text.bottom() - px(1.), "Send moved under it");

    // Back to a short line, the text shares the row again.
    cx.simulate_keystrokes(&primary("a"));
    cx.simulate_input("short");
    settle(&mut cx);
    let text = bounds(&mut cx, "Message");
    let send = bounds(&mut cx, "Send");
    assert!(send.left() >= text.right(), "Send is beside the text again");

    click(&mut cx, "Show formatting");
    assert!(find(&mut cx, "Bold").is_some(), "Aa shows the bar again");
}

/// Aa slides the box: the box keeps its foot, so its top, and the text
/// with it, travel down the whole way instead of jumping.
#[gpui_kit::test]
fn hiding_the_bar_slides_the_text_down_with_the_box(cx: &mut TestAppContext) {
    let mut cx = open(cx, 1400.);
    click(&mut cx, "Message");
    let top = |cx: &mut VisualTestContext| {
        let frame = composer_box(cx).top();
        let text = bounds(cx, "Message").top();
        (frame, text - frame)
    };
    let (from, inset) = top(&mut cx);
    cx.simulate_keystrokes(&primary("alt-t"));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let (start, _) = top(&mut cx);
    cx.executor().advance_clock(Duration::from_millis(60));
    cx.run_until_parked();
    // The next animation frame, which a test window has no loop for.
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
    let (between, text) = top(&mut cx);
    settle(&mut cx);
    let (to, settled) = top(&mut cx);
    assert!(to > from, "the box ends lower: {from:?} to {to:?}");
    assert!(
        (start - from).abs() < px(2.),
        "the first frame keeps the box where it was: {start:?}, not {from:?}"
    );
    assert!(
        between > from && between < to,
        "partway, the box is on its way: {between:?} between {from:?} and {to:?}"
    );
    assert_eq!(text, inset, "the text travels with the box's top");
    assert_eq!(settled, inset);
}

/// The bar holds Mattermost's everyday tools, in its order, at any width;
/// what Matty adds is one click away, and works from there.
#[gpui_kit::test]
fn a_wide_bar_keeps_the_rest_under_more(cx: &mut TestAppContext) {
    let mut cx = open(cx, 1400.);
    let bar = [
        "Bold",
        "Italic",
        "Strikethrough",
        "Text style",
        "Link",
        "Code",
        "Quote",
        "Bulleted list",
        "Numbered list",
        "Message priority",
        "More formatting options",
        "Hide formatting",
        "Attach files",
        "Emoji",
        "Schedule message",
        "Send",
    ];
    let lefts: Vec<f32> = bar
        .iter()
        .map(|label| f32::from(bounds(&mut cx, label).left()))
        .collect();
    assert!(lefts.is_sorted(), "{bar:?} in order: {lefts:?}");
    let rest = [
        "Code block",
        "Checklist",
        "Table",
        "Insert a date",
        "Burn-on-read",
        "Saved replies",
        "Preview message",
        "Messaging help",
    ];
    for label in rest {
        assert!(find(&mut cx, label).is_none(), "{label} is not in the bar");
    }
    assert!(find(&mut cx, "Mention someone").is_none());
    click(&mut cx, "More formatting options");
    let places: Vec<(f32, f32)> = rest
        .iter()
        .map(|label| {
            let at = bounds(&mut cx, label);
            (f32::from(at.top()), f32::from(at.left()))
        })
        .collect();
    assert!(
        places
            .windows(2)
            .all(|pair| pair[0].0 < pair[1].0 && pair[0].1 == pair[1].1),
        "{rest:?} one under the other: {places:?}"
    );

    // Armed from there, burn-on-read shows on the box, where it can be
    // taken off.
    assert!(cx.debug_bounds("composer.burn.chosen").is_none());
    click(&mut cx, "Burn-on-read");
    let armed = |cx: &mut VisualTestContext| {
        use gpui_kit::test::TestQueryExt as _;
        cx.update(|window, _| {
            window
                .elements()
                .iter()
                .filter_map(|element| element.label().map(str::to_owned))
                .any(|label| label.to_lowercase().contains("remove burn"))
        })
    };
    assert!(armed(&mut cx), "the box says it burns");
    let on = |cx: &mut VisualTestContext, label: &str| {
        find(cx, label).and_then(|item| item.checked()) == Some(true)
    };
    click(&mut cx, "More formatting options");
    assert!(on(&mut cx, "Burn-on-read"), "and so does its item");
    assert!(!on(&mut cx, "Preview message"));
    click(&mut cx, "Burn-on-read");
    assert!(!armed(&mut cx), "which takes it off as well");
}

/// Picks `path` from the message box's menu, submenus first.
fn pick(cx: &mut VisualTestContext, path: &[&str]) {
    click(cx, "More formatting options");
    for label in path {
        click(cx, label);
    }
}

/// Every tool a narrow bar folds, and every one that is always behind "…",
/// runs from the menu on the words selected before it opened, and leaves
/// the caret in the text.
#[gpui_kit::test]
fn each_folded_tool_runs_from_the_menu_on_the_selected_text(cx: &mut TestAppContext) {
    let mut cx = open(cx, 640.);
    let cx = &mut cx;
    for (path, result) in [
        (&["Text style", "Heading 2"][..], "## the plan"),
        (&["Text style", "UPPERCASE"], "the PLAN"),
        (&["Link"], "the [plan](url)"),
        (&["Inline code"], "the `plan`"),
        (&["Quote"], "> the plan"),
        (&["Bulleted list"], "- the plan"),
        (&["Numbered list"], "1. the plan"),
        (&["Code block"], "the \n```\nplan\n```"),
        (&["Checklist"], "- [ ] the plan"),
        (
            &["Saved replies", "Thanks, I'm on it!"],
            "the Thanks, I'm on it!",
        ),
    ] {
        click(cx, "Message");
        cx.simulate_keystrokes(&primary("a"));
        cx.simulate_input("the plan");
        cx.simulate_keystrokes("shift-left shift-left shift-left shift-left");
        assert!(find(cx, path[0]).is_none(), "{path:?} is not in the bar");
        pick(cx, path);
        assert_eq!(message(cx), result, "{path:?}");
        assert!(in_text_field(cx), "{path:?}: the caret is in the text");
        assert!(cx.debug_bounds("menu-popup-0").is_none());
    }

    cx.simulate_keystrokes(&primary("a"));
    cx.simulate_keystrokes("backspace");
    pick(cx, &["Table"]);
    assert!(message(cx).starts_with("| Column"), "{}", message(cx));
    // In a table the menu has what works on it.
    pick(cx, &["Add a row"]);
    let rows = message(cx).lines().count();
    pick(cx, &["Remove this row"]);
    assert_eq!(message(cx).lines().count() + 1, rows);

    cx.simulate_keystrokes(&primary("a"));
    cx.simulate_input("on plan");
    cx.simulate_keystrokes("shift-left shift-left shift-left shift-left");
    pick(cx, &["Insert a date"]);
    let today = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        let elements = window.elements();
        let today = |day: &&ElementSnapshot| day.label().is_some_and(|l| l.ends_with(", today"));
        elements.iter().find(today).unwrap().bounds().center()
    });
    click_at(cx, today);
    let date = message(cx);
    assert!(
        date.starts_with("on ") && date.contains(", ") && !date.contains("plan"),
        "the day replaces the words: {date:?}"
    );
    assert!(in_text_field(cx));

    pick(cx, &["Preview message"]);
    assert!(find(cx, "Preview").is_some());
    assert!(in_text_field(cx));
    pick(cx, &["Preview message"]);
    assert!(find(cx, "Preview").is_none());
}

/// The menu by keyboard: the button opens it, typing finds a row, and the
/// box's own keys still work under it. Escape goes back to the button.
#[gpui_kit::test]
fn the_message_box_menu_works_by_keyboard(cx: &mut TestAppContext) {
    let mut cx = open(cx, 640.);
    let cx = &mut cx;
    let menu = |cx: &mut VisualTestContext| cx.debug_bounds("menu-popup-0").is_some();
    let press = |cx: &mut VisualTestContext, keys: &str| {
        cx.simulate_keystrokes(keys);
        settle(cx);
    };
    // From the text, back to the button.
    let to_button = |cx: &mut VisualTestContext| {
        click(cx, "Message");
        assert!((0..12).any(|_| {
            press(cx, "tab");
            find(cx, "More formatting options").and_then(|more| more.focused()) == Some(true)
        }));
    };
    // In an empty box Up edits the last message, but not from the menu.
    to_button(cx);
    press(cx, "down");
    assert!(menu(cx));
    press(cx, "up");
    assert!(menu(cx), "Up moves in the menu");
    assert!(
        cx.debug_bounds("post.edit.box").is_none(),
        "and edits nothing"
    );
    press(cx, "escape");
    assert!(!menu(cx));
    assert_eq!(
        find(cx, "More formatting options").and_then(|more| more.focused()),
        Some(true)
    );

    click(cx, "Message");
    cx.simulate_input("plan");
    press(cx, &primary("a"));
    to_button(cx);
    press(cx, "down");
    press(cx, "c h e c k");
    press(cx, "enter");
    assert_eq!(message(cx), "- [ ] plan");
    assert!(in_text_field(cx));

    // The key an item shows runs it once and closes the menu.
    press(cx, &primary("a"));
    cx.simulate_input("plan");
    press(cx, &primary("a"));
    click(cx, "More formatting options");
    press(cx, &primary("alt-shift-c"));
    assert_eq!(message(cx), "```\nplan\n```");
    assert!(!menu(cx));
    assert!(in_text_field(cx));
}

/// The reply box and an edit box have the same menu, on their own text.
#[gpui_kit::test]
fn the_reply_box_and_an_edit_box_have_the_menu(cx: &mut TestAppContext) {
    let mut cx = open(cx, 1400.);
    let cx = &mut cx;
    let text = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window
                .elements()
                .iter()
                .find(|element| element.value().is_some() && element.focused() == Some(true))
                .and_then(|element| element.value().map(|value| value.to_string()))
        })
    };
    // The bar of the box in use: the only one after it, the lowest or the
    // rightmost.
    let choose = |cx: &mut VisualTestContext, editing: bool, label: &str| {
        let mut more = all(cx, "More formatting options");
        assert!(more.len() > 1 || !editing);
        more.sort_by(|a, b| {
            let key = |e: &ElementSnapshot| {
                let at = e.bounds().center();
                f32::from(if editing { -at.y } else { at.x })
            };
            key(a).total_cmp(&key(b))
        });
        let at = more.last().unwrap().bounds().center();
        click_at(cx, at);
        click(cx, label);
    };
    click(cx, "Message");
    cx.simulate_keystrokes("up");
    settle(cx);
    let at = cx.debug_bounds("post.edit.box").unwrap();
    // The text, over the bar.
    click_at(cx, at.origin + gpui_kit::point(px(60.), px(20.)));
    cx.simulate_keystrokes(&primary("a"));
    cx.simulate_input("the plan");
    cx.simulate_keystrokes("shift-left shift-left shift-left shift-left");
    choose(cx, true, "Code block");
    assert_eq!(text(cx).as_deref(), Some("the \n```\nplan\n```"));
    let written = |cx: &mut VisualTestContext| {
        let boxes = all(cx, "Message");
        boxes
            .iter()
            .filter(|text| text.value().is_some_and(|value| !value.is_empty()))
            .count()
    };
    assert_eq!(written(cx), 1, "the message box is as it was");
    choose(cx, true, "Insert a date");
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(in_text_field(cx), "a dialog gives focus back to the text");
    cx.simulate_keystrokes("escape");
    settle(cx);

    click(cx, "Message");
    cx.simulate_keystrokes("shift-up");
    settle(cx);
    cx.simulate_input("the plan");
    cx.simulate_keystrokes("shift-left shift-left shift-left shift-left");
    choose(cx, false, "Code block");
    assert_eq!(text(cx).as_deref(), Some("the \n```\nplan\n```"));
    assert_eq!(written(cx), 1, "the message box is as it was");
}

/// With the bar off by Aa, the command palette still does what only the
/// bar has buttons for.
#[gpui_kit::test]
fn with_the_bar_off_the_palette_has_its_tools(cx: &mut TestAppContext) {
    let (main, mut cx) = open_main(cx, 1400.);
    click(&mut cx, "Hide formatting");
    click(&mut cx, "Message");
    cx.simulate_input("On my way");
    for pane in ["channel", "thread"] {
        cx.dispatch_action(matty_app::actions::CommandPalette);
        settle(&mut cx);
        let ids: Vec<String> = cx
            .update(|_, cx| matty_app::test_support::palette_commands(&main, cx))
            .into_iter()
            .map(|(id, ..)| id)
            .collect();
        let mut wanted = vec![
            "composer.format.table",
            "composer.format.tasks",
            "composer.format.date",
            "saved-replies.save",
            "saved-replies.copy",
        ];
        if pane == "channel" {
            wanted.extend(["priority.urgent", "priority.ack", "composer.burn"]);
        }
        for id in wanted {
            assert!(ids.iter().any(|listed| listed == id), "{pane}: no {id}");
        }
        cx.simulate_keystrokes("escape");
        settle(&mut cx);
        // The same from a reply.
        cx.simulate_keystrokes(&primary("a"));
        cx.simulate_keystrokes("backspace");
        cx.simulate_keystrokes("shift-up");
        settle(&mut cx);
        cx.simulate_input("On my way");
    }
}

#[gpui_kit::test]
fn a_narrow_box_folds_formatting_in_the_frame_it_narrows(cx: &mut TestAppContext) {
    let mut cx = open(cx, 1400.);
    assert!(find(&mut cx, "Numbered list").is_some());

    cx.simulate_resize(size(px(760.), px(800.)));
    // One frame: the bar already fits the new width.
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let more = bounds(&mut cx, "More formatting options");
    let aa = bounds(&mut cx, "Hide formatting");
    assert!(more.right() <= aa.left(), "nothing runs under Aa");
    assert!(find(&mut cx, "Bold").is_some(), "Bold folds last");
    assert!(find(&mut cx, "Numbered list").is_none());

    click(&mut cx, "Message");
    click(&mut cx, "More formatting options");
    click(&mut cx, "Numbered list");
    assert_eq!(message(&mut cx), "1. ");
    assert!(in_text_field(&mut cx), "the caret went back to the text");
}

/// A press on Bold leaves the box's ring on: focus never leaves it, so
/// nothing flashes before the text takes focus back.
#[gpui_kit::test]
fn pressing_a_format_button_keeps_the_ring(cx: &mut TestAppContext) {
    let mut cx = open(cx, 1400.);
    assert!(!ringed(&mut cx));
    click(&mut cx, "Message");
    assert!(ringed(&mut cx));

    let at = bounds(&mut cx, "Bold").center();
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(ringed(&mut cx), "the press keeps the ring");
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    settle(&mut cx);
    assert!(ringed(&mut cx));
    assert!(in_text_field(&mut cx));
    assert_eq!(message(&mut cx), "****");
}

#[gpui_kit::test]
fn the_reply_box_has_the_bar_and_help_opens_the_messaging_help(cx: &mut TestAppContext) {
    let (main, mut cx) = open_main(cx, 1400.);
    click(&mut cx, "Message");
    // Shift+Up in an empty composer replies to the newest message.
    cx.simulate_keystrokes("shift-up");
    settle(&mut cx);
    assert_eq!(
        all(&mut cx, "Hide formatting").len(),
        2,
        "both boxes have Aa"
    );
    // The thread pane is narrower: its bar folds, its buttons stay.
    let reply_more = all(&mut cx, "More formatting options");
    assert!(!reply_more.is_empty());

    cx.simulate_keystrokes("escape");
    settle(&mut cx);
    // Help is the last thing in More.
    click(&mut cx, "More formatting options");
    click(&mut cx, "Messaging help");
    assert!(cx.update(|_, cx| matty_app::test_support::messaging_help_open(&main, cx)));
}

/// The narrow reply box keeps short lines beside its buttons too, a blank
/// first line included; only its placeholder, too long to fit beside them,
/// takes a row of its own.
#[gpui_kit::test]
fn short_lines_in_the_narrow_reply_box_stay_beside_its_buttons(cx: &mut TestAppContext) {
    let mut cx = open(cx, 1400.);
    click(&mut cx, "Message");
    cx.simulate_keystrokes("shift-up");
    settle(&mut cx);
    let reply = |cx: &mut VisualTestContext| {
        let text = all(cx, "Message")
            .into_iter()
            .map(|element| element.bounds())
            .max_by(|a, b| f32::from(a.left()).total_cmp(&f32::from(b.left())))
            .unwrap();
        (text, bounds(cx, "Reply"))
    };
    let insets = |cx: &mut VisualTestContext| {
        let frame = cx.debug_bounds("right-pane.box").expect("the reply box");
        let (text, send) = reply(cx);
        (text.top() - frame.top(), frame.bottom() - send.bottom())
    };
    let shown = insets(&mut cx);
    cx.simulate_keystrokes(&primary("alt-t"));
    settle(&mut cx);
    let hidden = insets(&mut cx);
    assert!(
        (shown.0 - hidden.0).abs() <= px(0.5) && (shown.1 - hidden.1).abs() <= px(0.5),
        "the reply box keeps its room too: {shown:?}, not {hidden:?}"
    );
    let (text, send) = reply(&mut cx);
    assert!(
        send.top() >= text.bottom() - px(1.),
        "the placeholder takes the row"
    );

    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("second line");
    settle(&mut cx);
    let (text, send) = reply(&mut cx);
    assert!(
        send.left() >= text.right() && send.top() < text.bottom(),
        "the lines stay beside the buttons: {send:?} beside {text:?}"
    );
}

/// The sidebar marks a draft only once the user leaves it: typing in the
/// open channel marks nothing, switching away marks it and counts it in
/// Drafts, and coming back hides the mark again while it is on screen.
#[gpui_kit::test]
fn a_draft_is_marked_only_once_its_channel_is_left(cx: &mut TestAppContext) {
    let (main, mut cx) = open_main(cx, 1400.);
    let drafts = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| matty_app::test_support::sidebar_drafts(&main, cx))
    };
    let row = |cx: &mut VisualTestContext, name: &str| {
        cx.update(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window.elements()
        })
        .into_iter()
        .find(|element| {
            element
                .label()
                .is_some_and(|label| label == name || label.starts_with(&format!("{name},")))
        })
        .unwrap_or_else(|| panic!("no sidebar row {name:?}"))
        .bounds()
        .center()
    };
    let (_, before) = drafts(&mut cx);

    click(&mut cx, "Message");
    cx.simulate_input("half a thought");
    settle(&mut cx);
    let (marked, count) = drafts(&mut cx);
    assert!(
        !marked.iter().any(|id| id == "general"),
        "typing in the open channel marks nothing: {marked:?}"
    );
    assert_eq!(count, before, "nor counts it");

    let random = row(&mut cx, "random");
    click_at(&mut cx, random);
    let (marked, count) = drafts(&mut cx);
    assert!(
        marked.iter().any(|id| id == "general"),
        "leaving marks it: {marked:?}"
    );
    assert_eq!(count, before + 1, "and Drafts counts it");

    let general = row(&mut cx, "general");
    click_at(&mut cx, general);
    assert_eq!(message(&mut cx), "half a thought", "the draft came back");
    let (marked, count) = drafts(&mut cx);
    assert!(
        !marked.iter().any(|id| id == "general"),
        "back in it, the mark goes: {marked:?}"
    );
    assert_eq!(count, before);
}

/// Editing a message uses the composer's box: the text, the formatting
/// bar with its Aa, and Cancel and Save inside one border. Enter saves,
/// Escape and Cancel give up, Save saves.
#[gpui_kit::test]
fn a_message_edits_in_the_composers_box(cx: &mut TestAppContext) {
    let mut cx = open(cx, 1400.);
    let editing = |cx: &mut VisualTestContext| cx.debug_bounds("post.edit.box");
    let edit = |cx: &mut VisualTestContext| {
        click(cx, "Message");
        // Up in the empty composer edits the last message of mine.
        cx.simulate_keystrokes("up");
        settle(cx);
        editing(cx).expect("the edit box opened")
    };
    let inside = |outer: Bounds<Pixels>, inner: Bounds<Pixels>| {
        inner.left() >= outer.left()
            && inner.right() <= outer.right()
            && inner.top() >= outer.top()
            && inner.bottom() <= outer.bottom()
    };

    let frame = edit(&mut cx);
    let save = all(&mut cx, "Save")
        .into_iter()
        .map(|save| save.bounds())
        .find(|save| inside(frame, *save))
        .expect("Save is inside the edit box");
    assert!(
        all(&mut cx, "Cancel")
            .iter()
            .any(|cancel| inside(frame, cancel.bounds()) && cancel.bounds().right() <= save.left()),
        "Cancel sits before Save, inside the box"
    );
    let bars = |cx: &mut VisualTestContext| all(cx, "Bold").len();
    assert_eq!(bars(&mut cx), 2, "the edit box has its formatting bar");

    // Aa, by its key with the caret in the edit, hides the bar here as in
    // the composer.
    let text = all(&mut cx, "Message")
        .into_iter()
        .find(|text| inside(frame, text.bounds()))
        .expect("the edit box's text");
    click_at(&mut cx, text.bounds().center());
    assert!(in_text_field(&mut cx));
    cx.simulate_keystrokes(&primary("alt-t"));
    settle(&mut cx);
    assert_eq!(bars(&mut cx), 0);
    let frame = editing(&mut cx).expect("still editing");
    assert!(
        all(&mut cx, "Save")
            .iter()
            .any(|save| inside(frame, save.bounds())),
        "Save stays inside the box"
    );
    click(&mut cx, "Show formatting");
    assert_eq!(bars(&mut cx), 2);

    // Enter saves, closing the box.
    let frame = editing(&mut cx).unwrap();
    let text = all(&mut cx, "Message")
        .into_iter()
        .find(|text| inside(frame, text.bounds()))
        .expect("the edit box's text");
    click_at(&mut cx, text.bounds().center());
    cx.simulate_keystrokes(&primary("end"));
    cx.simulate_input(" Updated.");
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    assert!(editing(&mut cx).is_none(), "Enter saved");

    // Escape gives up.
    edit(&mut cx);
    cx.simulate_keystrokes("escape");
    settle(&mut cx);
    assert!(editing(&mut cx).is_none(), "Escape cancelled");

    // So do the buttons.
    let frame = edit(&mut cx);
    let cancel = all(&mut cx, "Cancel")
        .into_iter()
        .find(|cancel| inside(frame, cancel.bounds()))
        .unwrap();
    click_at(&mut cx, cancel.bounds().center());
    assert!(editing(&mut cx).is_none(), "Cancel cancelled");
    let frame = edit(&mut cx);
    let save = all(&mut cx, "Save")
        .into_iter()
        .find(|save| inside(frame, save.bounds()))
        .unwrap();
    click_at(&mut cx, save.bounds().center());
    assert!(editing(&mut cx).is_none(), "Save saved");
}

/// A reply edits in the same box, in the thread pane.
#[gpui_kit::test]
fn a_reply_edits_in_the_composers_box(cx: &mut TestAppContext) {
    let mut cx = open(cx, 1400.);
    click(&mut cx, "Message");
    // Shift+Up replies to the newest message, with the caret in the reply.
    cx.simulate_keystrokes("shift-up");
    settle(&mut cx);
    cx.simulate_input("On my way.");
    cx.simulate_keystrokes("enter");
    settle(&mut cx);
    // Shift+Tab selects the newest reply, mine; E edits it.
    cx.simulate_keystrokes("shift-tab");
    settle(&mut cx);
    cx.simulate_keystrokes("e");
    settle(&mut cx);
    let frame = cx
        .debug_bounds("thread.edit.box")
        .expect("the reply's edit box opened");
    let save = all(&mut cx, "Save")
        .into_iter()
        .find(|save| frame.contains(&save.bounds().center()))
        .expect("Save is inside the reply's edit box");
    click_at(&mut cx, save.bounds().center());
    assert!(cx.debug_bounds("thread.edit.box").is_none(), "Save saved");
}

/// The box in a window of its own has the whole menu, on its own text.
#[gpui_kit::test]
fn the_message_box_menu_works_in_a_pop_out(cx: &mut TestAppContext) {
    let mut cx = open(cx, 1400.);
    let before = cx.update(|_, cx| cx.windows());
    cx.dispatch_action(matty_app::actions::OpenInNewWindow);
    settle(&mut cx);
    let popped = cx
        .update(|_, cx| cx.windows())
        .into_iter()
        .find(|window| !before.contains(window))
        .expect("the channel's own window");
    let cx = &mut VisualTestContext::from_window(popped, &cx);
    cx.update(|window, _| window.activate_window());
    settle(cx);
    click(cx, "Message");
    cx.simulate_input("the plan");
    cx.simulate_keystrokes("shift-left shift-left shift-left shift-left");
    pick(cx, &["Code block"]);
    assert_eq!(message(cx), "the \n```\nplan\n```");
    pick(cx, &["Messaging help"]);
    assert!(cx.debug_bounds("messaging-help.body").is_some());
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(cx.debug_bounds("messaging-help.body").is_none());
    assert!(in_text_field(cx));
}
