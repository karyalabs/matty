//! Every menu item can be found by typing: whatever a message's, a
//! channel's, a sidebar row's, the account's or a server's menu offers, the
//! command palette lists. Each menu is opened with the keys or the pointer
//! and walked as drawn, submenus and all, so an item added to one without
//! `menu_commands::act` fails here by name; menus can then be shortened
//! without losing anything.
//!
//! Items the palette lists under another row's name instead are in
//! `menu_commands::SAME_AS`, beside that row.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::{
    AnyView, ElementId, IntoElement, Modifiers, MouseButton, Render, TestAppContext,
    VisualTestContext,
};
use matty_app::{actions, test_support};

/// Menu items the palette leaves out, and why.
const NOT_LISTED: &[(&str, &str)] = &[(
    "post.menu.search-selection",
    "it searches the words selected in the message, which the menu names",
)];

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

fn open(cx: &mut TestAppContext) -> (AnyView, VisualTestContext) {
    cx.update(|cx| {
        test_support::init(cx);
        matty_app::preview::set("1".into());
    });
    let window = cx.add_window(|window, cx| Root(test_support::main_window(window, cx)));
    let view = window.read_with(cx, |root, _| root.0.clone()).unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1400.)));
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);
    (view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn press(keys: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keys);
    draw(cx);
}

/// Presses `button` on what is labelled `label`, the first one down the
/// window.
fn click(label: &str, button: MouseButton, cx: &mut VisualTestContext) {
    use gpui_kit::test::TestQueryExt as _;
    draw(cx);
    let at = cx.update(|window, _| {
        let elements = window.elements();
        let found = elements
            .iter()
            .find(|element| element.label() == Some(label));
        let labels: Vec<_> = elements.iter().filter_map(|e| e.label()).collect();
        found
            .unwrap_or_else(|| panic!("nothing is labelled {label:?}: {labels:?}"))
            .bounds()
            .center()
    });
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_mouse_down(at, button, Modifiers::none());
    cx.simulate_mouse_up(at, button, Modifiers::none());
    // Off the menu, whose highlight would follow it.
    cx.simulate_mouse_move(gpui_kit::Point::default(), None, Modifiers::none());
    draw(cx);
}

/// A drawn menu item.
#[derive(Clone, Debug)]
struct Drawn {
    level: usize,
    id: String,
    enabled: bool,
    submenu: bool,
}

/// The open menu's items at each level, in order.
fn drawn(cx: &mut VisualTestContext) -> Vec<Drawn> {
    use gpui_kit::test::TestQueryExt as _;
    draw(cx);
    let popups: Vec<_> = (0..4)
        .map_while(|level| {
            cx.debug_bounds(
                [
                    "menu-popup-0",
                    "menu-popup-1",
                    "menu-popup-2",
                    "menu-popup-3",
                ][level],
            )
        })
        .collect();
    cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .filter_map(|element| {
                use gpui_kit::Role::{MenuItem, MenuItemCheckBox, MenuItemRadio};
                if !matches!(element.role()?, MenuItem | MenuItemCheckBox | MenuItemRadio) {
                    return None;
                }
                let ElementId::Name(id) = element.path().last()? else {
                    return None;
                };
                // The deepest popup that holds it: a submenu overlaps none
                // of its parent.
                let level = popups
                    .iter()
                    .rposition(|popup| popup.contains(&element.bounds().center()))
                    .unwrap_or(0);
                Some(Drawn {
                    level,
                    id: id.to_string(),
                    enabled: element.disabled() != Some(true),
                    submenu: element.expanded().is_some(),
                })
            })
            .collect()
    })
}

/// Every item of the open menu that does something, by the menu level it is
/// on: submenus are opened with the keys, one after another.
fn walk(cx: &mut VisualTestContext) -> BTreeMap<String, Vec<String>> {
    let mut levels = BTreeMap::new();
    walk_level(0, "", &mut levels, cx);
    levels
}

fn walk_level(
    level: usize,
    menu: &str,
    levels: &mut BTreeMap<String, Vec<String>>,
    cx: &mut VisualTestContext,
) {
    let items: Vec<Drawn> = drawn(cx)
        .into_iter()
        .filter(|item| item.level == level && item.enabled)
        .collect();
    assert!(
        !items.is_empty(),
        "{menu:?} shows no items at level {level}: {:#?}",
        drawn(cx)
    );
    for (at, item) in items.iter().enumerate() {
        if at > 0 {
            press("down", cx);
        }
        if item.submenu {
            press("right", cx);
            walk_level(level + 1, &item.id, levels, cx);
            press("left", cx);
        } else {
            levels
                .entry(menu.to_owned())
                .or_default()
                .push(item.id.clone());
        }
    }
}

/// The palette's menu commands with focus where it is, by id.
fn listed(view: &AnyView, cx: &mut VisualTestContext) -> BTreeMap<String, Option<String>> {
    cx.dispatch_action(actions::CommandPalette);
    draw(cx);
    let commands = cx.update(|_, cx| test_support::palette_commands(view, cx));
    press("escape", cx);
    commands.into_iter().map(|(id, _, key)| (id, key)).collect()
}

/// Checks the open menu against the palette's rows, and closes it.
fn check(
    what: &str,
    listed: &BTreeMap<String, Option<String>>,
    failures: &mut Vec<String>,
    cx: &mut VisualTestContext,
) {
    let mut seen = 0;
    let levels = walk(cx);
    // The keys an open menu runs an item by belong to one item each.
    let mut keys = BTreeMap::<&String, BTreeSet<&String>>::new();
    for id in levels.values().flatten() {
        seen += 1;
        match listed.get(id) {
            Some(Some(key)) => {
                keys.entry(key).or_default().insert(id);
            }
            Some(None) => {}
            None if NOT_LISTED.iter().any(|(item, _)| item == id) => {}
            None => failures.push(format!("{what}: {id} is not in the command palette")),
        }
    }
    for (key, ids) in keys {
        if ids.len() > 1 {
            failures.push(format!("{what}: {key} is the key of {ids:?}"));
        }
    }
    assert!(seen > 2, "{what}: only {levels:?}");
    for _ in 0..3 {
        if cx.debug_bounds("menu-popup-0").is_some() {
            press("escape", cx);
        }
    }
    assert!(cx.debug_bounds("menu-popup-0").is_none(), "{what} closes");
}

#[gpui_kit::test]
fn every_message_menu_item_is_in_the_palette(cx: &mut TestAppContext) {
    let (view, mut cx) = open(cx);
    let cx = &mut cx;
    let mut failures = Vec::new();
    cx.dispatch_action(actions::FocusComposer);
    draw(cx);
    // The newest messages, others' and the user's own.
    press("shift-tab", cx);
    for step in 0..5 {
        let rows = listed(&view, cx);
        press(if step % 2 == 0 { "shift-f10" } else { "menu" }, cx);
        check(&format!("post {step}"), &rows, &mut failures, cx);
        press("up", cx);
    }
    // In a thread: a reply, then on up to the root.
    press("escape", cx);
    press("shift-up", cx);
    press("shift-tab", cx);
    for step in 0..3 {
        let rows = listed(&view, cx);
        assert!(
            rows.keys().any(|id| id.starts_with("thread.context.")),
            "a thread row is selected"
        );
        press("shift-f10", cx);
        check(&format!("thread row {step}"), &rows, &mut failures, cx);
        press("up", cx);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The ids of the open menu's own rows, without the pane's prefix.
fn top_level(cx: &mut VisualTestContext) -> Vec<String> {
    drawn(cx)
        .into_iter()
        .filter(|item| item.level == 0)
        .map(|item| {
            let name = item.id.rsplit('.').next().unwrap_or_default();
            name.to_owned()
        })
        .collect()
}

/// One menu to learn: a message's right-click, its key and the hover
/// toolbar's More open the same one, in the channel and in a thread.
#[gpui_kit::test]
fn every_way_to_a_messages_menu_opens_the_same_one(cx: &mut TestAppContext) {
    let (_, mut cx) = open(cx);
    let cx = &mut cx;
    cx.dispatch_action(actions::FocusComposer);
    draw(cx);
    // The newest message and its hover bar, which selecting it shows.
    press("shift-tab", cx);
    let mut menus = Vec::new();
    for _ in 0..2 {
        press("shift-f10", cx);
        let by_key = top_level(cx);
        press("escape", cx);
        click("More actions", MouseButton::Left, cx);
        assert_eq!(top_level(cx), by_key);
        press("escape", cx);
        menus.push(by_key);
        // Then the same in a thread.
        press("escape", cx);
        press("shift-up", cx);
        press("shift-tab", cx);
    }
    for menu in menus {
        assert_eq!(
            menu[..8],
            [
                "reply",
                "react",
                "forward",
                "save",
                "unread",
                "remind",
                "copy",
                "copy-link"
            ]
        );
        assert!(menu.contains(&"more".to_owned()));
        assert!(menu.len() <= 11, "{menu:?}");
    }
}

#[gpui_kit::test]
fn every_channel_account_and_server_item_is_in_the_palette(cx: &mut TestAppContext) {
    let (view, mut cx) = open(cx);
    let cx = &mut cx;
    let mut failures = Vec::new();
    cx.dispatch_action(actions::FocusComposer);
    draw(cx);
    let rows = listed(&view, cx);
    for (what, label, button) in [
        ("channel title", "Channel menu", MouseButton::Left),
        (
            "sidebar row",
            "general, current destination",
            MouseButton::Right,
        ),
        ("account", "Online", MouseButton::Left),
        ("server", "Matty Demo", MouseButton::Left),
    ] {
        click(label, button, cx);
        assert!(cx.debug_bounds("menu-popup-0").is_some(), "{what} opens");
        check(what, &rows, &mut failures, cx);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The channel menu is short: what changes the channel itself is in Channel
/// info, and still a palette command.
#[gpui_kit::test]
fn the_channel_menu_leaves_changing_the_channel_to_its_info(cx: &mut TestAppContext) {
    let (view, mut cx) = open(cx);
    let cx = &mut cx;
    cx.dispatch_action(actions::FocusComposer);
    draw(cx);
    let rows = listed(&view, cx);
    click("Channel menu", MouseButton::Left, cx);
    assert_eq!(
        top_level(cx),
        [
            "info",
            "favorite",
            "mute",
            "notifications",
            "copy-link",
            "find",
            // Then Move to, on a server that sent its categories.
            "view",
            "add-members",
            "leave"
        ]
    );
    press("escape", cx);
    for id in [
        "header",
        "purpose",
        "rename",
        "manage-members",
        "create-like",
        "convert",
        "archive",
    ] {
        assert!(rows.contains_key(&format!("channel.menu.{id}")), "{id}");
    }

    // Each of them is in Channel info, on screen without a hover, and opens
    // what the menu opened.
    for button in [
        "Rename channel",
        "Add a channel purpose",
        "Edit channel header",
        "Convert to private channel…",
        "Archive channel…",
    ] {
        click("Channel info", MouseButton::Left, cx);
        click(button, MouseButton::Left, cx);
        assert!(!dialogs(cx).is_empty(), "{button} opens a dialog");
        press("escape", cx);
        assert!(dialogs(cx).is_empty(), "{button}: Escape closes it");
        click("Close", MouseButton::Left, cx);
    }
}

/// The labels of the dialogs on screen.
fn dialogs(cx: &mut VisualTestContext) -> Vec<String> {
    use gpui_kit::test::TestQueryExt as _;
    draw(cx);
    cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .filter(|element| {
                matches!(
                    element.role(),
                    Some(gpui_kit::Role::Dialog | gpui_kit::Role::AlertDialog)
                )
            })
            .map(|element| element.label().unwrap_or_default().to_owned())
            .collect()
    })
}

/// What the element labelled `label` holds.
fn value(label: &str, cx: &mut VisualTestContext) -> String {
    use gpui_kit::test::TestQueryExt as _;
    draw(cx);
    cx.update(|window, _| {
        let elements = window.find_all_by_label(label);
        let values: Vec<_> = elements.iter().filter_map(|e| e.value()).collect();
        values.join("|")
    })
}

/// Runs the palette's first row for `query`, from wherever focus is.
fn run(query: &str, cx: &mut VisualTestContext) {
    let keys = if cfg!(target_os = "macos") {
        "cmd-shift-p"
    } else {
        "ctrl-shift-p"
    };
    press(keys, cx);
    cx.simulate_input(query);
    press("enter", cx);
    draw(cx);
}

/// In split view the palette is the focused pane's: its rows act on that
/// pane's channel and selected message.
#[gpui_kit::test]
fn the_palette_acts_on_the_focused_pane(cx: &mut TestAppContext) {
    let (view, mut cx) = open(cx);
    let cx = &mut cx;
    click("Priya Nair, 📆 In a meeting", MouseButton::Left, cx);
    cx.dispatch_action(actions::OpenInSplitView);
    draw(cx);
    let (second, posts) = cx.update(|_, cx| test_support::split(&view, cx)).unwrap();
    assert_ne!(
        Some(&second),
        cx.update(|_, cx| test_support::main_channel(&view, cx))
            .as_ref()
    );
    press("shift-tab", cx);
    run("Copy text", cx);
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_ref(), posts.last(), "the second pane's message");
    let rows = listed(&view, cx);
    assert!(rows.contains_key("channel.mark-read"));
    assert!(rows.contains_key("composer.format.table"));
}

/// The composer's formats run from the palette, and their keys still format
/// once.
#[gpui_kit::test]
fn the_palette_formats_the_draft(cx: &mut TestAppContext) {
    let (_, mut cx) = open(cx);
    let cx = &mut cx;
    cx.dispatch_action(actions::FocusComposer);
    draw(cx);
    let (all, bold) = if cfg!(target_os = "macos") {
        ("cmd-a", "cmd-b")
    } else {
        ("ctrl-a", "ctrl-b")
    };
    cx.simulate_input("hello");
    press(all, cx);
    press(bold, cx);
    assert_eq!(value("Message", cx), "**hello**");
    press(all, cx);
    run("Bold", cx);
    assert_eq!(value("Message", cx), "hello");
    press(all, cx);
    run("Checklist", cx);
    assert_eq!(value("Message", cx), "- [ ] hello");
}

/// The Menu key and Shift+F10 on a focused sidebar row open that row's
/// menu.
#[gpui_kit::test]
fn a_key_opens_the_focused_rows_menu(cx: &mut TestAppContext) {
    let (_, mut cx) = open(cx);
    let cx = &mut cx;
    use gpui_kit::test::TestQueryExt as _;
    // Tab into the list, at the open channel.
    let there = (0..200).any(|_| {
        cx.update(|window, cx| window.focus_next(cx));
        draw(cx);
        cx.update(|window, _| {
            window
                .find_all_by_label("general, current destination")
                .iter()
                .any(|row| row.focused() == Some(true))
        })
    });
    assert!(there, "Tab reaches the open channel's row");
    for key in ["menu", "shift-f10"] {
        press(key, cx);
        let ids: Vec<_> = drawn(cx).into_iter().map(|item| item.id).collect();
        assert!(
            ids.iter().any(|id| id == "sidebar.row.copy-link"),
            "{key}: {ids:?}"
        );
        press("escape", cx);
        assert!(cx.debug_bounds("menu-popup-0").is_none());
    }
}

/// The selected message's commands as the palette names them, by id: an
/// item's name tells whether its message is pinned, saved and so on.
fn named(view: &AnyView, cx: &mut VisualTestContext) -> BTreeMap<String, String> {
    cx.dispatch_action(actions::CommandPalette);
    draw(cx);
    let commands = cx.update(|_, cx| test_support::palette_commands(view, cx));
    press("escape", cx);
    commands
        .into_iter()
        .filter(|(id, _, _)| id.starts_with("post."))
        .map(|(id, name, _)| (id, name.to_string()))
        .collect()
}

/// The letter beside an item runs it while the menu is open, also when the
/// item is in the closed More submenu, as **Pin to channel** (P) is. The
/// menu, the selected message under it and type-ahead all hear letters:
/// one press runs one command, and the rest of a typed word runs none.
#[gpui_kit::test]
fn a_letter_in_the_open_menu_runs_one_command(cx: &mut TestAppContext) {
    let (view, mut cx) = open(cx);
    let cx = &mut cx;
    cx.dispatch_action(actions::FocusComposer);
    draw(cx);
    press("shift-tab", cx);
    for (keys, item, name) in [
        ("p", "post.menu.pin", "Unpin from channel"),
        ("p", "post.menu.pin", "Pin to channel"),
        ("p i n", "post.menu.pin", "Unpin from channel"),
        ("s", "post.menu.save", "Unsave"),
        // No item has it, and no label starts with it.
        ("x", "", ""),
    ] {
        let before = named(&view, cx);
        press("shift-f10", cx);
        assert!(
            !top_level(cx).contains(&"pin".to_owned()),
            "Pin is in the closed More"
        );
        press(keys, cx);
        assert_eq!(cx.debug_bounds("menu-popup-0").is_some(), item.is_empty());
        if item.is_empty() {
            press("escape", cx);
        }
        assert!(dialogs(cx).is_empty(), "{keys:?} opens nothing");
        assert_eq!(value("Message", cx), "", "{keys:?} types nothing");
        let after = named(&view, cx);
        assert!(before.keys().eq(after.keys()), "{keys:?}");
        let changed: Vec<_> = after
            .iter()
            .filter(|(id, name)| before.get(*id) != Some(name))
            .map(|(id, name)| (id.as_str(), name.as_str()))
            .collect();
        let expected: Vec<_> = (!item.is_empty())
            .then_some((item, name))
            .into_iter()
            .collect();
        assert_eq!(changed, expected, "{keys:?}");
    }
}
