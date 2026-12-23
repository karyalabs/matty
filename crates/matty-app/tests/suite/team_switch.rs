//! Switching teams (#89) over the preview's three teams: the team tabs
//! under the sidebar header and their More menu (matty#879) and
//! Cmd/Ctrl+Alt+1…9 and Up/Down show the picked team's sidebar, open its
//! town square the first time and where the user last was after that, and
//! Back returns to the other team's channel.

use crate::common::{self, Drive};

fn keys(n: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("cmd-alt-{n}")
    } else {
        format!("ctrl-alt-{n}")
    }
}

#[gpui_kit::test]
fn picking_a_team_shows_its_sidebar_and_remembers_where_you_were(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut cx = common::main_window(cx, "1");
    assert_eq!(cx.open_row(), "general");
    assert!(cx.has("help-desk") && !cx.has("critique"));

    // The team tabs: at the default width Matty and Design Guild have
    // tabs (Design Guild's says it has mentions) and Open Source is under
    // More.
    assert!(cx.has("Matty"), "the current team has a tab");
    assert!(cx.has("More teams"), "Open Source is under More");
    cx.click("Design Guild, 3 mentions");
    assert!(cx.has("critique"), "Design Guild's channels show");
    assert!(!cx.has("help-desk"), "Matty's channels are gone");
    assert!(cx.has("Lena Fischer"), "direct messages stay");
    assert_eq!(cx.open_row(), "town-square");
    cx.click("critique");
    assert_eq!(cx.open_row(), "critique");

    // The first team's shortcut goes back to its channel.
    cx.press(&keys("1"));
    assert!(cx.has("help-desk") && !cx.has("critique"));
    assert_eq!(cx.open_row(), "general");

    // Next team returns to where the user was in Design Guild.
    cx.press(&keys("down"));
    assert_eq!(cx.open_row(), "critique");
    // Previous team wraps around past the first.
    cx.press(&keys("up"));
    cx.press(&keys("up"));
    assert!(cx.has("contributors"), "Open Source's channels show");

    // Back goes to the last channel, in its own team.
    let back = if cfg!(target_os = "macos") {
        "cmd-["
    } else {
        "alt-left"
    };
    cx.press(back);
    assert_eq!(cx.open_row(), "general");
    assert!(cx.has("help-desk") && !cx.has("contributors"));

    let unnamed = cx.update(|window, _| gpuicn::audit::unnamed_controls(window));
    assert!(unnamed.is_empty(), "unnamed controls: {unnamed:?}");
}
