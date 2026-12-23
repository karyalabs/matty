//! The quick switcher across teams and servers (#90, #206), over the
//! `MATTY_PREVIEW=servers` fixtures: three teams on the shown server and
//! two other saved servers. Cmd/Ctrl+K lists other teams' channels, named
//! by team, and the teams; picking one switches team first. "Search all
//! servers" lists the other servers' channels; picking one switches server.

use crate::common::{self, Drive};
use gpui_kit::VisualTestContext;

/// The switcher's rows, top to bottom, as far as they are drawn.
fn options(cx: &mut VisualTestContext) -> Vec<String> {
    cx.seen()
        .into_iter()
        .filter(|element| element.role() == Some(gpui_kit::Role::ListBoxOption))
        .filter_map(|element| element.label().map(str::to_owned))
        .collect()
}

fn switcher(cx: &mut VisualTestContext, query: &str) {
    let keys = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    cx.press(keys);
    // The field takes focus on the frame after the dialog mounts, which a
    // test window never asks for; a click puts it there.
    cx.click("Search commands");
    if !query.is_empty() {
        cx.write(query);
    }
}

#[gpui_kit::test]
fn the_switcher_reaches_every_team_and_other_servers(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "servers");
    // Typing reaches a field only in the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(cx.open_row(), "general");

    // With no query, unread rows lead, other teams' among them.
    switcher(&mut cx, "");
    let rows = options(&mut cx);
    assert_eq!(rows.first().map(String::as_str), Some("design"), "{rows:?}");
    assert!(rows.iter().any(|row| row == "critique"), "{rows:?}");

    // Another team's channel: Enter switches team, then opens it.
    cx.write("critiq");
    let rows = options(&mut cx);
    assert_eq!(
        rows.first().map(String::as_str),
        Some("critique"),
        "{rows:?}"
    );
    cx.press("enter");
    assert_eq!(cx.open_row(), "critique");
    assert!(cx.has("motion"), "Design Guild's sidebar shows");

    // A team by name: picking it switches to it.
    switcher(&mut cx, "open source");
    let rows = options(&mut cx);
    assert!(rows.iter().any(|row| row == "Open Source"), "{rows:?}");
    cx.click("Open Source");
    assert!(cx.has("contributors"), "Open Source's sidebar shows");
    assert_eq!(cx.open_row(), "town-square");

    // Matty's channels are still a keystroke away, from Open Source.
    switcher(&mut cx, "help-d");
    assert_eq!(
        options(&mut cx).first().map(String::as_str),
        Some("help-desk")
    );
    cx.press("escape");
    cx.press("escape");

    // Another server's channel: offered behind "Search all servers".
    switcher(&mut cx, "deploys");
    let all = "Search all servers for \u{201c}deploys\u{201d}";
    let rows = options(&mut cx);
    assert!(!rows.iter().any(|row| row == "deploys"), "{rows:?}");
    assert!(rows.iter().any(|row| row == all), "{rows:?}");
    cx.click(all);
    let rows = options(&mut cx);
    assert_eq!(
        rows.first().map(String::as_str),
        Some("deploys"),
        "{rows:?}"
    );
    let unnamed = cx.update(|window, _| gpuicn::audit::unnamed_controls(window));
    assert!(unnamed.is_empty(), "unnamed controls: {unnamed:?}");
    cx.press("enter");
    let composer = cx
        .seen()
        .into_iter()
        .any(|element| element.placeholder() == Some("Write to deploys"));
    assert!(composer, "deploys is open");
}

/// The keys typed right after Cmd/Ctrl+K reach the field, with no frame
/// drawn in between, and do again right after a pick: the bench run of
/// beta.14 lost every other switch because the dialog took focus back
/// from the field as it mounted, leaving the field empty and the last
/// pick's rows listed.
#[gpui_kit::test]
fn typing_right_after_opening_reaches_the_field_every_time(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "servers");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let open = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    for (query, channel) in [
        ("critiq", "critique"),
        ("motio", "motion"),
        ("critiq", "critique"),
    ] {
        let typed = query
            .chars()
            .map(String::from)
            .collect::<Vec<_>>()
            .join(" ");
        cx.press(&format!("{open} {typed} enter"));
        assert_eq!(cx.open_row(), channel, "after typing {query:?}");
        assert!(options(&mut cx).is_empty(), "the switcher closed");
    }

    // Opening again lists the rows for no query, not the last pick's.
    cx.press(open);
    let rows = options(&mut cx);
    assert!(rows.len() > 3, "{rows:?}");
    assert!(
        !rows
            .iter()
            .any(|row| row.starts_with("Search messages for")),
        "{rows:?}"
    );
}

#[gpui_kit::test]
fn ctrl_enter_opens_the_pick_in_a_new_window(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "servers");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let before = cx.update(|_, cx| cx.windows().len());
    let open = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    let pick = if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-enter"
    };
    cx.press(&format!("{open} r a n d o m {pick}"));
    assert_eq!(cx.update(|_, cx| cx.windows().len()), before + 1);
    // The main window stays where it was.
    assert_eq!(cx.open_row(), "general");
    assert!(options(&mut cx).is_empty(), "the switcher closed");
}

#[gpui_kit::test]
fn alt_enter_opens_the_pick_in_split_view(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "servers");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let composers =
        |cx: &mut VisualTestContext| cx.labels().iter().filter(|l| *l == "Message").count();
    assert_eq!(composers(&mut cx), 1);
    let open = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    cx.press(&format!("{open} r a n d o m alt-enter"));
    // A second pane, with a composer of its own, beside general.
    assert_eq!(composers(&mut cx), 2, "{:?}", cx.labels());
    assert!(options(&mut cx).is_empty(), "the switcher closed");
}

/// The sidebar's one field finds messages too: a click on Search messages
/// from there, and the search key in the switcher takes the words along.
#[gpui_kit::test]
fn the_sidebars_field_also_searches_messages(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "servers");
    let cx = &mut cx;
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1280.), gpui_kit::px(800.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let field = |cx: &mut VisualTestContext| {
        cx.seen()
            .into_iter()
            .filter(|element| element.label() == Some("Search messages"))
            .find_map(|element| element.value().map(str::to_owned))
    };
    let (jump, search) = if cfg!(target_os = "macos") {
        ("⌘K", "cmd-shift-f")
    } else {
        ("Ctrl+K", "ctrl-shift-f")
    };
    cx.click(&format!(
        "Jump to a channel or person, or search messages, {jump}"
    ));
    assert!(!options(cx).is_empty(), "the switcher opened");
    cx.click("Search messages");
    assert!(options(cx).is_empty(), "the switcher closed");
    assert_eq!(field(cx).as_deref(), Some(""), "an empty search opened");

    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    });
    cx.simulate_input("roadmap");
    cx.press(search);
    assert!(options(cx).is_empty());
    assert_eq!(field(cx).as_deref(), Some("roadmap"));
}
