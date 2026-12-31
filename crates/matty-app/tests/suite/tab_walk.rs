//! Every control can be got to with the keyboard (#169), and a screen
//! reader is told where the keys are (#217): Tab goes around each screen and
//! dialog without getting stuck or lost, the arrow keys go through what it
//! passes over, and what is highlighted on the way is read. Whether the
//! focus ring can be seen takes a person: `docs/journeys/m1-alpha.md` §2.

use crate::common::{
    self, Drive,
    reader::{self, Node, Tree},
};
use gpui_kit::{AccessibleAction, Action, TestAppContext, VisualTestContext};
use matty_app::actions;

/// More stops than any screen has: Tab is stuck.
const MANY: usize = 130;

/// Controls that Tab passes over, by how their names start, and the keys
/// that do the same.
const OTHER_KEYS: [(&str, &str); 4] = [
    ("Options for ", "the Menu key and Shift+F10 on the row"),
    ("Thread options", "the Menu key and Shift+F10 on the thread"),
    ("Open thread, ", "R on the picked message"),
    ("Today: jump to a date", "Jump to date in the palette"),
];

type Stop = (String, String);

fn stop(node: &Node) -> Stop {
    (node.role().to_owned(), node.label().to_owned())
}

/// Presses Tab until it is back where it started, and returns its stops.
#[track_caller]
fn stops(cx: &mut VisualTestContext, what: &str) -> Vec<Stop> {
    let mut stops: Vec<(Stop, u64)> = Vec::new();
    for _ in 0..MANY {
        cx.press("tab");
        cx.run_until_parked();
        let size = cx.update(|window, _| window.viewport_size().scale(window.scale_factor()));
        let tree = reader::tree(cx);
        let node = tree.focused();
        let after = stops.last().map(|(stop, _)| stop);
        assert!(
            !node.label().is_empty() && node.role() != "Window",
            "{what}: Tab gets lost after {after:?}"
        );
        let [left, top, right, bottom] = node.bounds();
        assert!(
            left >= 0.
                && top >= 0.
                && right <= f64::from(size.width)
                && bottom <= f64::from(size.height),
            "{what}: {:?} has the focus out of sight",
            stop(node)
        );
        if stops.iter().any(|(_, id)| *id == node.id) {
            return stops.into_iter().map(|(stop, _)| stop).collect();
        }
        stops.push((stop(node), node.id));
    }
    panic!("{what}: Tab does not come around in {MANY} presses");
}

/// The controls of `tree`'s front that no key gets to, with `stops` those
/// of Tab.
fn unreached(tree: &Tree, stops: &[Stop]) -> Vec<Stop> {
    let front = tree.in_front().into_iter();
    let missed = front.filter(|node| node.does("Click") && !stops.contains(&stop(node)));
    let missed = missed.filter(|node| {
        // The arrow keys go on from the one that Tab stops at.
        let role = node.role();
        let arrows = matches!(role, "Tab" | "RadioButton")
            && stops.iter().any(|(stop, _)| stop == role)
            || role == "ListBoxOption" && stops.iter().any(|(stop, _)| stop == "TextInput");
        let name = node.label();
        // The row of a channel does what the button in it does, and that of
        // a person what typing their name and Enter do.
        let beside = |start: &str, button: &dyn Fn(&str) -> String| {
            let button = name.strip_prefix(start).map(button);
            button.is_some_and(|button| stops.iter().any(|(_, stop)| *stop == button))
        };
        let row = beside("Open ", &|channel| format!("View {channel}"))
            || beside("Message ", &|person| format!("Add {person} to the group"));
        !arrows && !row && !OTHER_KEYS.iter().any(|(start, _)| name.starts_with(start))
    });
    missed.map(stop).collect()
}

fn open(cx: &mut TestAppContext) -> VisualTestContext {
    let (_, mut cx) = common::active_view(cx, "priority");
    cx.settle();
    cx.press_and_settle("secondary-shift-l");
    cx
}

/// Opens each of `surfaces` and goes around it. `rows` are controls the
/// arrow keys go through there.
fn go_around(
    surfaces: Vec<(&str, Box<dyn Action>)>,
    rows: impl Fn(&str) -> bool,
    cx: &mut VisualTestContext,
) {
    let mut missed = Vec::new();
    for (what, action) in surfaces {
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.settle();
        let front = cx.update(|window, cx| cx.active_window().unwrap_or(window.window_handle()));
        let mut front = VisualTestContext::from_window(front, cx);
        let stops = stops(&mut front, what);
        let left = unreached(&reader::tree(&mut front), &stops).into_iter();
        let left = left.filter(|(_, name)| !rows(name));
        missed.extend(left.map(|(role, name)| format!("{what}: {role} {name:?}")));
        front.press_and_settle("escape");
        cx.press_and_settle("secondary-shift-l");
    }
    assert!(missed.is_empty(), "no key gets to {missed:#?}");
}

/// The names of the sidebar's rows, which are one stop: Down goes on from
/// the open one, around to it again.
fn sidebar_rows(cx: &mut VisualTestContext) -> Vec<String> {
    let tree = reader::tree(cx);
    let open = |node: &&&Node| node.label().ends_with(", current destination");
    let open = tree.reached().iter().find(open).unwrap().id;
    cx.simulate_accessibility_action(open, AccessibleAction::Focus);
    let mut rows: Vec<String> = Vec::new();
    for keys in ["down", "up"] {
        for _ in 0..40 {
            let name = reader::tree(cx).focused().label().to_owned();
            if rows.last() == Some(&name) {
                break;
            }
            rows.push(name);
            cx.press(keys);
            cx.run_until_parked();
        }
    }
    rows
}

#[gpui_kit::test]
fn tab_goes_around_the_window(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let rows = sidebar_rows(&mut cx);
    for row in ["town-square, unread", "Sam Okafor", "design, 2 mentions"] {
        assert!(rows.iter().any(|name| name == row), "{row}: {rows:?}");
    }
    cx.press_and_settle("secondary-shift-l");
    let around = stops(&mut cx, "Main window");
    let missed = unreached(&reader::tree(&mut cx), &around);
    let missed: Vec<_> = missed.iter().filter(|(_, n)| !rows.contains(n)).collect();
    assert!(missed.is_empty(), "no key gets to {missed:#?}");
}

#[gpui_kit::test]
fn tab_goes_around_every_dialog(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let sections = [
        "General",
        "Appearance",
        "Messages",
        "Notifications",
        "Servers",
        "Keyboard",
        "Advanced",
    ];
    go_around(
        vec![
            ("Quick switcher", Box::new(actions::QuickSwitcher)),
            ("Browse channels", Box::new(actions::BrowseChannels)),
            ("Create channel", Box::new(actions::CreateChannel)),
            ("Direct messages", Box::new(actions::DirectMessagesMenu)),
            ("Mark all as read", Box::new(actions::MarkAllRead)),
            ("Settings", Box::new(actions::OpenSettings)),
        ],
        |name| sections.contains(&name),
        &mut cx,
    );
}

/// The form of an integration: its checkboxes, each box of a grid, what
/// opens a section, and all its buttons.
#[gpui_kit::test]
fn tab_goes_around_a_form(cx: &mut TestAppContext) {
    let (_, mut cx) = common::active_view(cx, "dialog-sections");
    cx.settle();
    let stops = stops(&mut cx, "Form");
    let tree = reader::tree(&mut cx);
    let grid = |node: &&Node| node.role() == "Group" && node.label() == "Shifts";
    assert!(tree.reached().iter().any(grid), "the grid has its name");
    let missed = unreached(&tree, &stops);
    assert!(missed.is_empty(), "no key gets to {missed:#?}");
    for name in [
        "Support",
        "Priya Nair, Wed",
        "If it goes wrong",
        "Save draft",
    ] {
        assert!(
            stops.iter().any(|(_, stop)| stop == name),
            "{name}: {stops:#?}"
        );
    }
}

/// The right pane's own controls come one after another, from its first
/// button to the handle that sizes it.
#[gpui_kit::test]
fn tab_goes_through_every_pane(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let surfaces: [(&str, Box<dyn Action>); 4] = [
        ("Search", Box::new(actions::Search)),
        ("Channel info", Box::new(actions::ChannelInfo)),
        ("Recent mentions", Box::new(actions::RecentMentions)),
        ("Saved messages", Box::new(actions::SavedMessages)),
    ];
    for (what, action) in surfaces {
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.settle();
        let tree = reader::tree(&mut cx);
        let nodes = tree.reached();
        let named = |name: &str| *nodes.iter().find(|node| node.label() == name).unwrap();
        let [left, ..] = named("Resize right pane").bounds();
        // Where Matty draws the window's own buttons, as on Windows, they
        // are in a row with Recent mentions, above Expand.
        let first = |node: &&&Node| ["Expand", "Recent mentions"].contains(&node.label());
        let first = nodes.iter().find(first).unwrap();
        cx.simulate_accessibility_action(first.id, AccessibleAction::Focus);
        let mut stops = vec![stop(first)];
        while stops.last().unwrap().1 != "Resize right pane" {
            assert!(stops.len() < 40, "{what}: {stops:#?}");
            cx.press("tab");
            cx.run_until_parked();
            stops.push(stop(reader::tree(&mut cx).focused()));
        }
        let tree = reader::tree(&mut cx);
        let in_pane = |name: &str| {
            let mut nodes = tree.reached().into_iter();
            nodes.any(|node| node.label() == name && node.bounds()[0] > left)
        };
        // One stop for the tabs of Saved messages, and those above it that
        // open or widen the pane come before.
        let arrows = ["Done (0)", "Open in new window"];
        let missed = unreached(&tree, &stops).into_iter();
        let missed = missed.filter(|(_, name)| in_pane(name) && !arrows.contains(&name.as_str()));
        let missed: Vec<_> = missed.collect();
        assert!(missed.is_empty(), "{what}: no key gets to {missed:#?}");
    }
}

/// The item of a menu that the arrow keys are on is what has the focus.
#[gpui_kit::test]
fn a_menu_reads_each_item(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.press_and_settle("shift-tab");
    let mut read = Vec::new();
    for keys in ["shift-f10", "down", "down"] {
        cx.press_and_settle(keys);
        read.push(stop(reader::tree(&mut cx).focused()));
    }
    let item = |name: &str| ("MenuItem".to_owned(), name.to_owned());
    let expected = ["Reply in thread", "Add reaction\u{2026}", "Forward\u{2026}"];
    assert_eq!(read, expected.map(item));
    cx.press_and_settle("escape");
    assert_eq!(reader::tree(&mut cx).focused().role(), "Article");
}

/// A dialog that opens has the focus, so its title is read, also before
/// the keys are on anything in it.
#[gpui_kit::test]
fn an_opening_dialog_reads_its_title(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    cx.update(|window, cx| window.dispatch_action(Box::new(actions::OpenSettings), cx));
    cx.settle();
    let dialog = ("Dialog".to_owned(), "Settings".to_owned());
    assert_eq!(stop(reader::tree(&mut cx).focused()), dialog);
}

/// While a text field has the focus and the arrow keys go through a list
/// under it, what is highlighted is read out: Linux does that for the
/// selected option, the other platforms are told to.
#[gpui_kit::test]
fn a_field_reads_what_the_arrow_keys_highlight(cx: &mut TestAppContext) {
    fn read(cx: &mut VisualTestContext) -> Vec<String> {
        let tree = reader::tree(cx);
        assert_eq!(tree.focused().role(), "TextInput", "typing goes on");
        let read =
            |node: &&Node| node.is_live() || node.role() == "ListBoxOption" && node.is("selected");
        let read = tree.reached().into_iter().filter(read);
        read.map(|node| node.label().to_owned()).collect()
    }
    let mut cx = open(cx);
    let expected = [
        ("Quick switcher", "secondary-k", ["design", "Priya Nair"]),
        ("Mentions", "@", ["Priya Nair", "Sam Okafor"]),
        (
            "Emoji picker",
            "secondary-shift-e",
            [":grinning:", ":upside_down_face:"],
        ),
    ];
    for (what, opens, [first, second]) in expected {
        if opens == "@" {
            cx.write_and_settle(opens);
        } else {
            cx.press_and_settle(opens);
        }
        assert!(read(&mut cx).iter().any(|name| name == first), "{what}");
        cx.press_and_settle("down");
        let now = read(&mut cx);
        assert!(now.iter().any(|name| name == second), "{what}: {now:?}");
        assert!(!now.iter().any(|name| name == first), "{what}: {now:?}");
        cx.press_and_settle("escape");
        assert!(!read(&mut cx).iter().any(|name| name == second), "{what}");
        cx.press_and_settle("secondary-a");
        cx.press_and_settle("backspace");
    }
}

/// libatspi takes a node with the id of one that went away for the one that went away, and Orca then
/// says nothing in it.
#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn what_opens_again_is_new_to_a_screen_reader(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let mut open_switcher = || {
        cx.press_and_settle("secondary-k");
        let field = reader::tree(&mut cx).focused().id;
        cx.press_and_settle("down");
        assert_eq!(
            reader::tree(&mut cx).focused().id,
            field,
            "while it is open"
        );
        cx.press_and_settle("escape");
        field
    };
    assert_ne!(open_switcher(), open_switcher());
}

/// Read on its own, a button that opens a menu says what the menu is for.
#[gpui_kit::test]
fn a_menu_button_says_what_it_is_for(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let mut named = |action: Box<dyn Action>, start: &str| -> Vec<String> {
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.settle();
        let tree = reader::tree(&mut cx);
        let names = tree.reached().into_iter().map(Node::label);
        names
            .filter(|name| name.starts_with(start))
            .map(str::to_owned)
            .collect()
    };
    let channel = named(Box::new(actions::FocusComposer), "Channel menu");
    assert_eq!(channel, ["Channel menu, general"]);
    let threads = named(Box::new(actions::GoToThreads), "Thread options, ");
    let thread = "Thread options, Jonas Weber in #general";
    assert!(threads.iter().any(|name| name == thread), "{threads:?}");
    let drafts = named(Box::new(actions::GoToDrafts), "Draft options, ");
    let reply = "Draft options, reply in general";
    assert!(drafts.iter().any(|name| name == reply), "{drafts:?}");
}
