//! When a followed thread's new replies count as read: only while the user
//! sees the thread, never for having opened it in Threads before.

use std::sync::Arc;

use matty_sync::ChangeSet;

use super::MainWindow;
use super::switch_tests::launch_with_engine;
use crate::live::tests::{change, written};

/// The thread "root" in `general`, with `unread` replies the user has not
/// read, as sync lists it.
fn threads(unread: i64) -> ChangeSet {
    let summary = |id: &str, unread| matty_model::threads::ThreadSummary {
        id: id.into(),
        channel_id: "general".into(),
        reply_count: 4,
        last_reply_at: 10,
        last_viewed_at: 5,
        unread_replies: unread,
        unread_mentions: 0,
        participants: vec!["ada".into()],
    };
    let root = |id: &str| written(id, "general", "ada", "Plan?");
    ChangeSet::ThreadList {
        team_id: "t1".into(),
        threads: Arc::from(vec![summary("root", unread), summary("other", 0)]),
        roots: Arc::from(vec![root("root"), root("other")]),
        newest: Arc::from(vec![]),
        unlisted: Arc::from(vec![]),
        more: false,
        failed: false,
        answered: true,
    }
}

pub(super) type Window<'a> = (
    gpui_kit::Entity<MainWindow>,
    async_channel::Receiver<ChangeSet>,
    &'a mut gpui_kit::VisualTestContext,
);

/// A focused window with Threads open on the thread "root", all read.
pub(super) fn in_thread(cx: &mut gpui_kit::TestAppContext) -> Window<'_> {
    let (view, _, engine, cx) = launch_with_engine(cx);
    cx.update(|window, _| window.activate_window());
    view.update_in(cx, |this, window, cx| {
        this.open_channel("town".into(), window, cx);
        this.apply(&threads(0), window, cx);
        this.show_threads(cx);
    });
    cx.run_until_parked();
    view.update(cx, |this, cx| {
        this.threads
            .update(cx, |threads, cx| threads.pick_for_tests("root", cx));
    });
    cx.run_until_parked();
    (view, engine, cx)
}

/// A new list from sync, and once it settled: the count on the sidebar's
/// Threads entry and the unread threads in the view.
fn arrives(
    view: &gpui_kit::Entity<MainWindow>,
    change: &ChangeSet,
    cx: &mut gpui_kit::VisualTestContext,
) -> (usize, usize) {
    view.update_in(cx, |this, window, cx| this.apply(change, window, cx));
    cx.run_until_parked();
    counted(view, cx)
}

fn counted(
    view: &gpui_kit::Entity<MainWindow>,
    cx: &mut gpui_kit::VisualTestContext,
) -> (usize, usize) {
    view.update(cx, |this, cx| {
        (
            this.sidebar.read(cx).model().unread_threads,
            this.threads.read(cx).model().unread(),
        )
    })
}

#[gpui_kit::test]
fn a_reply_to_the_thread_last_open_in_threads_counts_once_it_is_left(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (view, _engine, cx) = in_thread(cx);
    view.update_in(cx, |this, window, cx| {
        this.open_channel("town".into(), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(arrives(&view, &threads(1), cx), (1, 1));
    assert_eq!(arrives(&view, &threads(2), cx), (1, 1));
    view.update(cx, |this, _| {
        assert_eq!(this.badge, Some(matty_notify::Badge::Unread));
    });
    // Back in Threads nothing is picked, and nothing read.
    view.update(cx, |this, cx| this.show_threads(cx));
    cx.run_until_parked();
    assert_eq!(counted(&view, cx), (1, 1));
}

#[gpui_kit::test]
fn a_reply_behind_drafts_counts(cx: &mut gpui_kit::TestAppContext) {
    let (view, _engine, cx) = in_thread(cx);
    view.update(cx, |this, cx| this.show_drafts(cx));
    cx.run_until_parked();
    assert_eq!(arrives(&view, &threads(1), cx), (1, 1));
}

#[gpui_kit::test]
fn a_reply_to_the_thread_on_screen_is_read_at_once(cx: &mut gpui_kit::TestAppContext) {
    let (view, _engine, cx) = in_thread(cx);
    assert_eq!(arrives(&view, &threads(1), cx), (0, 0));
}

/// As in a channel: read when the user comes back to the window.
#[gpui_kit::test]
fn a_reply_waits_for_the_window_to_have_focus(cx: &mut gpui_kit::TestAppContext) {
    let (view, _engine, cx) = in_thread(cx);
    cx.deactivate_window();
    assert_eq!(arrives(&view, &threads(1), cx), (1, 1));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(counted(&view, cx), (0, 0));
}

/// "Mark as unread" from inside holds while the thread stays open (#1869).
#[gpui_kit::test]
fn a_thread_marked_unread_from_inside_stays_unread(cx: &mut gpui_kit::TestAppContext) {
    let (view, _engine, cx) = in_thread(cx);
    view.update(cx, |this, cx| {
        let detail = this.threads.read(cx).detail().clone();
        detail.update(cx, |_, cx| {
            cx.emit(crate::right_pane::RightPaneEvent::Post(
                crate::surface::PostEvent::MarkUnread("root".into()),
            ));
        });
    });
    cx.run_until_parked();
    assert_eq!(arrives(&view, &threads(1), cx), (1, 1));
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(counted(&view, cx), (1, 1));
}

/// The thread "root" with its replies, as sync publishes an open one.
fn thread(replies: &[(&str, &str, i64)]) -> ChangeSet {
    let post = |id: &str, user: &str, at: i64, root: &str| matty_api::models::Post {
        id: id.into(),
        channel_id: "general".into(),
        user_id: user.into(),
        message: id.into(),
        create_at: at,
        root_id: root.into(),
        ..Default::default()
    };
    let mut posts = vec![post("root", "ada", 1, "")];
    posts.extend(
        replies
            .iter()
            .map(|(id, user, at)| post(id, user, *at, "root")),
    );
    change::thread("root", posts)
}

/// A focused window on `general`, with the thread in the right pane.
fn beside_channel(cx: &mut gpui_kit::TestAppContext, unread: i64) -> Window<'_> {
    let (view, _, engine, cx) = launch_with_engine(cx);
    cx.update(|window, _| window.activate_window());
    view.update_in(cx, |this, window, cx| {
        this.open_channel("general".into(), window, cx);
        this.apply(&threads(unread), window, cx);
        this.open_thread("root".into(), cx);
        this.apply(&thread(&[("r1", "ada", 4), ("r2", "ada", 10)]), window, cx);
    });
    cx.run_until_parked();
    (view, engine, cx)
}

/// Opening a thread reads it, as Mattermost does, and a reply to it while
/// it shows never counts.
#[gpui_kit::test]
fn a_thread_beside_the_channel_is_read_when_it_opens(cx: &mut gpui_kit::TestAppContext) {
    let (view, _engine, cx) = beside_channel(cx, 2);
    assert_eq!(counted(&view, cx), (0, 0));
    assert_eq!(arrives(&view, &threads(1), cx), (0, 0));
}

#[gpui_kit::test]
fn a_reply_beside_the_channel_counts_while_nobody_sees_it(cx: &mut gpui_kit::TestAppContext) {
    let (view, _engine, cx) = beside_channel(cx, 0);
    cx.deactivate_window();
    assert_eq!(arrives(&view, &threads(1), cx), (1, 1));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(counted(&view, cx), (0, 0));
    // Drafts hides the pane.
    view.update(cx, |this, cx| this.show_drafts(cx));
    cx.run_until_parked();
    assert_eq!(arrives(&view, &threads(1), cx), (1, 1));
}

#[gpui_kit::test]
fn a_thread_marked_unread_beside_the_channel_stays_unread(cx: &mut gpui_kit::TestAppContext) {
    let (view, _engine, cx) = beside_channel(cx, 0);
    view.update(cx, |this, cx| {
        this.right_pane.update(cx, |_, cx| {
            cx.emit(crate::right_pane::RightPaneEvent::Post(
                crate::surface::PostEvent::MarkUnread("r2".into()),
            ));
        });
    });
    cx.run_until_parked();
    assert_eq!(arrives(&view, &threads(1), cx), (1, 1));
    // Opened again, it is read.
    view.update_in(cx, |this, _, cx| this.open_thread("root".into(), cx));
    cx.run_until_parked();
    assert_eq!(counted(&view, cx), (0, 0));
}

/// "Ask before sending where guests or other organizations can read"
/// covers replies as it does the channel's own composer (#1812).
#[gpui_kit::test]
fn a_reply_guests_would_read_asks_first(cx: &mut gpui_kit::TestAppContext) {
    use crate::surface::PostHost as _;
    let (view, _engine, cx) = in_thread(cx);
    let asks = |view: &gpui_kit::Entity<MainWindow>, cx: &mut gpui_kit::VisualTestContext| {
        cx.run_until_parked();
        view.read_with(cx, |this, cx| {
            let detail = this.threads.read(cx).detail().read(cx);
            assert!(detail.content().is_some(), "the thread shows");
            detail.guard_question(cx).is_some()
        })
    };
    let posts = vec![written("root", "general", "ada", "Plan?")];
    view.update_in(cx, |this, window, cx| {
        crate::settings::change(cx, |settings| settings.guard_outside = true);
        this.apply(&change::thread("root", posts), window, cx);
    });
    assert!(!asks(&view, cx));
    let stats = matty_api::models::ChannelStats {
        channel_id: "general".into(),
        member_count: 5,
        guest_count: 2,
        ..Default::default()
    };
    view.update_in(cx, |this, window, cx| {
        this.apply(&ChangeSet::Stats(Arc::new(stats)), window, cx)
    });
    assert!(asks(&view, cx));
}

/// A server command typed in Threads' reply box is answered there.
#[gpui_kit::test]
fn a_command_in_threads_clears_once_it_ran(cx: &mut gpui_kit::TestAppContext) {
    use crate::fields::TextEntity as _;
    let (view, _engine, cx) = in_thread(cx);
    let posts = vec![written("root", "general", "ada", "Plan?")];
    view.update_in(cx, |this, window, cx| {
        this.apply(&change::thread("root", posts), window, cx);
    });
    cx.run_until_parked();
    let detail = view.read_with(cx, |this, cx| this.threads.read(cx).detail().clone());
    detail.update(cx, |detail, cx| detail.focus_reply(cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_input("/me waves");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let typed = |cx: &mut gpui_kit::VisualTestContext| {
        detail.read_with(cx, |detail, cx| detail.composer.typed(cx))
    };
    assert_eq!(typed(cx), "/me waves", "kept until the server answers");
    let ran = ChangeSet::CommandRan {
        channel_id: "general".into(),
        root_id: "root".into(),
        command: "/me waves".into(),
        outcome: Ok(Default::default()),
    };
    view.update_in(cx, |this, window, cx| this.apply(&ran, window, cx));
    cx.run_until_parked();
    assert_eq!(typed(cx), "");
}
