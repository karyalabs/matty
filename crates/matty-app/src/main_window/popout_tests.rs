//! What split view's second pane and the pop-out windows leave to the main
//! window (`Ask::Channel`): it is done for their channel, never the main
//! pane's, and typed text is never lost.

use crate::window_host::WindowHost as _;

use gpui_kit::{
    AppContext as _, Entity, SharedString, TestAppContext, VisualTestContext, WindowHandle,
};
use matty_sync::{ChangeSet, Command, CommandError, Request};

use super::MainWindow;
use super::switch_tests::{launch_with_engine, posts};
use crate::channel::{ChannelEvent, ChannelView};
use crate::fields::TextEntity as _;
use crate::live::Live;
use crate::live::tests::{change, channel, section, user};
use crate::popout::{Host, PopOutView, Target};
use crate::right_pane::RightPaneEvent;
use crate::settings::{SavedAccount, Settings};
use crate::surface::PostEvent;
use crate::surface::PostHost as _;

const HERE: &str = "http://localhost";
const ELSEWHERE: &str = "http://elsewhere";

fn account(server: &str) -> SavedAccount {
    SavedAccount {
        server: server.into(),
        user_id: "me".into(),
        name: server.into(),
        ..Default::default()
    }
}

/// `town`, `general` and a direct message with Ada, who is not online.
fn sidebar() -> [ChangeSet; 2] {
    let ada = user("u-ada", "ada");
    let mut direct = channel("ada", "D", 0, 0);
    direct.dm_user_id = Some(ada.id.clone());
    direct.dm_user = Some(ada.clone());
    [
        change::users([ada]),
        change::sidebar(
            "t1",
            [section(
                "c1",
                vec![
                    channel("town", "O", 0, 0),
                    channel("general", "O", 0, 0),
                    direct,
                ],
            )],
        ),
    ]
}

/// The main window on `town`, signed in to one of two saved servers.
fn in_town(cx: &mut TestAppContext) -> (Entity<MainWindow>, &mut VisualTestContext) {
    let (view, _sender, _engine, cx) = launch_with_engine(cx);
    // The queues outlive the test's window.
    std::mem::forget((_sender, _engine));
    view.update_in(cx, |this, window, cx| {
        crate::settings::change(cx, |settings| {
            settings.account = Some(account(HERE));
            settings.servers = vec![account(HERE), account(ELSEWHERE)];
        });
        for change in sidebar() {
            this.apply(&change, window, cx);
        }
        this.show_channel("town".into(), window, cx);
        this.apply(&posts("town"), window, cx);
    });
    cx.run_until_parked();
    (view, cx)
}

/// Split view's second pane on `id`, over a change stream that stays quiet:
/// the engine's own thread would wake the test's executor.
fn split(
    main: &Entity<MainWindow>,
    id: &'static str,
    cx: &mut VisualTestContext,
) -> Entity<ChannelView> {
    let (keep, quiet) = async_channel::unbounded();
    std::mem::forget(keep);
    let view = main.update_in(cx, |this, window, cx| {
        let (live, _) = this.live.as_ref().unwrap().fork();
        let pane = cx.new(|cx| {
            PopOutView::new(
                Target::Channel(id.into()),
                HERE.into(),
                Some((live, quiet)),
                Host::Split,
                window,
                cx,
            )
        });
        cx.subscribe_in(&pane, window, MainWindow::split_pane_event)
            .detach();
        this.split.pane = Some(pane.clone());
        pane.read(cx).channel_view().unwrap().clone()
    });
    cx.run_until_parked();
    view
}

/// A pop-out of `id` on `server`, with focus.
fn pop_out(
    server: &str,
    id: &'static str,
    cx: &mut VisualTestContext,
) -> (WindowHandle<PopOutView>, Entity<ChannelView>) {
    let dir = tempfile::tempdir().unwrap();
    let (mut live, _changes) = Live::start(dir.path().join("db"), &account(server)).unwrap();
    std::mem::forget(dir);
    live.apply(&change::unreads(&["t1"]));
    for change in sidebar() {
        live.apply(&change);
    }
    let (_keep, quiet) = async_channel::unbounded();
    std::mem::forget(_keep);
    let server = server.to_owned();
    let window = cx.cx.add_window(|window, cx| {
        PopOutView::new(
            Target::Channel(id.into()),
            server,
            Some((live, quiet)),
            Host::Window,
            window,
            cx,
        )
    });
    let view = window
        .update(&mut cx.cx, |pop_out, window, _| {
            window.activate_window();
            pop_out.channel_view().unwrap().clone()
        })
        .unwrap();
    cx.run_until_parked();
    (window, view)
}

fn emit(view: &Entity<ChannelView>, event: ChannelEvent, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.emit(event));
    cx.run_until_parked();
}

fn settings(cx: &mut VisualTestContext) -> Settings {
    cx.update(|_, cx| crate::settings::get(cx).clone())
}

fn muted(view: &Entity<ChannelView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, _| view.model().unwrap().muted)
}

/// The channels whose mute the main window told its server about.
fn mutes(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| {
        let live = this.live.as_ref().unwrap();
        let sent = live.sent.borrow();
        sent.iter()
            .filter_map(|command| match command {
                matty_sync::Command::Request(Request::SetChannelNotifications {
                    channel_id,
                    ..
                }) => Some(channel_id.clone()),
                _ => None,
            })
            .collect()
    })
}

/// Text typed in `view`'s composer.
fn write(
    view: &Entity<ChannelView>,
    text: &'static str,
    window: gpui_kit::AnyWindowHandle,
    cx: &mut VisualTestContext,
) {
    let composer = view.read_with(cx, |view, _| view.composer_for_tests().clone());
    cx.cx
        .update_window(window, |_, window, cx| composer.set_text(text, window, cx))
        .unwrap();
}

fn written(view: &Entity<ChannelView>, cx: &mut VisualTestContext) -> String {
    let composer = view.read_with(cx, |view, _| view.composer_for_tests().clone());
    composer.read_with(cx, |composer, cx| composer.value(cx).to_string())
}

/// Holds, schedules on this computer, then sets aside, each from the
/// composer as its menu does, and checks where the text went.
fn keeps_text(
    view: &Entity<ChannelView>,
    server: &str,
    window: gpui_kit::AnyWindowHandle,
    cx: &mut VisualTestContext,
) {
    let act = |cx: &mut VisualTestContext,
               act: fn(
        &mut ChannelView,
        &mut gpui_kit::Window,
        &mut gpui_kit::Context<ChannelView>,
    )| {
        cx.cx
            .update_window(window, |_, window, cx| {
                view.update(cx, |view, cx| act(view, window, cx))
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(written(view, cx), "", "the composer is free");
    };
    write(view, "when you're back", window, cx);
    act(cx, |view, window, cx| view.hold_for_online(window, cx));
    write(view, "later", window, cx);
    act(cx, |view, window, cx| {
        view.schedule(4_000_000_000_000, window, cx)
    });
    write(view, "not now", window, cx);
    act(cx, |view, window, cx| view.set_draft_aside(window, cx));

    let key = account(server).data_key();
    let settings = settings(cx);
    let held: Vec<_> = settings
        .held_for_online
        .iter()
        .map(|held| {
            assert_eq!(held.account, key);
            assert_eq!(held.channel_id, "ada");
            (held.message.as_str(), held.user_id.as_str(), held.due_ms)
        })
        .collect();
    assert_eq!(
        held,
        [
            ("when you're back", "u-ada", None),
            ("later", "", Some(4_000_000_000_000)),
        ]
    );
    let aside = &settings.drafts_aside;
    assert_eq!(aside.len(), 1);
    assert_eq!(aside[0].account, key);
    assert_eq!(aside[0].channel_id, "ada");
    assert_eq!(aside[0].message, "not now");
}

#[gpui_kit::test]
fn a_mute_in_the_second_pane_is_its_channels(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    let first = main.read_with(cx, |this, _| this.channel.clone());
    emit(&second, ChannelEvent::SetMuted(true), cx);
    assert_eq!(mutes(&main, cx), ["general"]);
    assert!(muted(&second, cx));
    assert!(!muted(&first, cx));

    // The main pane's own still works, on its own channel.
    emit(&first, ChannelEvent::SetMuted(true), cx);
    assert_eq!(mutes(&main, cx), ["general", "town"]);
    emit(
        &second,
        ChannelEvent::MuteFor(crate::timed_mute::MuteFor::Unmuted),
        cx,
    );
    assert_eq!(mutes(&main, cx).last().map(String::as_str), Some("general"));
}

#[gpui_kit::test]
fn managing_members_in_the_second_pane_shows_its_channel(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    emit(&second, ChannelEvent::ManageMembers, cx);
    main.read_with(cx, |this, cx| {
        assert!(this.right_pane_open);
        let content = this.right_pane.read(cx).content();
        assert!(matches!(
            content,
            Some(crate::right_pane::RightPaneContent::ChannelInfo(model)) if model.id == "general"
        ));
    });
}

/// The info a second pane opened acts on that pane's channel, and stays on
/// it when the main pane's details change.
#[gpui_kit::test]
fn the_second_panes_info_acts_on_its_channel(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    let first = main.read_with(cx, |this, _| this.channel.clone());
    emit(&second, ChannelEvent::ManageMembers, cx);
    let info = main.read_with(cx, |this, _| this.right_pane.clone());
    info.update(cx, |_, cx| {
        cx.emit(RightPaneEvent::ToggleMute {
            channel: "general".into(),
            muted: true,
        })
    });
    cx.run_until_parked();
    assert!(muted(&second, cx));
    assert!(!muted(&first, cx));

    main.update(cx, |this, cx| this.refresh_channel_info(cx));
    info.read_with(cx, |pane, _| {
        assert!(matches!(
            pane.content(),
            Some(crate::right_pane::RightPaneContent::ChannelInfo(model)) if model.id == "general"
        ));
    });

    info.update(cx, |_, cx| {
        cx.emit(RightPaneEvent::OpenChannelNotifications("general".into()))
    });
    cx.run_until_parked();
    assert!(second.read_with(cx, |view, cx| view.any_dialog_open(cx)));
    assert!(!first.read_with(cx, |view, cx| view.any_dialog_open(cx)));
}

/// Channel info follows the channel, also to one whose posts are here.
#[gpui_kit::test]
fn channel_info_follows_the_channel(cx: &mut TestAppContext) {
    fn shown(this: &MainWindow, cx: &gpui_kit::App) -> SharedString {
        match this.right_pane.read(cx).content() {
            Some(crate::right_pane::RightPaneContent::ChannelInfo(model)) => model.id.clone(),
            _ => panic!("Channel info is not open"),
        }
    }
    let (main, cx) = in_town(cx);
    main.update_in(cx, |this, window, cx| {
        this.show_channel_info(cx);
        assert_eq!(shown(this, cx), "town");
        this.show_channel("general".into(), window, cx);
        this.apply(&posts("general"), window, cx);
        assert_eq!(shown(this, cx), "general");
        this.show_channel("town".into(), window, cx);
        assert_eq!(this.channel.read(cx).model().unwrap().id, "town");
        assert_eq!(shown(this, cx), "town");
    });
}

/// The main window sends held messages, so it watches for a person a
/// second pane holds one for.
#[gpui_kit::test]
fn the_main_window_watches_for_whom_a_second_pane_holds_text(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "ada", cx);
    emit(&second, ChannelEvent::HoldForOnline("hello".into()), cx);
    main.read_with(cx, |this, _| {
        let sent = this.live.as_ref().unwrap().sent.borrow();
        assert!(sent.iter().any(|command| matches!(
            command,
            Command::WatchUsers { ids } if ids.iter().any(|id| id == "u-ada")
        )));
    });
}

/// A saved reply picked in the second pane goes along to its thread.
#[gpui_kit::test]
fn a_saved_reply_in_the_second_pane_reaches_the_thread(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    emit(
        &second,
        ChannelEvent::ReplyWith {
            root: "p1".into(),
            text: "On it".into(),
        },
        cx,
    );
    main.read_with(cx, |this, cx| {
        assert!(this.right_pane_open);
        assert_eq!(
            this.right_pane.read(cx).reply_with_for_tests(),
            Some(&("p1".into(), "On it".to_owned()))
        );
    });
}

#[gpui_kit::test]
fn text_kept_in_the_second_pane_is_its_channels(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "ada", cx);
    let window = cx.update(|window, _| window.window_handle());
    keeps_text(&second, HERE, window, cx);
}

#[gpui_kit::test]
fn text_kept_in_a_pop_out_is_its_channels_and_servers(cx: &mut TestAppContext) {
    let (_main, cx) = in_town(cx);
    let (window, view) = pop_out(ELSEWHERE, "ada", cx);
    keeps_text(&view, ELSEWHERE, window.into(), cx);
    let active = cx.update(|_, cx| cx.active_window()).unwrap();
    assert_eq!(active.window_id(), window.window_id(), "focus stays here");
}

/// Quitting in the middle of a sentence keeps it, in the main window and in
/// a second pane: typing saves only after a pause.
#[gpui_kit::test]
fn quitting_saves_what_was_just_typed(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    let window = cx.update(|window, _| window.window_handle());
    let first = main.read_with(cx, |this, _| this.channel.clone());
    write(&first, "half a thought", window, cx);
    write(&second, "another half", window, cx);
    let drafts = |command: &Command| match command {
        Command::SaveDraft {
            channel_id,
            message,
            ..
        } => Some(format!("{channel_id}: {message}")),
        _ => None,
    };
    let (kept, pane) = main.update(cx, |this, cx| {
        drop(this.save_drafts_on_quit(cx));
        let sent = this.live.as_ref().unwrap().sent.borrow();
        let kept: Vec<_> = sent.iter().filter_map(drafts).collect();
        (kept, this.split.pane.clone().unwrap())
    });
    assert_eq!(kept, ["town: half a thought"]);
    let kept = pane.update(cx, |pane, cx| {
        drop(pane.save_draft_on_quit(cx));
        pane.sent_for_tests(drafts)
    });
    assert_eq!(kept, ["general: another half"]);
}

/// Held messages go from a pop-out of another server over its own sync,
/// and the one taken back leaves the list.
#[gpui_kit::test]
fn held_messages_answer_in_a_pop_out_of_another_server(cx: &mut TestAppContext) {
    let (_main, cx) = in_town(cx);
    let (window, view) = pop_out(ELSEWHERE, "ada", cx);
    for text in ["one", "two"] {
        emit(&view, ChannelEvent::HoldForOnline(text.into()), cx);
    }
    emit(&view, ChannelEvent::CancelHeld, cx);
    let held = settings(cx).held_for_online;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].message, "one");
    emit(&view, ChannelEvent::SendHeldNow, cx);
    assert!(settings(cx).held_for_online.is_empty());
    let sent = window
        .read_with(&cx.cx, |pop_out, _| {
            pop_out.sent_for_tests(|command| match command {
                Command::SendPost {
                    channel_id,
                    message,
                    ..
                } => Some(format!("{channel_id}: {message}")),
                _ => None,
            })
        })
        .unwrap();
    assert_eq!(sent, ["ada: one"]);
}

/// Text no account can keep, as its server was just removed, goes back in
/// the composer, and the window says so.
#[gpui_kit::test]
fn text_that_cannot_be_kept_stays_in_the_composer(cx: &mut TestAppContext) {
    let (_main, cx) = in_town(cx);
    let (window, view) = pop_out("http://removed", "ada", cx);
    write(&view, "do not lose me", window.into(), cx);
    window
        .update(&mut cx.cx, |_, window, cx| {
            view.update(cx, |view, cx| view.set_draft_aside(window, cx))
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(written(&view, cx), "do not lose me");
    assert!(settings(cx).drafts_aside.is_empty());
    assert!(toast(&window, "kept-text", cx));
}

fn toast(window: &WindowHandle<PopOutView>, id: &'static str, cx: &VisualTestContext) -> bool {
    window
        .read_with(&cx.cx, |pop_out, cx| pop_out.toasts().read(cx).contains(id))
        .unwrap()
}

/// A mute from a pop-out is done without taking the user out of it; what
/// opens in the main window brings that window forward.
#[gpui_kit::test]
fn only_going_somewhere_leaves_the_pop_out(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let (window, view) = pop_out(HERE, "general", cx);
    let active =
        |cx: &mut VisualTestContext| cx.update(|_, cx| cx.active_window().unwrap().window_id());
    emit(&view, ChannelEvent::SetMuted(true), cx);
    assert_eq!(mutes(&main, cx), ["general"]);
    assert!(muted(&view, cx));
    emit(
        &view,
        ChannelEvent::NotifyOnly("general".into(), "general".into()),
        cx,
    );
    assert!(toast(&window, "notify-only", cx), "said where the user is");
    assert!(!main.read_with(cx, |this, cx| this.toasts.read(cx).contains("notify-only")));
    assert_eq!(active(cx), window.window_id());

    emit(&view, ChannelEvent::ManageMembers, cx);
    let main_id = cx.update(|window, _| window.window_handle().window_id());
    assert_eq!(active(cx), main_id);
}

/// What the main window can't do for a server it doesn't show, the pop-out
/// says, and the shown server is left alone.
#[gpui_kit::test]
fn a_pop_out_of_another_server_says_what_it_cannot_do(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let (window, view) = pop_out(ELSEWHERE, "general", cx);
    emit(&view, ChannelEvent::WantChannels, cx);
    assert!(
        !toast(&window, "pop-out.other-server", cx),
        "nobody asked for it"
    );
    emit(&view, ChannelEvent::SetMuted(true), cx);
    assert!(toast(&window, "pop-out.other-server", cx));
    assert!(mutes(&main, cx).is_empty());
    assert!(!muted(&view, cx));
}

/// The composer offers Schedule by the shown server; on one that can't, the
/// message waits on this computer instead.
#[gpui_kit::test]
fn scheduling_on_a_server_that_cannot_waits_here(cx: &mut TestAppContext) {
    let (_main, cx) = in_town(cx);
    let (window, view) = pop_out(ELSEWHERE, "general", cx);
    window
        .update(&mut cx.cx, |pop_out, _, _| {
            pop_out.without_schedule_for_tests()
        })
        .unwrap();
    emit(
        &view,
        ChannelEvent::Schedule {
            text: "monday".into(),
            files: Vec::new(),
            at: 4_000_000_000_000,
            priority: None,
            weeks: 1,
        },
        cx,
    );
    let held = settings(cx).held_for_online;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].account, account(ELSEWHERE).data_key());
    assert_eq!(held[0].channel_id, "general");
    assert_eq!(held[0].due_ms, Some(4_000_000_000_000));
}

/// The server refused `action` on a message.
fn refusal(action: &'static str) -> ChangeSet {
    ChangeSet::Failed(CommandError::Server {
        action,
        target: "p1".into(),
        error: "You don't have permission to do that.".into(),
    })
}

/// Every window hears that the server refused something; the user reads it
/// once, in the window where they asked, and not at all for what Matty
/// does by itself.
#[gpui_kit::test]
fn a_refusal_is_said_once_where_the_user_acted(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    // A second pane and a pop-out over the main window's own sync, each with
    // the change stream sync would send it.
    let (to_pane, pane_changes) = async_channel::unbounded();
    let (to_pop_out, pop_out_changes) = async_channel::unbounded();
    let pane = main.update_in(cx, |this, window, cx| {
        let (live, _) = this.live.as_ref().unwrap().fork();
        let pane = cx.new(|cx| {
            PopOutView::new(
                Target::Channel("general".into()),
                HERE.into(),
                Some((live, pane_changes)),
                Host::Split,
                window,
                cx,
            )
        });
        this.split.pane = Some(pane.clone());
        pane
    });
    let (live, _) = main.read_with(cx, |this, _| this.live.as_ref().unwrap().fork());
    let popped = cx.cx.add_window(|window, cx| {
        PopOutView::new(
            Target::Channel("general".into()),
            HERE.into(),
            Some((live, pop_out_changes)),
            Host::Window,
            window,
            cx,
        )
    });
    cx.run_until_parked();
    let in_pop_out = popped
        .update(&mut cx.cx, |pop_out, _, _| {
            pop_out.channel_view().unwrap().clone()
        })
        .unwrap();
    let in_pane = pane.read_with(cx, |pane, _| pane.channel_view().unwrap().clone());
    let in_main = main.read_with(cx, |this, _| this.channel.clone());

    let said = |change: ChangeSet, text: &str, cx: &mut VisualTestContext| {
        to_pane.try_send(change.clone()).unwrap();
        to_pop_out.try_send(change.clone()).unwrap();
        main.update_in(cx, |this, window, cx| this.apply(&change, window, cx));
        cx.run_until_parked();
        let id = SharedString::from(format!("error.{text}"));
        let mut said = Vec::new();
        main.update(cx, |this, cx| {
            this.toasts.update(cx, |toasts, cx| {
                if toasts.contains(&id) {
                    said.push("main");
                    toasts.dismiss(&id, cx);
                }
            })
        });
        pane.update(cx, |pane, cx| {
            pane.toasts().clone().update(cx, |toasts, cx| {
                if toasts.contains(&id) {
                    said.push("second pane");
                    toasts.dismiss(&id, cx);
                }
            })
        });
        popped
            .update(&mut cx.cx, |pop_out, _, cx| {
                pop_out.toasts().clone().update(cx, |toasts, cx| {
                    if toasts.contains(&id) {
                        said.push("pop-out");
                        toasts.dismiss(&id, cx);
                    }
                })
            })
            .unwrap();
        said
    };
    for (view, place) in [
        (&in_pane, "second pane"),
        (&in_main, "main"),
        (&in_pop_out, "pop-out"),
    ] {
        for (action, what) in [
            ("edit", "Couldn't save your edit."),
            ("delete", "Couldn't delete the message."),
            ("pin message", "Couldn't pin the message."),
        ] {
            emit(view, ChannelEvent::Post(PostEvent::Retry("p1".into())), cx);
            let text = format!("{what} You don't have permission to do that.");
            assert_eq!(said(refusal(action), &text, cx), [place], "{action}");
        }
        let nothing: [&str; 0] = [];
        for quiet in ["view", "save draft", "save preferences"] {
            assert_eq!(said(refusal(quiet), "", cx), nothing, "{quiet}");
        }
    }

    // A pop-out that closed leaves the rest to the main window.
    popped
        .update(&mut cx.cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let text = "Couldn't save your edit. You don't have permission to do that.";
    main.update_in(cx, |this, window, cx| {
        this.apply(&refusal("edit"), window, cx);
        assert!(this.toasts.read(cx).contains(&format!("error.{text}")));
    });
}

/// A link opens in the browser wherever it is clicked: split view's second
/// pane, a pop-out, or pasted into the quick switcher.
#[gpui_kit::test]
fn a_link_opens_from_every_window(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let click = |url: &str| ChannelEvent::Post(PostEvent::OpenLink(url.to_owned().into()));

    let second = split(&main, "general", cx);
    emit(&second, click("https://example.com/split"), cx);
    assert_eq!(
        cx.cx.opened_url().as_deref(),
        Some("https://example.com/split")
    );

    let (_window, popped) = pop_out(HERE, "general", cx);
    emit(&popped, click("https://example.com/popped"), cx);
    assert_eq!(
        cx.cx.opened_url().as_deref(),
        Some("https://example.com/popped")
    );

    let switcher = main.read_with(cx, |this, _| this.switcher.clone());
    switcher.update(cx, |_, cx| {
        cx.emit(crate::switcher::SwitcherEvent::OpenLink(
            "https://example.com/pasted".into(),
        ))
    });
    cx.run_until_parked();
    assert_eq!(
        cx.cx.opened_url().as_deref(),
        Some("https://example.com/pasted")
    );
}

/// A link to a file, a network share or another app's address could run
/// something, so it asks before the system opens it.
#[gpui_kit::test]
fn a_link_to_another_app_asks_first(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let (_window, popped) = pop_out(HERE, "general", cx);
    let click = |url: &str| ChannelEvent::Post(PostEvent::OpenLink(url.to_owned().into()));
    for url in [
        "file:///etc/hosts",
        "smb://example.com/share/run.exe",
        "ms-msdt:/id",
        "FILE:///etc/hosts",
    ] {
        emit(&popped, click(url), cx);
        assert_eq!(cx.cx.opened_url(), None, "{url}");
        main.read_with(cx, |this, cx| {
            assert!(this.toasts.read(cx).contains("open-in-app"), "{url}")
        });
    }
    for url in [
        "mailto:ada@example.com",
        "tel:+15550100",
        "HTTPS://example.com",
    ] {
        emit(&popped, click(url), cx);
        assert_eq!(cx.cx.opened_url().as_deref(), Some(url));
    }
}

/// A `mattermost://` link to a page is one Matty opens itself, on whichever
/// server it names, so there is no other app to ask about. Any other link
/// of that scheme still asks.
#[gpui_kit::test]
fn a_link_to_a_page_in_matty_does_not_ask(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let (_window, popped) = pop_out(HERE, "general", cx);
    let click = |url: &str| ChannelEvent::Post(PostEvent::OpenLink(url.to_owned().into()));
    let asks = |this: &MainWindow, cx: &gpui_kit::App| this.toasts.read(cx).contains("open-in-app");

    emit(&popped, click("mattermost://localhost/matty/pl/p9"), cx);
    main.read_with(cx, |this, cx| {
        assert!(!asks(this, cx));
        let asked = this.link_asked.as_ref().map(|(query, _)| query.clone());
        let post_id = "p9".into();
        assert_eq!(asked, Some(matty_sync::LinkQuery::Post { post_id }));
    });
    emit(&popped, click("mattermost://new.example/matty/pl/p9"), cx);
    main.read_with(cx, |this, cx| {
        assert!(!asks(this, cx));
        assert!(this.login.is_some(), "the server is offered");
    });
    emit(&popped, click("mattermost://localhost"), cx);
    main.read_with(cx, |this, cx| assert!(asks(this, cx)));
}
