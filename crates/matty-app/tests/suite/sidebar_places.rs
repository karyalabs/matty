//! The sidebar is a list of places with exactly one selected row; Mentions
//! and Saved are panels that never select a row
//! (docs/specs/sidebar-places-and-switching.md §1, matty#878).

use crate::common::{self, Drive};
use gpui_kit::{Modifiers, MouseButton, VisualTestContext};

#[gpui_kit::test]
fn one_row_is_selected_and_panels_never_select_one(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");

    // The listing rows are gone; Threads stays, Drafts shows with drafts.
    let all = cx.labels();
    for gone in ["Unreads", "Mentions", "Saved"] {
        assert!(!all.iter().any(|l| l == gone), "{gone} is still a row");
    }
    assert_eq!(cx.open_rows(), ["general"]);

    // Threads is a place: it alone is selected.
    cx.click_starting("Threads");
    assert_eq!(cx.open_rows(), ["Threads"]);

    // Mentions is a panel: from Threads it goes back to the channel, which
    // alone is selected again. (The Threads header has no room for the
    // button; its shortcut does the same.)
    cx.update(|window, cx| {
        window.dispatch_action(Box::new(matty_app::actions::RecentMentions), cx)
    });
    cx.run_until_parked();
    assert_eq!(cx.open_rows(), ["general"]);

    // The header button toggles the panel and still selects no row.
    cx.click_starting("Recent mentions");
    assert_eq!(cx.open_rows(), ["general"]);
}

/// What the channel counts as seen while the user writes follows what
/// marks it read: with Threads or Drafts over it, it isn't shown (#2006).
#[gpui_kit::test]
fn the_channel_is_not_in_view_behind_threads_or_drafts(cx: &mut gpui_kit::TestAppContext) {
    let (main, mut cx) = common::active_view(cx, "1");
    let in_view = |cx: &mut VisualTestContext| {
        cx.redraw();
        cx.update(|_, cx| matty_app::test_support::channel_in_view(&main, cx))
    };
    assert!(in_view(&mut cx));

    for place in ["Threads", "Drafts"] {
        cx.click_starting(place);
        assert!(!in_view(&mut cx), "{place} covers the channel");
        cx.click_starting("general");
        assert!(in_view(&mut cx), "back from {place}");
    }
}

/// A middle click on a channel row opens it in a window of its own, as a
/// browser opens a link in a new tab, and leaves the main window where it
/// was.
#[gpui_kit::test]
fn a_middle_click_pops_a_channel_out(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    assert_eq!(cx.open_rows(), ["general"]);

    let before = cx.update(|_, cx| cx.windows().len());
    let center = cx.place_of("random", |l| l.starts_with("random")).center();
    // A release alone, from a press somewhere else, opens nothing.
    cx.simulate_mouse_move(center, None, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Middle, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| cx.windows().len()), before);

    cx.mouse(center, MouseButton::Middle);

    assert_eq!(cx.update(|_, cx| cx.windows().len()), before + 1);
    assert_eq!(cx.open_rows(), ["general"]);
}

/// Alt+click on a category's name folds every category, and again opens
/// them all, as Slack does with its sections.
#[gpui_kit::test]
fn an_alt_click_folds_every_category(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    let shown = |cx: &mut VisualTestContext, row: &str| {
        cx.labels().iter().any(|label| label.starts_with(row))
    };
    assert!(shown(&mut cx, "random"));
    assert!(shown(&mut cx, "Priya, Sam"));
    let headers: Vec<String> = cx
        .labels()
        .into_iter()
        .filter(|label| label == "Channels" || label == "Direct messages")
        .collect();
    assert_eq!(headers.len(), 2, "{headers:?}");

    let alt_click = |cx: &mut VisualTestContext, name: &str| {
        let center = cx.center(name);
        let alt = Modifiers {
            alt: true,
            ..Modifiers::none()
        };
        cx.simulate_mouse_move(center, None, alt);
        cx.simulate_mouse_down(center, MouseButton::Left, alt);
        cx.simulate_mouse_up(center, MouseButton::Left, alt);
        cx.run_until_parked();
    };
    alt_click(&mut cx, "Channels");
    assert!(!shown(&mut cx, "random"), "Channels is still open");
    assert!(
        !shown(&mut cx, "Priya, Sam"),
        "Direct messages is still open"
    );
    alt_click(&mut cx, "Direct messages");
    assert!(shown(&mut cx, "random"));
    assert!(shown(&mut cx, "Priya, Sam"));
}

/// A middle click on a message's replies opens the thread in a window of
/// its own; a release alone, from a press elsewhere, does nothing.
#[gpui_kit::test]
fn a_middle_click_pops_a_thread_out(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");

    let before = cx.update(|_, cx| cx.windows().len());
    // Scroll back through the channel until a message with replies shows.
    let find = |cx: &mut VisualTestContext| {
        let height = cx.update(|window, _| window.viewport_size().height);
        let mut seen = cx.seen().into_iter();
        // Virtualized rows can sit behind the header or composer. Aim at the
        // reply footer itself in the middle of the view.
        seen.find_map(|element| {
            let center = element.bounds().center();
            let footer = element.label()?.starts_with("Open thread,");
            (footer && center.y > height * 0.25 && center.y < height * 0.65).then_some(center)
        })
    };
    let mut center = find(&mut cx);
    for _ in 0..20 {
        if center.is_some() {
            break;
        }
        cx.wheel_back();
        center = find(&mut cx);
    }
    let center = center.unwrap_or_else(|| panic!("{:?}", cx.labels()));
    let closes =
        |cx: &mut VisualTestContext| cx.labels().iter().filter(|label| *label == "Close").count();
    let panes = closes(&mut cx);
    cx.simulate_mouse_move(center, None, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Middle, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| cx.windows().len()), before);

    cx.mouse(center, MouseButton::Middle);
    assert_eq!(cx.update(|_, cx| cx.windows().len()), before + 1);
    // The thread did not also open in the main window's pane.
    assert_eq!(closes(&mut cx), panes);
}

#[gpui_kit::test]
fn close_read_conversations_keeps_the_unread_ones(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    let rows = |cx: &mut VisualTestContext| -> Vec<String> {
        cx.labels()
            .into_iter()
            .filter_map(|label| label.strip_prefix("Options for ").map(str::to_owned))
            .filter(|row| {
                ["Sam Okafor", "Jonas Weber", "Lena Fischer", "Priya, Sam"].contains(&row.as_str())
            })
            .collect()
    };
    assert_eq!(rows(&mut cx).len(), 4, "{:?}", rows(&mut cx));

    cx.click_starting("Direct messages options");
    cx.click_starting("Close read conversations (3)");
    // It asks first; Cancel keeps them.
    cx.click_starting("Cancel");
    assert_eq!(rows(&mut cx).len(), 4);

    cx.click_starting("Direct messages options");
    cx.click_starting("Close read conversations (3)");
    cx.click_starting("Close");
    // The unread one stays.
    assert_eq!(rows(&mut cx), vec!["Lena Fischer".to_owned()]);
}

/// Next unread finishes this team before it leaves: the channels below, the
/// ones above, then its unread threads, and only then the next team. The
/// line at the end of the channel names the same place.
#[gpui_kit::test]
fn next_unread_finishes_this_team_first(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    let cx = &mut cx;
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(900.)));
    cx.update(|window, _| window.activate_window());
    // Threads stays unread (opening it reads nothing), and still the walk
    // moves on to Design Guild after it.
    for place in [
        "town-square",
        "help-desk",
        "Lena Fischer, 🎧 Focusing",
        "design",
        "Priya Nair, 📆 In a meeting",
        "Threads",
        "critique",
    ] {
        cx.press("alt-shift-down");
        assert_eq!(cx.open_rows(), vec![place.to_owned()]);
        if place.starts_with("Priya") {
            let all = cx.labels();
            assert!(
                all.iter()
                    .any(|label| label == "Next unread: Threads · 1 mention"),
                "{all:?}"
            );
        }
    }
}

/// After Next unread is clicked, a space is text and not another press.
#[gpui_kit::test]
fn typing_after_next_unread_goes_to_the_message_box(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    let cx = &mut cx;
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(900.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.click_starting("Next unread: town-square");
    assert_eq!(cx.open_rows(), ["town-square"]);
    cx.press("h i space t");
    assert_eq!(cx.open_rows(), ["town-square"]);
}

/// Recent mentions opens on the recent ones, with no count of what is left;
/// Handled comes with the first mark and goes with the last.
#[gpui_kit::test]
fn recent_mentions_is_not_a_backlog(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    let cx = &mut cx;
    cx.run_until_parked();
    cx.click_starting("Recent mentions");
    let tabs = |cx: &mut VisualTestContext| {
        cx.labels()
            .into_iter()
            .filter(|label| {
                ["Recent", "Handled", "Later", "To answer"]
                    .iter()
                    .any(|tab| label == tab || label.starts_with(&format!("{tab} (")))
            })
            .collect::<Vec<_>>()
    };
    assert!(tabs(cx).is_empty(), "all of it is recent");
    let mark = cx
        .label_ending("mention as handled")
        .expect("a mention to mark");
    cx.click_starting(&mark);
    assert_eq!(tabs(cx), ["Recent", "Handled (1)"]);
    cx.click_starting("Handled (1)");
    let back = cx
        .label_ending("mention back to Recent")
        .expect("the marked one, on Handled");
    cx.click_starting(&back);
    assert!(tabs(cx).is_empty(), "nothing handled, no tab for it");
    // Marking another stays on Recent, though Handled was open before.
    cx.click_starting(&mark);
    assert_eq!(tabs(cx), ["Recent", "Handled (1)"]);
    assert!(
        !cx.labels().contains(&back),
        "the marked one is on Handled, which is not open"
    );
    cx.click_starting("Handled (1)");
    cx.click_starting(&back);
    // All of them at once is a menu away.
    cx.click_starting("More options");
    cx.click_starting("Mark all handled");
    assert_eq!(tabs(cx), ["Recent", "Handled (2)"]);
}
