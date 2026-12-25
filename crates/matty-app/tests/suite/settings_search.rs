//! Settings search finds what people call things: a font, a theme, the
//! 24-hour clock, telemetry, the toolbar, dark mode, a language or a key,
//! each under the page and card that keeps it.

use crate::common::{self, Drive};
use gpui_kit::{TestAppContext, VisualTestContext, px, size};
use matty_app::settings::{Settings, SettingsStore, ThemeChoice};
use matty_app::{actions, test_support};
use std::time::Duration;

#[gpui_kit::test]
fn a_search_finds_what_a_person_means(cx: &mut TestAppContext) {
    let cx = &mut open(cx, 1400., 1400.);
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
    use matty_app::settings::{MessageDisplay, RemoteImages};
    common::init(cx, "servers");
    // The rows that show only then.
    change(cx, |s| {
        s.display = MessageDisplay::Compact;
        s.quiet_hours.on = true;
        s.mention_reminder_hours = 1;
        s.load_remote_images = RemoteImages::Ask;
        s.dictionary = vec!["gpui".into()];
    });
    let (view, mut cx) = common::open_view(cx);
    let (rows, folded, unfound) =
        cx.update(|window, cx| test_support::unfound_settings(&view, window, cx));
    assert!(unfound.is_empty(), "{}", unfound.join("\n"));
    assert!(rows > 150 && folded > 40, "{rows} rows, {folded} folded");
}

/// A rare setting is behind its card's "More options". The search shows it
/// all the same, and its heading goes to it on its page, unfolded and in
/// view.
#[gpui_kit::test]
fn a_found_setting_opens_the_fold_it_is_in(cx: &mut TestAppContext) {
    let cx = &mut open(cx, 1280., 800.);
    open_settings(cx);
    cx.click("Messages");
    assert!(cx.has("More options, Writing"), "{:?}", cx.labels());
    assert!(!cx.has("Clean pasted links"), "a rare row is folded");
    cx.click("Search settings");
    cx.write("clean pasted");
    assert!(cx.has("Clean pasted links"), "the search finds it");
    cx.click("Show Messages › Writing");
    for _ in 0..12 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.redraw();
    }
    assert!(cx.has("Clean pasted links"), "its fold is open");
    assert!(cx.has("Undo send"), "on its own page, not in results");
    let row = cx.bounds("Clean pasted links");
    assert!(
        row.top() > px(60.) && row.bottom() < px(780.),
        "in view: {row:?}"
    );
}

/// A search result's heading goes to its row and stays there, also where the
/// card has the row's id, and where the rows drag to reorder.
#[gpui_kit::test]
fn a_heading_goes_to_its_row_and_stays(cx: &mut TestAppContext) {
    // Low, so that every page scrolls.
    let cx = &mut open(cx, 1280., 330.);
    for (query, heading, row) in [
        (
            "notify my phone",
            "Show Notifications › Phone and email",
            "Notify my phone about",
        ),
        ("acme", "Show Servers › Saved servers", "Acme Corp options"),
    ] {
        open_settings(cx);
        cx.click("Search settings");
        cx.write(query);
        cx.click(heading);
        let mut tops = Vec::new();
        for _ in 0..12 {
            cx.executor().advance_clock(Duration::from_millis(20));
            cx.redraw();
            tops.push(cx.bounds(row).top());
        }
        // Settings has finished opening by then.
        let settled = &tops[7..];
        assert!(settled.iter().all(|top| *top == settled[0]), "{tops:?}");
        assert!(
            settled[0] > px(60.) && settled[0] < px(140.),
            "{row} is at the top: {tops:?}"
        );
        cx.press("escape");
    }
}

/// A click on the size or the mode already chosen leaves it chosen.
#[gpui_kit::test]
fn choosing_what_is_chosen_changes_nothing(cx: &mut TestAppContext) {
    let cx = &mut open(cx, 1280., 1400.);
    cx.update(|_, cx| {
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |s| {
                s.theme = ThemeChoice::Light;
                s.text_scale = 1.15;
            })
        })
    });
    open_settings(cx);
    cx.click("Appearance");
    cx.click("Light");
    cx.click("Text size 115%");
    let (theme, scale) = cx.update(|_, cx| {
        let settings = SettingsStore::global(cx).read(cx).get();
        (settings.theme, settings.text_scale)
    });
    assert_eq!(theme, ThemeChoice::Light);
    assert_eq!(scale, 1.15);
}

/// "More options" counts what differs from its default, not the channels
/// that are behind it because there are many.
#[gpui_kit::test]
fn many_channels_with_choices_are_not_changed_options(cx: &mut TestAppContext) {
    common::init(cx, "servers");
    change(cx, |s| {
        s.keywords_ignored = (0..9).map(|n| format!("channel{n}")).collect();
    });
    let cx = &mut sized(cx, 1280., 800.);
    open_settings(cx);
    cx.click("Messages");
    let mut folds = cx.labels();
    folds.retain(|label| label.starts_with("More options, Channels"));
    assert_eq!(folds.len(), 1, "{:?}", cx.labels());
    assert!(!folds[0].contains("changed"), "{folds:?}");
}

fn change(cx: &mut TestAppContext, to: impl FnOnce(&mut Settings)) {
    cx.update(|cx| SettingsStore::global(cx).update(cx, |store, cx| store.update(cx, to)));
}

/// The main window of this size over the servers fixtures: the same in every
/// test here, since the first value set in a process stays.
fn open(cx: &mut TestAppContext, width: f32, height: f32) -> VisualTestContext {
    common::init(cx, "servers");
    sized(cx, width, height)
}

fn sized(cx: &mut TestAppContext, width: f32, height: f32) -> VisualTestContext {
    let (_, cx) = common::open_view(cx);
    cx.simulate_resize(size(px(width), px(height)));
    cx
}

fn open_settings(cx: &mut VisualTestContext) {
    cx.redraw();
    cx.dispatch_action(actions::OpenSettings);
    cx.redraw();
}

/// The labels of what Settings shows for `query`.
fn search(query: &str, cx: &mut VisualTestContext) -> Vec<String> {
    cx.redraw();
    let mut behind = cx.labels();
    open_settings(cx);
    cx.click("Search settings");
    cx.write(query);
    let found = cx.labels();
    // Escape clears the search, then closes.
    cx.press("escape");
    cx.press("escape");
    cx.redraw();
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
