//! Split view (#222) over the preview's fixtures: a saved split opens again
//! beside the main channel without counting as read, focus moves between
//! the panes and marks the focused one's channel read, the second pane's
//! composer sends into its own channel, sidebar clicks open in the focused
//! pane, the panes swap, and closing the focused pane ends the split and
//! forgets it. What the second pane asks for lands in it: a notification
//! about its channel focuses it, a direct message it opens opens there,
//! leaving or archiving its channel closes it, and its toasts join the
//! main window's.

use crate::common::{self, Drive};
use gpui_kit::test::ElementSnapshot;
use gpui_kit::{AnyView, Modifiers, MouseButton, VisualTestContext};
use matty_app::channel::ChannelEvent;
use matty_app::settings::{Settings, SettingsStore, SplitPlace};
use matty_app::surface::PostEvent;

#[gpui_kit::test]
fn two_channels_side_by_side_follow_focus(cx: &mut gpui_kit::TestAppContext) {
    // The preview's split, saved as a server's is, with an unread channel.
    let (mut cx, main) = split_window(cx, "town-square");
    let unread = |cx: &mut VisualTestContext, id: &str| {
        cx.update(|_, cx| matty_app::test_support::is_unread(&main, id, cx))
    };
    let split =
        |cx: &mut VisualTestContext| cx.update(|_, cx| matty_app::test_support::split(&main, cx));

    // The saved split is back, beside the main channel, which keeps focus:
    // the second channel shows but is not read.
    assert!(cx.has("Left pane, general, focused"));
    assert!(cx.has("Right pane, town-square"));
    assert!(
        unread(&mut cx, "town-square"),
        "an unfocused pane reads nothing"
    );

    // F6 moves focus to the second pane, which now counts as seen.
    cx.press("f6");
    assert!(cx.has("Right pane, town-square, focused"));
    assert!(cx.has("Left pane, general"));
    assert!(!unread(&mut cx, "town-square"), "the focused pane reads it");

    // Folding shows only the focused conversation. The pointer can still
    // reach either channel and the split comes back with its focus intact.
    let wide = cx.update(|window, _| window.viewport_size());
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(390.), gpui_kit::px(720.)));
    cx.run_until_parked();
    assert!(!cx.has("Resize split view"));
    cx.click("Focus other pane");
    assert!(!cx.update(|_, cx| matty_app::test_support::second_pane_focused(&main, cx)));
    cx.press("f6");
    cx.simulate_resize(wide);
    cx.run_until_parked();
    assert!(cx.has("Right pane, town-square, focused"));

    // Its composer has focus and sends into its own channel.
    cx.simulate_input("hello from the split");
    cx.press("enter");
    let (channel, bodies) = split(&mut cx).unwrap();
    assert_eq!(channel, "town-square");
    assert_eq!(
        bodies.last().map(String::as_str),
        Some("hello from the split")
    );

    // A sidebar click opens in the focused pane, and reads it there.
    assert!(unread(&mut cx, "help-desk"));
    cx.click("help-desk");
    assert_eq!(split(&mut cx).unwrap().0, "help-desk");
    assert!(cx.has("Left pane, general"));
    assert!(!unread(&mut cx, "help-desk"));
    assert!(unread(&mut cx, "lena"), "other channels stay unread");

    // The left header's Swap panes trades the channels; the click put
    // focus on the left, where it stays.
    cx.click("Channel actions");
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(gpuicn::audit::unnamed_controls(window).is_empty());
    });
    cx.click("Swap panes");
    assert_eq!(split(&mut cx).unwrap().0, "general");
    assert!(cx.has("Left pane, help-desk, focused"));
    assert!(cx.has("Right pane, general"));

    // Back on the right, closing the focused pane ends the split and
    // forgets it.
    cx.press("f6");
    assert!(cx.has("Right pane, general, focused"));
    cx.press("secondary-alt-w");
    assert!(split(&mut cx).is_none());
    assert!(!cx.labels().iter().any(|l| l.starts_with("Right pane")));
    let saved = cx.update(|_, cx| SettingsStore::global(cx).read(cx).get().splits.len());
    assert_eq!(saved, 0);
}

/// The preview's main window, with `second` saved as its split.
fn split_window(cx: &mut gpui_kit::TestAppContext, second: &str) -> (VisualTestContext, AnyView) {
    split_window_with(cx, second, |_| {})
}

/// [`split_window`], with `change` to the settings.
fn split_window_with(
    cx: &mut gpui_kit::TestAppContext,
    second: &str,
    change: impl FnOnce(&mut Settings),
) -> (VisualTestContext, AnyView) {
    common::init(cx, "1");
    let split = SplitPlace {
        server: String::new(),
        channel_id: second.into(),
        ratio: 0.5,
    };
    cx.update(|cx| {
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                settings.splits = vec![split];
                change(settings)
            })
        })
    });
    let (main, cx) = common::open_active(cx);
    (cx, main)
}

/// Every message box, left to right.
fn composers(cx: &mut VisualTestContext) -> Vec<ElementSnapshot> {
    let mut composers = cx.all("Message");
    composers.sort_by(|a, b| a.bounds().left().partial_cmp(&b.bounds().left()).unwrap());
    composers
}

fn second(cx: &mut VisualTestContext, main: &AnyView) -> Option<String> {
    cx.update(|_, cx| matty_app::test_support::split(main, cx))
        .map(|(channel, _)| channel)
}

fn first(cx: &mut VisualTestContext, main: &AnyView) -> Option<String> {
    cx.update(|_, cx| matty_app::test_support::main_channel(main, cx))
}

#[gpui_kit::test]
fn a_notification_about_the_second_channel_focuses_its_pane(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    assert!(cx.has("Left pane, general, focused"));
    let post = matty_app::preview::channel("town-square")
        .and_then(|channel| channel.posts.first().map(|post| post.id.to_string()))
        .unwrap();

    cx.update(|window, cx| {
        matty_app::test_support::click_notification(&main, "town-square", &post, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(first(&mut cx, &main).as_deref(), Some("general"));
    assert_eq!(second(&mut cx, &main).as_deref(), Some("town-square"));
    assert!(cx.update(|_, cx| matty_app::test_support::second_pane_focused(&main, cx)));
    assert!(cx.has("Right pane, town-square, focused"));

    // A notification about another channel still opens in the main pane.
    cx.update(|window, cx| {
        matty_app::test_support::click_notification(&main, "design", "", window, cx)
    });
    cx.run_until_parked();
    assert_eq!(first(&mut cx, &main).as_deref(), Some("design"));
    assert_eq!(second(&mut cx, &main).as_deref(), Some("town-square"));
}

#[gpui_kit::test]
fn a_direct_message_asked_for_in_the_second_pane_opens_there(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    cx.update(|_, cx| {
        matty_app::test_support::split_ask(
            &main,
            matty_app::popout::Ask::OpenDirect("u-lena".into()),
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(second(&mut cx, &main).as_deref(), Some("lena"));
    assert_eq!(first(&mut cx, &main).as_deref(), Some("general"));
    assert!(cx.has("Right pane, Lena Fischer, focused"));

    // So does a channel from the quick switcher.
    cx.press("secondary-k");
    cx.write("help-desk");
    cx.press("enter");
    assert_eq!(second(&mut cx, &main).as_deref(), Some("help-desk"));
    assert_eq!(first(&mut cx, &main).as_deref(), Some("general"));
}

#[gpui_kit::test]
fn leaving_or_archiving_the_second_channel_closes_its_pane(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    let saved = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| SettingsStore::global(cx).read(cx).get().splits.len())
    };
    cx.press("f6");

    // Leaving it closes the pane and forgets the split; the main pane
    // stays where it was.
    cx.update(|_, cx| matty_app::test_support::split_event(&main, ChannelEvent::Leave, cx));
    cx.run_until_parked();
    assert_eq!(second(&mut cx, &main), None);
    assert_eq!(saved(&mut cx), 0);
    assert_eq!(first(&mut cx, &main).as_deref(), Some("general"));
    assert!(!cx.labels().iter().any(|l| l.starts_with("Right pane")));
    assert!(!cx.has("town-square"), "the row goes from the sidebar");

    // Archiving it does too.
    cx.click("help-desk");
    cx.press("secondary-\\");
    assert_eq!(second(&mut cx, &main).as_deref(), Some("general"));
    cx.update(|_, cx| matty_app::test_support::split_event(&main, ChannelEvent::Archive, cx));
    cx.run_until_parked();
    assert_eq!(second(&mut cx, &main), None);
    assert_eq!(saved(&mut cx), 0);
    assert_eq!(first(&mut cx, &main).as_deref(), Some("help-desk"));
}

#[gpui_kit::test]
fn the_second_pane_toasts_in_the_main_window(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| matty_app::test_support::toasts_shown(&main, cx))
    };
    assert!(!shown(&mut cx));
    // Copying a link says so: a toast.
    let post = matty_app::preview::channel("town-square")
        .and_then(|channel| channel.posts.first().map(|post| post.id.to_string()))
        .unwrap();
    cx.update(|_, cx| {
        matty_app::test_support::split_event(
            &main,
            ChannelEvent::Post(PostEvent::CopyLink(post.into())),
            cx,
        )
    });
    cx.run_until_parked();
    assert!(shown(&mut cx), "one toast stack, the main window's");
}

/// Typing with focus resting on the second pane (after a click on it, not
/// in its composer) goes to that pane's composer, not the main one (#906).
#[gpui_kit::test]
fn typing_on_the_second_pane_goes_to_its_composer(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, _main) = split_window(cx, "town-square");
    // An empty stretch of the pane, just under its top edge.
    let pane = "Right pane, town-square";
    let pane = cx.place_of(pane, |label| label.starts_with(pane));
    let at = gpui_kit::point(pane.center().x, pane.origin.y + gpui_kit::px(4.));
    cx.mouse(at, MouseButton::Left);
    assert!(cx.has("Right pane, town-square, focused"));
    assert!(
        !cx.in_text_field(),
        "the click left focus resting on the pane"
    );

    cx.write("hi");
    let composers = composers(&mut cx);
    let written: Vec<_> = composers.iter().map(|composer| composer.value()).collect();
    assert_eq!(written.len(), 2, "{written:?}");
    assert_eq!(written[1], Some("hi"), "the second pane's composer");
    assert_eq!(written[0].unwrap_or_default(), "", "not the main one");
}

/// A draft is marked in the sidebar only while its pane is out of sight:
/// both panes count while side by side, and once the split folds, only
/// the focused one does. Unfolding hides the marks again.
#[gpui_kit::test]
fn a_draft_in_a_folded_away_pane_is_marked(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    let marked = |cx: &mut VisualTestContext, id: &str| {
        let (drafted, _) = cx.update(|_, cx| matty_app::test_support::sidebar_drafts(&main, cx));
        drafted.iter().any(|drafted| drafted == id)
    };
    let count = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| matty_app::test_support::sidebar_drafts(&main, cx).1)
    };
    let before = count(&mut cx);

    // A draft in each pane, side by side: neither is marked.
    cx.simulate_keystrokes("secondary-shift-l");
    cx.simulate_input("left draft");
    cx.press_and_settle("f6");
    assert!(cx.has("Right pane, town-square, focused"));
    cx.write_and_settle("right draft");
    assert!(!marked(&mut cx, "general") && !marked(&mut cx, "town-square"));
    assert_eq!(count(&mut cx), before);

    // Folded with the second pane focused, the first one's draft is out of
    // sight.
    let wide = cx.update(|window, _| window.viewport_size());
    let narrow = gpui_kit::size(gpui_kit::px(390.), gpui_kit::px(720.));
    cx.simulate_resize(narrow);
    cx.settle();
    assert!(marked(&mut cx, "general"), "the hidden first pane's draft");
    assert!(!marked(&mut cx, "town-square"));
    assert_eq!(count(&mut cx), before + 1);

    // Unfolded, both show again.
    cx.simulate_resize(wide);
    cx.settle();
    assert!(!marked(&mut cx, "general") && !marked(&mut cx, "town-square"));
    assert_eq!(count(&mut cx), before);

    // Folded with the first pane focused, the second one's is.
    cx.press_and_settle("f6");
    assert!(cx.has("Left pane, general, focused"));
    cx.simulate_resize(narrow);
    cx.settle();
    assert!(
        marked(&mut cx, "town-square"),
        "the hidden second pane's draft"
    );
    assert!(!marked(&mut cx, "general"));
    assert_eq!(count(&mut cx), before + 1);

    cx.simulate_resize(wide);
    cx.settle();
    assert!(!marked(&mut cx, "general") && !marked(&mut cx, "town-square"));
    assert_eq!(count(&mut cx), before);
}

/// A text selection stays in the pane it starts in: a drag from the main
/// channel that ends on the second pane's text selects nothing of it.
#[gpui_kit::test]
fn a_selection_stays_in_the_pane_it_starts_in(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, _main) = split_window(cx, "town-square");
    let composers = composers(&mut cx);
    let (left, right) = (
        composers[0].bounds(),
        composers[composers.len() - 1].bounds(),
    );
    assert!(left.right() < right.left(), "two panes side by side");
    let px = gpui_kit::px;
    // A pane's author names, top to bottom: each message's text runs on the
    // lines under its name, wherever the transcript puts the rows.
    let names_in = |pane: gpui_kit::Bounds<gpui_kit::Pixels>, cx: &mut VisualTestContext| {
        let mut names = cx.seen();
        names.retain(|element| {
            let (label, bounds) = (element.label().unwrap_or_default(), element.bounds());
            !label.is_empty()
                && !label.contains(',')
                && bounds.left() > pane.left()
                && bounds.right() < pane.right()
                && bounds.size.height > px(8.)
                && bounds.size.height < px(18.)
        });
        let mut names: Vec<_> = names.iter().map(|element| element.bounds()).collect();
        names.sort_by(|a, b| f32::from(a.origin.y).total_cmp(&f32::from(b.origin.y)));
        assert!(names.len() > 1, "several messages: {names:?}");
        (names[0], names[names.len() - 1])
    };
    // A line of a message's text, under its author's name.
    let text_under = |name: gpui_kit::Bounds<gpui_kit::Pixels>, x: f32| {
        gpui_kit::point(name.left() + px(x), name.bottom() + px(10.))
    };
    let drag = |from, to, cx: &mut VisualTestContext| {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        let over = gpui_kit::point(from.x + px(36.), from.y);
        cx.simulate_mouse_move(over, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(gpui_kit::base::TextSelection::selected_text)
    };
    let (first, last) = names_in(left, &mut cx);
    let (right_first, right_last) = names_in(right, &mut cx);
    // What the second pane's own text is, selected from inside it.
    let theirs = drag(
        text_under(right_first, 4.),
        text_under(right_last, 200.),
        &mut cx,
    );
    assert!(
        !theirs.trim().is_empty(),
        "the second pane's drag selected text"
    );
    let inside = drag(text_under(first, 4.), text_under(last, 200.), &mut cx);
    assert!(!inside.trim().is_empty(), "the drag selected text");
    // From the main pane to the second pane's last message.
    let across = drag(text_under(first, 4.), text_under(right_last, 200.), &mut cx);
    for line in theirs.lines().map(str::trim).filter(|line| line.len() > 8) {
        assert!(
            !across.contains(line),
            "the drag reached into the second pane: {line:?} in {across:?}"
        );
    }
}

/// Clicks the element labelled `label` furthest to the right.
fn click_right(cx: &mut VisualTestContext, label: &str) {
    let places = cx
        .all(label)
        .into_iter()
        .map(|element| element.bounds().center());
    let rightmost = places.max_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
    let at = rightmost.unwrap_or_else(|| cx.center(label));
    cx.click_at(at);
}

/// Mute channel in the second pane's title menu mutes that channel, and the
/// main pane's stays as it was.
#[gpui_kit::test]
fn muting_from_the_second_panes_menu_mutes_its_channel(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, _main) = split_window(cx, "town-square");
    click_right(&mut cx, "Channel menu");
    click_right(&mut cx, "Mute channel");
    click_right(&mut cx, "Until I unmute it");
    click_right(&mut cx, "Channel menu");
    assert!(cx.has("Unmute channel"), "{:?}", cx.labels());
    cx.press_and_settle("escape");
    cx.click("Channel menu");
    cx.settle();
    assert!(cx.has("Mute channel"), "{:?}", cx.labels());
}

/// The preview has no account to keep a draft for: Set draft aside in the
/// second pane gives the text back and says so, rather than losing it.
#[gpui_kit::test]
fn a_draft_the_second_pane_cannot_set_aside_comes_back(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    cx.press("f6");
    cx.write_and_settle("keep this");
    click_right(&mut cx, "Schedule message");
    click_right(&mut cx, "Set draft aside");
    let composers = cx.all("Message");
    let written: Vec<_> = composers.iter().map(|composer| composer.value()).collect();
    assert!(written.contains(&Some("keep this")), "{written:?}");
    assert!(cx.update(|_, cx| matty_app::test_support::toasts_shown(&main, cx)));
}

/// "Keep unread until I mark it read" holds in the second pane too.
#[gpui_kit::test]
fn a_channel_kept_unread_stays_so_in_the_second_pane(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window_with(cx, "town-square", |settings| {
        settings.set_keep_unread("town-square", true)
    });
    let mut unread = || {
        cx.press("f6");
        cx.update(|_, cx| matty_app::test_support::is_unread(&main, "town-square", cx))
    };
    assert!(unread(), "seeing it is not reading it");
}
