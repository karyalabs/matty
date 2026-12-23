//! Joining and leaving teams (matty#745) over the preview fixtures: the
//! team tabs' More menu opens Join a team with the server's open teams, joining
//! one adds its tab and shows it, and a tab's right-click menu leaves it
//! after asking.

use crate::common::{self, Drive};
use gpui_kit::{Modifiers, MouseButton, VisualTestContext};

#[gpui_kit::test]
fn a_team_joins_from_the_tabs_and_leaves_from_its_menu(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");

    // The test window is narrow, so the tabs end in More, which holds
    // Join another team.
    cx.click_last("More teams");
    cx.click_last("Join another team\u{2026}");
    assert!(cx.has("Join Platform"));
    assert!(cx.has("Paste an invite link"));
    let unnamed = cx.update(|window, _| gpuicn::audit::unnamed_controls(window));
    assert!(unnamed.is_empty(), "unnamed controls: {unnamed:?}");

    cx.click_last("Join Platform");
    assert!(!cx.has("Join Platform"), "the dialog closed");
    assert!(cx.has("Platform"), "the joined team has a tab");

    cx.right_click_last("Platform");
    cx.click_last("Leave team\u{2026}");
    cx.click_last("Leave team");
    assert!(!cx.has("Platform"), "the team's tab is gone");
}

/// Join another team, from any team's tabs, closes on Escape and on a click
/// outside it, with one backdrop under it (matty#941: on a second team
/// neither worked and the backdrop was dimmer).
#[gpui_kit::test]
fn join_a_team_dismisses_from_every_team(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");

    // Wide enough for every tab, so the tabs end in the Join button.
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(900.)));
    cx.run_until_parked();
    let grip = cx.last("Resize sidebar");
    cx.simulate_mouse_down(grip, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        grip + gpui_kit::point(gpui_kit::px(300.), gpui_kit::px(0.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        grip + gpui_kit::point(gpui_kit::px(300.), gpui_kit::px(0.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    let open = |cx: &mut VisualTestContext| {
        cx.click_last("Join another team");
        assert!(cx.has("Paste an invite link"), "the dialog opened");
    };

    for team in [
        "Matty",
        "Design Guild, 3 mentions",
        "Open Source, unread messages",
    ] {
        cx.click_last(team);

        open(&mut cx);
        cx.press("escape");
        assert!(
            !cx.has("Paste an invite link"),
            "Escape closes it on {team}"
        );

        open(&mut cx);
        let corner = gpui_kit::point(gpui_kit::px(4.), gpui_kit::px(4.));
        cx.simulate_click(corner, Modifiers::none());
        cx.run_until_parked();
        assert!(
            !cx.has("Paste an invite link"),
            "a click outside closes it on {team}"
        );
    }
}

/// With no team left to join there is no search field, so the dialog must
/// not send focus to it: Escape and a click outside still close it, and
/// typing goes into the invite link (matty#941).
#[gpui_kit::test]
fn join_a_team_with_nothing_to_join_still_dismisses(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");

    let open = |cx: &mut VisualTestContext| {
        cx.click_last("More teams");
        cx.click_last("Join another team\u{2026}");
    };
    for team in ["Customer Success", "Platform", "Social"] {
        open(&mut cx);
        cx.click_last(&format!("Join {team}"));
    }

    open(&mut cx);
    assert!(cx.has("Paste an invite link"), "the dialog opened");
    assert!(!cx.has("Search teams"), "nothing to search");
    cx.write("x");
    let links = cx.all("Paste an invite link");
    let typed = links.iter().any(|link| link.value() == Some("x"));
    assert!(typed, "typing goes into the invite link");
    cx.press("escape");
    assert!(!cx.has("Paste an invite link"), "Escape closes it");

    open(&mut cx);
    let corner = gpui_kit::point(gpui_kit::px(4.), gpui_kit::px(4.));
    cx.simulate_click(corner, Modifiers::none());
    cx.run_until_parked();
    assert!(!cx.has("Paste an invite link"), "a click outside closes it");
}

/// A team tab's menu takes the keyboard like any menu: Escape closes it,
/// and Down picks View members, then Leave team, under Invite people
/// (matty#943, #988).
#[gpui_kit::test]
fn a_team_tabs_menu_answers_the_keyboard(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");

    for team in ["Matty", "Design Guild, 3 mentions"] {
        cx.right_click_last(team);
        assert!(cx.has("Leave team\u{2026}"), "the menu opened on {team}");
        cx.press("escape");
        assert!(
            !cx.has("Leave team\u{2026}"),
            "Escape closes the menu on {team}"
        );
    }

    cx.right_click_last("Matty");
    assert!(!cx.has("Search people"), "no members list yet");
    cx.press("down enter");
    assert!(cx.has("Search people"), "Down and Enter pick View members");
    cx.press("escape");

    cx.right_click_last("Matty");
    // View members, Mute for me (#1855), then Leave team.
    cx.press("down down down enter");
    assert!(
        cx.has("Leave team"),
        "Down three times and Enter pick Leave team"
    );
}

/// Leaving the team on screen moves the window to the team sync shows
/// next, and the channel left behind does not stay open over that team's
/// sidebar (matty#948).
#[gpui_kit::test]
fn leaving_the_team_on_screen_leaves_its_channel_too(cx: &mut gpui_kit::TestAppContext) {
    let (main, mut cx) = common::main_view(cx, "1");
    cx.run_until_parked();
    let channel = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| matty_app::test_support::main_channel(&main, cx))
    };
    let before = channel(&mut cx).expect("the preview opens a channel");

    cx.update(|window, cx| {
        matty_app::test_support::sync_teams(&main, &["design-guild", "open-source"], window, cx)
    });
    cx.run_until_parked();
    assert!(cx.has("critique"), "Design Guild's sidebar shows");
    let matty: Vec<String> = matty_app::preview::team_sidebar("matty")
        .categories
        .iter()
        .flat_map(|category| category.rows.iter().map(|row| row.id.to_string()))
        .collect();
    assert!(matty.contains(&before));
    let after = channel(&mut cx);
    assert!(
        after.as_ref().is_none_or(|id| !matty.contains(id)),
        "no channel of the left team stays open: {after:?}"
    );
}

/// Leave {team}? from a tab's menu closes on Escape and keeps the team
/// (matty#943; gpuicn 0.13.4 gave alert dialogs their Escape).
#[gpui_kit::test]
fn leave_team_asks_and_escape_keeps_the_team(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");

    for team in ["Matty", "Design Guild, 3 mentions"] {
        cx.right_click_last(team);
        cx.click_last("Leave team\u{2026}");
        assert!(cx.has("Leave team"), "Leave {team}? asks");
        cx.press("escape");
        assert!(!cx.has("Leave team"), "Escape closes it on {team}");
        assert!(cx.has(team), "{team} stays");
    }
}
