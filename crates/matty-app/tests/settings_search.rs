//! Settings search finds what people call things: a font, a theme, the
//! 24-hour clock, telemetry, the toolbar, dark mode, a language or a key,
//! each under the page and card that keeps it.
#![allow(clippy::unwrap_used)]

use gpui_kit::{AnyView, IntoElement, Render, TestAppContext, VisualTestContext};
use matty_app::{actions, test_support};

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

#[gpui_kit::test]
fn a_search_finds_what_a_person_means(cx: &mut TestAppContext) {
    cx.update(|cx| {
        test_support::init(cx);
        // The same in every test here: the first value set in a process stays.
        matty_app::preview::set("servers".into());
    });
    let window = cx.add_window(|window, cx| Root(test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let cx = &mut cx;
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1400.)));
    let mut missing = Vec::new();
    for (query, found) in [
        ("font", "Interface and messages"),
        ("theme", "New theme from Graphite"),
        ("24", "24-hour"),
        ("telemetry", "Anonymous usage count"),
        ("toolbar", "Formatting bar"),
        ("dark", "System"),
        ("language", "Check spelling"),
        ("notification preferences", "Notify me about"),
    ] {
        let labels = search(query, cx);
        if !labels.iter().any(|label| label.starts_with(found)) {
            missing.push(format!("{query:?} does not find {found:?}: {labels:?}"));
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    assert!(
        search("no such setting", cx).len() < search("font", cx).len(),
        "words nothing has find nothing"
    );
}

/// Every setting, folded behind "More options" or not, is found by its own
/// title.
#[gpui_kit::test]
fn every_setting_is_found_by_its_title(cx: &mut TestAppContext) {
    use matty_app::settings::{MessageDisplay, RemoteImages, SettingsStore};
    cx.update(|cx| {
        test_support::init(cx);
        matty_app::preview::set("servers".into());
        // The rows that show only then.
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |s| {
                s.display = MessageDisplay::Compact;
                s.quiet_hours.on = true;
                s.mention_reminder_hours = 1;
                s.load_remote_images = RemoteImages::Ask;
                s.dictionary = vec!["gpui".into()];
            })
        });
    });
    let window = cx.add_window(|window, cx| Root(test_support::main_window(window, cx)));
    let (rows, folded, unfound) = window
        .update(cx, |root, window, cx| {
            test_support::unfound_settings(&root.0, window, cx)
        })
        .unwrap();
    assert!(unfound.is_empty(), "{}", unfound.join("\n"));
    assert!(rows > 150 && folded > 40, "{rows} rows, {folded} folded");
}

/// A rare setting is behind its card's "More options". The search shows it
/// all the same, and its heading goes to it on its page, unfolded and in
/// view.
#[gpui_kit::test]
fn a_found_setting_opens_the_fold_it_is_in(cx: &mut TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|cx| {
        test_support::init(cx);
        matty_app::preview::set("servers".into());
    });
    let window = cx.add_window(|window, cx| Root(test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let cx = &mut cx;
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1280.), gpui_kit::px(800.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    let click = |label: &str, cx: &mut VisualTestContext| {
        let at = cx.update(|window, _| window.find_by_label(label).bounds().center());
        cx.simulate_click(at, gpui_kit::Modifiers::none());
        draw(cx);
    };
    draw(cx);
    cx.dispatch_action(actions::OpenSettings);
    draw(cx);
    click("Messages", cx);
    let shows = |label: &str, cx: &mut VisualTestContext| labels(cx).iter().any(|l| l == label);
    assert!(shows("More options, Writing", cx), "{:?}", labels(cx));
    assert!(!shows("Clean pasted links", cx), "a rare row is folded");
    click("Search settings", cx);
    cx.simulate_input("clean pasted");
    draw(cx);
    assert!(shows("Clean pasted links", cx), "the search finds it");
    click("Show Messages › Writing", cx);
    for _ in 0..12 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(50));
        draw(cx);
    }
    assert!(shows("Clean pasted links", cx), "its fold is open");
    assert!(shows("Undo send", cx), "on its own page, not in results");
    let row = cx.update(|window, _| window.find_all_by_label("Clean pasted links")[0].bounds());
    assert!(
        row.top() > gpui_kit::px(60.) && row.bottom() < gpui_kit::px(780.),
        "in view: {row:?}"
    );
}

/// A search result's heading goes to its row and stays there, also where the
/// card has the row's id, and where the rows drag to reorder.
#[gpui_kit::test]
fn a_heading_goes_to_its_row_and_stays(cx: &mut TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|cx| {
        test_support::init(cx);
        matty_app::preview::set("servers".into());
    });
    let window = cx.add_window(|window, cx| Root(test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let cx = &mut cx;
    // Low, so that every page scrolls.
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1280.), gpui_kit::px(330.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    let click = |label: &str, cx: &mut VisualTestContext| {
        let at = cx.update(|window, _| window.find_by_label(label).bounds().center());
        cx.simulate_click(at, gpui_kit::Modifiers::none());
        draw(cx);
    };
    for (query, heading, row) in [
        (
            "notify my phone",
            "Show Notifications › Phone and email",
            "Notify my phone about",
        ),
        ("acme", "Show Servers › Saved servers", "Acme Corp options"),
    ] {
        draw(cx);
        cx.dispatch_action(actions::OpenSettings);
        draw(cx);
        click("Search settings", cx);
        cx.simulate_input(query);
        draw(cx);
        click(heading, cx);
        let mut tops = Vec::new();
        for _ in 0..12 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(20));
            draw(cx);
            tops.push(cx.update(|window, _| window.find_all_by_label(row)[0].bounds().top()));
        }
        // Settings has finished opening by then.
        let settled = &tops[7..];
        assert!(settled.iter().all(|top| *top == settled[0]), "{tops:?}");
        assert!(
            settled[0] > gpui_kit::px(60.) && settled[0] < gpui_kit::px(140.),
            "{row} is at the top: {tops:?}"
        );
        cx.simulate_keystrokes("escape");
        draw(cx);
    }
}

/// "More options" counts what differs from its default, not the channels
/// that are behind it because there are many.
#[gpui_kit::test]
fn many_channels_with_choices_are_not_changed_options(cx: &mut TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|cx| {
        test_support::init(cx);
        matty_app::preview::set("servers".into());
        matty_app::settings::SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |s| {
                s.keywords_ignored = (0..9).map(|n| format!("channel{n}")).collect();
            })
        });
    });
    let window = cx.add_window(|window, cx| Root(test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let cx = &mut cx;
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1280.), gpui_kit::px(800.)));
    cx.run_until_parked();
    cx.dispatch_action(actions::OpenSettings);
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let at = cx.update(|window, _| window.find_by_label("Messages").bounds().center());
    cx.simulate_click(at, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let folds: Vec<String> = labels(cx)
        .into_iter()
        .filter(|label| label.starts_with("More options, Channels"))
        .collect();
    assert_eq!(folds.len(), 1, "{:?}", labels(cx));
    assert!(!folds[0].contains("changed"), "{folds:?}");
}

/// The labels of what Settings shows for `query`.
fn search(query: &str, cx: &mut VisualTestContext) -> Vec<String> {
    use gpui_kit::test::TestQueryExt as _;
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    draw(cx);
    let behind: Vec<String> = labels(cx);
    cx.dispatch_action(actions::OpenSettings);
    draw(cx);
    let field = cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .find(|element| element.label() == Some("Search settings"))
            .unwrap()
            .bounds()
            .center()
    });
    cx.simulate_click(field, gpui_kit::Modifiers::none());
    cx.simulate_input(query);
    draw(cx);
    let found = labels(cx);
    // Escape clears the search, then closes.
    for _ in 0..2 {
        cx.simulate_keystrokes("escape");
        draw(cx);
    }
    let mut behind = behind;
    found
        .into_iter()
        .filter(
            |label| match behind.iter().position(|other| other == label) {
                Some(at) => {
                    behind.remove(at);
                    false
                }
                None => true,
            },
        )
        .collect()
}

fn labels(cx: &mut VisualTestContext) -> Vec<String> {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|window, _| {
        window
            .elements()
            .iter()
            .filter_map(|element| element.label().map(str::to_owned))
            .collect()
    })
}
