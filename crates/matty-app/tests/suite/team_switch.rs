//! Switching teams (#89) over the preview's three teams: the team tabs
//! under the sidebar header and their More menu (matty#879) and
//! Cmd/Ctrl+Alt+1…9 and Up/Down show the picked team's sidebar, open its
//! town square the first time and where the user last was after that, and
//! Back returns to the other team's channel.
#![allow(clippy::unwrap_used)]

use crate::common::{self, has, open_row};
use gpui_kit::{Modifiers, MouseButton, VisualTestContext};

fn click(cx: &mut VisualTestContext, label: &str) {
    click_where(cx, |l| l == label, label)
}

fn click_where(cx: &mut VisualTestContext, matches: impl Fn(&str) -> bool, label: &str) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let center = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .find(|element| element.label().is_some_and(&matches))
            .unwrap_or_else(|| panic!("nothing is labelled {label:?}"))
            .bounds()
            .center()
    });
    cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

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
    // Its own test binary, so turning the fixtures on touches nothing else.
    let mut cx = common::main_window(cx, "1");
    cx.run_until_parked();
    assert_eq!(open_row(&mut cx), "general");
    assert!(has(&mut cx, "help-desk") && !has(&mut cx, "critique"));

    // The team tabs: at the default width Matty and Design Guild have
    // tabs (Design Guild's says it has mentions) and Open Source is under
    // More.
    assert!(has(&mut cx, "Matty"), "the current team has a tab");
    assert!(has(&mut cx, "More teams"), "Open Source is under More");
    click(&mut cx, "Design Guild, 3 mentions");
    assert!(has(&mut cx, "critique"), "Design Guild's channels show");
    assert!(!has(&mut cx, "help-desk"), "Matty's channels are gone");
    assert!(has(&mut cx, "Lena Fischer"), "direct messages stay");
    assert_eq!(open_row(&mut cx), "town-square");
    click(&mut cx, "critique");
    assert_eq!(open_row(&mut cx), "critique");

    // The first team's shortcut goes back to its channel.
    cx.simulate_keystrokes(&keys("1"));
    cx.run_until_parked();
    assert!(has(&mut cx, "help-desk") && !has(&mut cx, "critique"));
    assert_eq!(open_row(&mut cx), "general");

    // Next team returns to where the user was in Design Guild.
    cx.simulate_keystrokes(&keys("down"));
    cx.run_until_parked();
    assert_eq!(open_row(&mut cx), "critique");
    // Previous team wraps around past the first.
    cx.simulate_keystrokes(&keys("up"));
    cx.run_until_parked();
    cx.simulate_keystrokes(&keys("up"));
    cx.run_until_parked();
    assert!(has(&mut cx, "contributors"), "Open Source's channels show");

    // Back goes to the last channel, in its own team.
    let back = if cfg!(target_os = "macos") {
        "cmd-["
    } else {
        "alt-left"
    };
    cx.simulate_keystrokes(back);
    cx.run_until_parked();
    assert_eq!(open_row(&mut cx), "general");
    assert!(has(&mut cx, "help-desk") && !has(&mut cx, "contributors"));

    let unnamed = cx.update(|window, _| gpuicn::audit::unnamed_controls(window));
    assert!(unnamed.is_empty(), "unnamed controls: {unnamed:?}");
}
