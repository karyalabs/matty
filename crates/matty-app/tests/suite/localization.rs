//! Every word on screen goes through `t!` (#225). The window opens in the
//! pseudo-locale, which marks each string it translates, and again in
//! English: a label that reads the same in both was never looked up.
//!
//! This covers what is drawn with an accessible name, a placeholder or a
//! role of its own. `localized_files_have_no_hard_coded_strings` (i18n.rs)
//! reads the source for the rest.

use std::collections::BTreeSet;

use crate::common::{self, Drive};
use gpui_kit::{Action, AppContext as _, TestAppContext, VisualTestContext, px, size};
use matty_app::{actions, test_support};

/// Adds what every open window draws to `words`.
fn read(cx: &mut VisualTestContext, words: &mut BTreeSet<String>) {
    cx.settle();
    for window in cx.update(|_, cx| cx.windows()) {
        let seen = cx.update_window(window, |_, window, cx| {
            use gpui_kit::test::TestQueryExt as _;
            window.draw(cx).clear(cx);
            window.elements()
        });
        for element in seen.unwrap() {
            words.extend(element.label().map(str::to_owned));
            words.extend(element.placeholder().map(str::to_owned));
        }
    }
}

/// The words of the main window and of what opens over it, in `locale`.
fn walk(cx: &mut TestAppContext, locale: &str) -> BTreeSet<String> {
    common::init(cx, "priority");
    cx.update(|cx| test_support::set_locale(locale, cx));
    let (_, mut cx) = common::open_active(cx);
    let cx = &mut cx;
    cx.simulate_resize(size(px(1500.), px(1000.)));
    let mut words = BTreeSet::new();
    read(cx, &mut words);
    let opens: Vec<Box<dyn Action>> = vec![
        Box::new(actions::QuickSwitcher),
        Box::new(actions::BrowseChannels),
        Box::new(actions::CreateChannel),
        Box::new(actions::DirectMessagesMenu),
        Box::new(actions::CommandPalette),
        Box::new(actions::Search),
        Box::new(actions::ChannelInfo),
        Box::new(actions::RecentMentions),
        Box::new(actions::SavedMessages),
        Box::new(actions::GoToThreads),
        Box::new(actions::GoToDrafts),
        Box::new(actions::OpenInSplitView),
    ];
    for open in opens {
        cx.update(|window, cx| window.dispatch_action(open, cx));
        read(cx, &mut words);
        cx.press("escape");
        cx.press("escape");
        cx.dispatch_action(actions::FocusComposer);
    }
    cx.dispatch_action(actions::OpenSettings);
    cx.settle();
    for page in test_support::settings_pages() {
        cx.click_item(&page);
        read(cx, &mut words);
    }
    words
}

/// The fixtures' own names and messages, which no locale changes.
const FIXTURES: &str = include_str!("../../src/preview.rs");

#[gpui_kit::test]
fn no_label_skips_translation(english: &mut TestAppContext, pseudo: &mut TestAppContext) {
    let english = walk(english, "en");
    let pseudo = walk(pseudo, "en-XA");
    assert!(english.contains("Send") && !pseudo.contains("Send"));
    assert!(english.len() > 250, "the walk opened little: {english:#?}");
    let skipped: Vec<_> = pseudo
        .intersection(&english)
        .filter(|label| label.chars().filter(|c| c.is_alphabetic()).count() > 1)
        .filter(|label| *label != "https://")
        .filter(|label| !FIXTURES.contains(&format!("{label:?}")))
        .collect();
    assert!(skipped.is_empty(), "never translated: {skipped:#?}");
}

/// From right to left (`ar-XB`), Matty's own rows start at the right, as
/// gpuicn's components do: the formatting bar and the window's own buttons.
#[gpui_kit::test]
fn right_to_left_starts_rows_at_the_right(cx: &mut TestAppContext) {
    common::init(cx, "1");
    cx.update(|cx| test_support::set_locale("ar-XB", cx));
    let (_, mut cx) = common::open_active(cx);
    cx.simulate_resize(size(px(1400.), px(800.)));
    cx.settle();
    let mut at = |english: &str| {
        let label = matty_app::i18n::pseudo(english);
        cx.bounds(&label)
    };
    let (bold, italic, send) = (at("Bold"), at("Italic"), at("Send"));
    assert!(send.right() < italic.left() && italic.right() < bold.left());
    let (toggle, back) = (at("Toggle sidebar"), at("Back"));
    assert!(back.right() < toggle.left(), "{back:?} before {toggle:?}");
}
