//! The sidebar is a list of places with exactly one selected row; Mentions
//! and Saved are panels that never select a row
//! (docs/specs/sidebar-places-and-switching.md §1, matty#878).
#![allow(clippy::unwrap_used)]

use gpui_kit::{AnyView, IntoElement, Modifiers, MouseButton, Render, VisualTestContext};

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

fn labels(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .filter_map(|element| element.label().map(|label| label.to_string()))
            .collect()
    })
}

/// The rows the sidebar marks as the current destination.
fn current(cx: &mut VisualTestContext) -> Vec<String> {
    labels(cx)
        .into_iter()
        .filter_map(|label| {
            label
                .strip_suffix(", current destination")
                .map(str::to_owned)
        })
        .collect()
}

fn click(cx: &mut VisualTestContext, starts_with: &str) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let center = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .find(|element| element.label().is_some_and(|l| l.starts_with(starts_with)))
            .unwrap_or_else(|| panic!("no element labelled {starts_with}"))
            .bounds()
            .center()
    });
    cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

#[gpui_kit::test]
fn one_row_is_selected_and_panels_never_select_one(cx: &mut gpui_kit::TestAppContext) {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();

    // The listing rows are gone; Threads stays, Drafts shows with drafts.
    let all = labels(&mut cx);
    for gone in ["Unreads", "Mentions", "Saved"] {
        assert!(!all.iter().any(|l| l == gone), "{gone} is still a row");
    }
    assert_eq!(current(&mut cx), vec!["general".to_owned()]);

    // Threads is a place: it alone is selected.
    click(&mut cx, "Threads");
    assert_eq!(current(&mut cx), vec!["Threads".to_owned()]);

    // Mentions is a panel: from Threads it goes back to the channel, which
    // alone is selected again. (The Threads header has no room for the
    // button; its shortcut does the same.)
    cx.update(|window, cx| {
        window.dispatch_action(Box::new(matty_app::actions::RecentMentions), cx)
    });
    cx.run_until_parked();
    assert_eq!(current(&mut cx), vec!["general".to_owned()]);

    // The header button toggles the panel and still selects no row.
    click(&mut cx, "Recent mentions");
    assert_eq!(current(&mut cx), vec!["general".to_owned()]);
}

/// What the channel counts as seen while the user writes follows what
/// marks it read: with Threads or Drafts over it, it isn't shown (#2006).
#[gpui_kit::test]
fn the_channel_is_not_in_view_behind_threads_or_drafts(cx: &mut gpui_kit::TestAppContext) {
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
    cx.run_until_parked();
    let in_view = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|_, cx| matty_app::test_support::channel_in_view(&main, cx))
    };
    assert!(in_view(&mut cx));

    for place in ["Threads", "Drafts"] {
        click(&mut cx, place);
        assert!(!in_view(&mut cx), "{place} covers the channel");
        click(&mut cx, "general");
        assert!(in_view(&mut cx), "back from {place}");
    }
}

/// A middle click on a channel row opens it in a window of its own, as a
/// browser opens a link in a new tab, and leaves the main window where it
/// was.
#[gpui_kit::test]
fn a_middle_click_pops_a_channel_out(cx: &mut gpui_kit::TestAppContext) {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    assert_eq!(current(&mut cx), vec!["general".to_owned()]);

    let before = cx.update(|_, cx| cx.windows().len());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let center = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .find(|element| element.label().is_some_and(|l| l.starts_with("random")))
            .unwrap()
            .bounds()
            .center()
    });
    // A release alone, from a press somewhere else, opens nothing.
    cx.simulate_mouse_move(center, None, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Middle, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| cx.windows().len()), before);

    cx.simulate_mouse_down(center, MouseButton::Middle, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Middle, Modifiers::none());
    cx.run_until_parked();

    assert_eq!(cx.update(|_, cx| cx.windows().len()), before + 1);
    assert_eq!(current(&mut cx), vec!["general".to_owned()]);
}

/// Alt+click on a category's name folds every category, and again opens
/// them all, as Slack does with its sections.
#[gpui_kit::test]
fn an_alt_click_folds_every_category(cx: &mut gpui_kit::TestAppContext) {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext, row: &str| {
        labels(cx).iter().any(|label| label.starts_with(row))
    };
    assert!(shown(&mut cx, "random"));
    assert!(shown(&mut cx, "Priya, Sam"));
    let headers: Vec<String> = labels(&mut cx)
        .into_iter()
        .filter(|label| label == "Channels" || label == "Direct messages")
        .collect();
    assert_eq!(headers.len(), 2, "{headers:?}");

    let alt_click = |cx: &mut VisualTestContext, name: &str| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let center = cx.update(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window
                .elements()
                .into_iter()
                .find(|element| element.label().is_some_and(|l| l == name))
                .unwrap()
                .bounds()
                .center()
        });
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
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();

    let before = cx.update(|_, cx| cx.windows().len());
    // Scroll back through the channel until a message with replies shows.
    let find = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window
                .elements()
                .into_iter()
                // Virtualized rows can sit behind the header or composer.
                // Aim at the reply footer itself in the middle of the view.
                .filter(|element| {
                    element
                        .label()
                        .is_some_and(|l| l.starts_with("Open thread,"))
                })
                .map(|element| element.bounds().center())
                .find(|center| {
                    let height = window.viewport_size().height;
                    center.y > height * 0.25 && center.y < height * 0.65
                })
        })
    };
    let transcript = cx.update(|window, _| {
        let size = window.viewport_size();
        gpui_kit::point(size.width * 0.6, size.height * 0.5)
    });
    let mut center = find(&mut cx);
    for _ in 0..20 {
        if center.is_some() {
            break;
        }
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: transcript,
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                gpui_kit::px(0.),
                gpui_kit::px(300.),
            )),
            ..Default::default()
        });
        cx.run_until_parked();
        center = find(&mut cx);
    }
    let center = center.unwrap_or_else(|| panic!("{:?}", labels(&mut cx)));
    let closes =
        |cx: &mut VisualTestContext| labels(cx).iter().filter(|label| *label == "Close").count();
    let panes = closes(&mut cx);
    cx.simulate_mouse_move(center, None, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Middle, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| cx.windows().len()), before);

    cx.simulate_mouse_down(center, MouseButton::Middle, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Middle, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| cx.windows().len()), before + 1);
    // The thread did not also open in the main window's pane.
    assert_eq!(closes(&mut cx), panes);
}

#[gpui_kit::test]
fn close_read_conversations_keeps_the_unread_ones(cx: &mut gpui_kit::TestAppContext) {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    let rows = |cx: &mut VisualTestContext| -> Vec<String> {
        labels(cx)
            .into_iter()
            .filter_map(|label| label.strip_prefix("Options for ").map(str::to_owned))
            .filter(|row| {
                ["Sam Okafor", "Jonas Weber", "Lena Fischer", "Priya, Sam"].contains(&row.as_str())
            })
            .collect()
    };
    assert_eq!(rows(&mut cx).len(), 4, "{:?}", rows(&mut cx));

    click(&mut cx, "Direct messages options");
    click(&mut cx, "Close read conversations (3)");
    // It asks first; Cancel keeps them.
    click(&mut cx, "Cancel");
    assert_eq!(rows(&mut cx).len(), 4);

    click(&mut cx, "Direct messages options");
    click(&mut cx, "Close read conversations (3)");
    click(&mut cx, "Close");
    // The unread one stays.
    assert_eq!(rows(&mut cx), vec!["Lena Fischer".to_owned()]);
}

/// Next unread finishes this team before it leaves: the channels below, the
/// ones above, then its unread threads, and only then the next team. The
/// line at the end of the channel names the same place.
#[gpui_kit::test]
fn next_unread_finishes_this_team_first(cx: &mut gpui_kit::TestAppContext) {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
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
        cx.simulate_keystrokes("alt-shift-down");
        cx.run_until_parked();
        assert_eq!(current(cx), vec![place.to_owned()]);
        if place.starts_with("Priya") {
            let all = labels(cx);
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
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let cx = &mut cx;
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(900.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    click(cx, "Next unread: town-square");
    assert_eq!(current(cx), ["town-square"]);
    cx.simulate_keystrokes("h i space t");
    cx.run_until_parked();
    assert_eq!(current(cx), ["town-square"]);
}

/// Recent mentions opens on the recent ones, with no count of what is left;
/// Handled comes with the first mark and goes with the last.
#[gpui_kit::test]
fn recent_mentions_is_not_a_backlog(cx: &mut gpui_kit::TestAppContext) {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let cx = &mut cx;
    cx.run_until_parked();
    click(cx, "Recent mentions");
    let tabs = |cx: &mut VisualTestContext| {
        labels(cx)
            .into_iter()
            .filter(|label| {
                ["Recent", "Handled", "Later", "To answer"]
                    .iter()
                    .any(|tab| label == tab || label.starts_with(&format!("{tab} (")))
            })
            .collect::<Vec<_>>()
    };
    assert!(tabs(cx).is_empty(), "all of it is recent");
    let mark = labels(cx)
        .into_iter()
        .find(|label| label.ends_with("mention as handled"))
        .expect("a mention to mark");
    click(cx, &mark);
    assert_eq!(tabs(cx), ["Recent", "Handled (1)"]);
    click(cx, "Handled (1)");
    let back = labels(cx)
        .into_iter()
        .find(|label| label.ends_with("mention back to Recent"))
        .expect("the marked one, on Handled");
    click(cx, &back);
    assert!(tabs(cx).is_empty(), "nothing handled, no tab for it");
    // Marking another stays on Recent, though Handled was open before.
    click(cx, &mark);
    assert_eq!(tabs(cx), ["Recent", "Handled (1)"]);
    assert!(
        !labels(cx).contains(&back),
        "the marked one is on Handled, which is not open"
    );
    click(cx, "Handled (1)");
    click(cx, &back);
    // All of them at once is a menu away.
    click(cx, "More options");
    click(cx, "Mark all handled");
    assert_eq!(tabs(cx), ["Recent", "Handled (2)"]);
}
