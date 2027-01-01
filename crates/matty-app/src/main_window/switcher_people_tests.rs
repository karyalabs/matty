//! Finding someone in the quick switcher the user has no conversation with
//! yet: typing asks the server, and picking them starts one.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::accesskit::Role;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{Entity, SharedString, TestAppContext, VisualTestContext};
use matty_api::models::User;
use matty_model::sidebar::SidebarChannel;
use matty_sync::{ChangeSet, Command, Request};

use super::MainWindow;
use super::switch_tests::launch_over;
use crate::live::tests::{change, channel, section};

/// A direct message `id` with `name`, whose user is `{id}-user`.
fn direct(id: &str, name: &str) -> SidebarChannel {
    SidebarChannel {
        display_name: name.into(),
        dm_user: Some(user(&format!("{id}-user"), name)),
        ..channel(id, "D", 0, 0)
    }
}

/// Someone whose username is `name` in lowercase, with dots.
fn user(id: &str, name: &str) -> User {
    User {
        id: id.into(),
        username: name.to_lowercase().replace(' ', "."),
        first_name: name.into(),
        ..User::default()
    }
}

/// A window on `town` with the direct messages `dms`.
fn launch<'a>(
    dms: &[(&str, &str)],
    cx: &'a mut TestAppContext,
) -> (Entity<MainWindow>, &'a mut VisualTestContext) {
    let rows = vec![channel("town", "O", 0, 0), channel("zeppelin", "O", 0, 0)];
    let first = [
        change::unreads(&["t1"]),
        change::sidebar("t1", [section("c1", rows), conversations(dms)]),
    ];
    let (view, _, _, cx) = launch_over(None, &first, cx);
    view.update_in(cx, |this, window, cx| {
        this.open_channel("town".into(), window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx)
}

fn conversations(dms: &[(&str, &str)]) -> matty_model::sidebar::SidebarSection {
    let rows = dms.iter().map(|(id, name)| direct(id, name)).collect();
    matty_model::sidebar::SidebarSection {
        kind: "direct_messages".into(),
        ..section("dms", rows)
    }
}

fn comes(view: &Entity<MainWindow>, change: &ChangeSet, cx: &mut VisualTestContext) {
    view.update_in(cx, |this, window, cx| this.apply(change, window, cx));
    cx.run_until_parked();
}

/// The server has `people` for `name`.
fn found(name: &str, people: &[(&str, &str)]) -> ChangeSet {
    found_users(
        name,
        people.iter().map(|(id, name)| user(id, name)).collect(),
    )
}

fn found_users(name: &str, users: Vec<User>) -> ChangeSet {
    ChangeSet::Suggested {
        channel_id: None,
        term: name.into(),
        members: users.len(),
        users: Arc::from(users),
    }
}

fn preference(category: &str, name: &str, value: &str) -> ChangeSet {
    ChangeSet::AccountPreferences(Arc::from(vec![matty_api::models::Preference {
        user_id: "me".into(),
        category: category.into(),
        name: name.into(),
        value: value.into(),
    }]))
}

fn sent(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<Command> {
    view.read_with(cx, |this, _| {
        this.live.as_ref().expect("signed in").sent.borrow().clone()
    })
}

/// The names asked of the server so far, with the team looked in.
fn asked(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<(String, Option<String>)> {
    let names = sent(view, cx).into_iter();
    names
        .filter_map(|command| match command {
            Command::Request(Request::SuggestPeople { term, team_id, .. }) => Some((term, team_id)),
            _ => None,
        })
        .collect()
}

fn names_asked(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<String> {
    asked(view, cx).into_iter().map(|(name, _)| name).collect()
}

/// The people whose direct message was asked for.
fn messaged(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<Vec<String>> {
    let commands = sent(view, cx).into_iter();
    commands
        .filter_map(|command| match command {
            Command::Request(Request::OpenDirect { user_ids }) => Some(user_ids),
            _ => None,
        })
        .collect()
}

fn types(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// The typing rests long enough for the server to be asked.
fn pause(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(210));
    cx.run_until_parked();
}

/// The rows' labels, as a screen reader hears them.
fn rows(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let rows = window.find_all_by_role(Role::ListBoxOption);
        rows.iter()
            .map(|row| row.label().unwrap_or_default().to_owned())
            .collect()
    })
}

fn highlighted(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |this, cx| {
        this.switcher.read(cx).highlighted_for_tests(cx)
    })
}

fn selected(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<SharedString> {
    view.read_with(cx, |this, _| this.selected_channel.clone())
}

fn in_composer(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| format!("{:?}", window.context_stack()).contains("Composer"))
}

const ZED: &[(&str, &str)] = &[("u-zed", "Zed Last")];
const SEARCH: &str = "Search messages for “zed”";

/// The whole way: type a name, pause, Enter, and the caret is in the box of
/// a direct message that did not exist.
#[gpui_kit::test]
fn someone_new_is_found_and_messaged(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[("dm-ada", "Ada Lund")], cx);
    cx.simulate_keystrokes("secondary-k");
    pause(cx);
    assert_eq!(names_asked(&view, cx), [""; 0], "nothing typed");
    types("z", cx);
    types("e", cx);
    types("d", cx);
    assert_eq!(names_asked(&view, cx), [""; 0], "still typing");
    pause(cx);
    assert_eq!(asked(&view, cx), [("zed".to_owned(), None)]);

    comes(&view, &found("zed", ZED), cx);
    assert_eq!(rows(cx), ["Zed Last", SEARCH, "Create channel “zed”"]);
    assert_eq!(highlighted(&view, cx).as_deref(), Some("Zed Last"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(messaged(&view, cx), [["u-zed"]]);
    assert_eq!(selected(&view, cx).as_deref(), Some("town"), "not made yet");

    let rows = vec![channel("town", "O", 0, 0)];
    let dm = SidebarChannel {
        dm_user_id: Some("u-zed".into()),
        ..direct("dm-zed", "Zed Last")
    };
    let ready = ChangeSet::ChannelReady {
        channel_id: "dm-zed".into(),
        people: vec!["u-zed".into()],
    };
    comes(&view, &ready, cx);
    let dms = matty_model::sidebar::SidebarSection {
        channels: vec![dm],
        ..conversations(&[])
    };
    comes(
        &view,
        &change::sidebar("t1", [section("c1", rows), dms]),
        cx,
    );
    assert_eq!(selected(&view, cx).as_deref(), Some("dm-zed"));
    assert!(in_composer(cx));
}

/// The team's public channels, for the switcher to offer.
fn directory() -> ChangeSet {
    let public = |id: &str, name: &str, delete_at: i64| matty_api::models::Channel {
        id: id.into(),
        kind: "O".into(),
        name: name.to_lowercase().replace(' ', "-"),
        display_name: name.into(),
        delete_at,
        ..Default::default()
    };
    ChangeSet::Directory {
        team_id: "t1".into(),
        channels: Arc::from(vec![
            public("zeppelin", "zeppelin", 0),
            public("zephyr", "Zephyr Team", 0),
            public("old", "Zep Old", 1),
            public("random", "Random", 0),
        ]),
        members: Arc::default(),
    }
}

/// A public channel the user is not in: typing finds it, Enter joins it, and
/// the caret is in its box once it is there.
#[gpui_kit::test]
fn a_channel_not_joined_is_found_and_joined(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[], cx);
    let asked = |cx: &mut VisualTestContext| {
        let browses = |command: &Command| matches!(command, Command::Browse { .. });
        sent(&view, cx).into_iter().filter(browses).count()
    };
    cx.simulate_keystrokes("secondary-k");
    types("zep", cx);
    assert_eq!(asked(cx), 0, "still typing");
    pause(cx);
    assert_eq!(asked(cx), 1);
    let directory = directory();
    comes(&view, &directory, cx);
    comes(&view, &found("zep", &[]), cx);
    let listed = rows(cx);
    assert_eq!(listed[..2], ["zeppelin", "Zephyr Team"], "{listed:?}");
    assert!(!listed.contains(&"Zep Old".to_owned()));
    assert_eq!(highlighted(&view, cx).as_deref(), Some("zeppelin"));

    // The only match: nobody else is waited for, nor a channel of that name
    // offered to make.
    types("hyr team", cx);
    assert_eq!(rows(cx)[0], "Zephyr Team");
    assert!(!rows(cx).iter().any(|row| row.starts_with("Create")));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let joined = sent(&view, cx).into_iter().any(|command| {
        matches!(command, Command::Request(Request::JoinChannel { channel_id }) if channel_id == "zephyr")
    });
    assert!(joined);
    let ready = ChangeSet::ChannelReady {
        channel_id: "zephyr".into(),
        people: Vec::new(),
    };
    comes(&view, &ready, cx);
    let rows = vec![channel("town", "O", 0, 0), channel("zephyr", "O", 0, 0)];
    comes(&view, &change::sidebar("t1", [section("c1", rows)]), cx);
    assert_eq!(selected(&view, cx).as_deref(), Some("zephyr"));
    assert!(in_composer(cx));
    assert_eq!(asked(cx), 1, "once a team");
}

/// A channel just opened is no longer listed as unread, though the server's
/// word of it changes nothing in the sidebar, which had cleared it already.
#[gpui_kit::test]
fn a_channel_just_read_is_not_listed_as_unread(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[], cx);
    let sidebar = |unread, mentions| {
        let rows = vec![
            channel("town", "O", 0, 0),
            channel("zeppelin", "O", unread, mentions),
        ];
        change::sidebar("t1", [section("c1", rows)])
    };
    comes(&view, &sidebar(2, 1), cx);
    let listed = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("secondary-k");
        cx.run_until_parked();
        let listed = rows(cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        listed
    };
    assert_eq!(listed(cx)[0], "zeppelin");

    view.update_in(cx, |this, window, cx| {
        this.open_channel("zeppelin".into(), window, cx)
    });
    comes(&view, &sidebar(0, 0), cx);
    // First the one opened before, as Enter goes back to it.
    assert_eq!(listed(cx), ["town", "zeppelin"]);
}

/// The people can be answered before the channels: the list waits for both
/// before its first row is the search.
#[gpui_kit::test]
fn a_channel_that_comes_after_the_people_is_first(cx: &mut TestAppContext) {
    for typed in ["zephyr", "~zephyr"] {
        let (view, cx) = launch(&[], cx);
        cx.simulate_keystrokes("secondary-k");
        types(typed, cx);
        pause(cx);
        comes(&view, &found("zephyr", &[]), cx);
        let looking = rows(cx);
        assert!(looking.len() == 1 && looking[0].starts_with("Looking for"));
        comes(&view, &directory(), cx);
        assert_eq!(rows(cx)[0], "Zephyr Team");
        assert_eq!(highlighted(&view, cx).as_deref(), Some("Zephyr Team"));
        cx.update(|_, cx| cx.set_global(crate::channel::OtherChannels::default()));
    }
}

/// Channels that don't come are not waited for longer than a moment, nor
/// again while the user types on.
#[gpui_kit::test]
fn the_channels_are_waited_for_a_moment(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[], cx);
    cx.simulate_keystrokes("secondary-k");
    types("~zephyr", cx);
    assert_eq!(rows(cx), ["Looking for channels…"]);
    cx.executor().advance_clock(Duration::from_millis(1010));
    cx.run_until_parked();
    assert_ne!(rows(cx)[0], "Looking for channels…");
    types("x", cx);
    assert!(highlighted(&view, cx).is_some());
}

/// Someone the user talks to is listed once, by their conversation and
/// before anyone new, whichever name found them.
#[gpui_kit::test]
fn conversations_come_first_and_once(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[("dm-known", "Zedd Known"), ("dm-pia", "Pia Novak")], cx);
    cx.simulate_keystrokes("secondary-k");
    types("zed", cx);
    pause(cx);
    view.update(cx, |this, cx| {
        let live = this.live.as_mut().expect("signed in");
        live.set_names(matty_api::models::NameFormat::FullName);
        cx.notify();
    });
    let nick = |id: &str, name: &str| User {
        nickname: "Zeddy".into(),
        ..user(id, name)
    };
    let users = vec![
        user("u-zed", "Zed Last"),
        nick("u-tom", "Tom Weber"),
        nick("dm-pia-user", "Pia Novak"),
        user("dm-known-user", "Zedd Known"),
        user("me", "Zed Me"),
        User {
            delete_at: 5,
            ..user("u-gone", "Zed Gone")
        },
    ];
    comes(&view, &found_users("zed", users), cx);
    assert_eq!(
        rows(cx)[..5],
        ["Zedd Known", "Pia Novak", "Zed Last", "Tom Weber", SEARCH]
    );
    let described = cx.update(|window, _| {
        let tom = window.find_by_label("Tom Weber");
        tom.description().map(str::to_owned)
    });
    assert_eq!(
        described.as_deref(),
        Some("Nickname: Zeddy · @tom.weber"),
        "why he is there"
    );
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(selected(&view, cx).as_deref(), Some("dm-pia"));
    assert!(messaged(&view, cx).is_empty(), "it was there");
}

/// Rows that only have the letters typed give way to people who have the
/// name, a conversation among them too.
#[gpui_kit::test]
fn scattered_letters_give_way_to_a_name(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[("dm-zara", "Zara Edd"), ("dm-zoe", "Zoe Lind")], cx);
    cx.simulate_keystrokes("secondary-k");
    types("zed", cx);
    assert_eq!(rows(cx), ["Looking for people…"]);
    pause(cx);
    comes(&view, &directory(), cx);
    let people = [("dm-zara-user", "Zara Edd"), ZED[0]];
    comes(&view, &found("zed", &people), cx);
    assert_eq!(rows(cx)[..3], ["Zara Edd", "Zed Last", SEARCH]);
    cx.simulate_keystrokes("escape escape");
    cx.run_until_parked();
    // Nobody has it: they are what there is.
    cx.simulate_keystrokes("secondary-k");
    types("zed", cx);
    pause(cx);
    comes(&view, &found("zed", &[]), cx);
    assert_eq!(rows(cx)[..3], ["Zara Edd", "Zoe Lind", SEARCH]);
}

/// "@" looks for people as well, "~" for channels alone, and a message to
/// send for nobody.
#[gpui_kit::test]
fn only_what_can_be_a_name_is_asked_for(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[("dm-ada", "Ada Lund")], cx);
    for (typed, names) in [
        ("~zed", &[][..]),
        ("ada: hi", &[]),
        ("https://example.com/zed", &[]),
        ("@zed", &["zed"]),
    ] {
        cx.simulate_keystrokes("secondary-k");
        types(typed, cx);
        pause(cx);
        assert_eq!(names_asked(&view, cx), names, "{typed}");
        cx.simulate_keystrokes("escape escape");
        cx.run_until_parked();
    }
    // Picking where a message goes offers conversations only.
    view.update_in(cx, |this, window, cx| {
        this.switcher.update(cx, |switcher, cx| {
            let pick = crate::switcher::Pick::MoveDraft("town".into());
            switcher.open_to(pick, window, cx);
        });
    });
    types("ze", cx);
    pause(cx);
    assert_eq!(names_asked(&view, cx), ["zed"]);
}

/// One question at a time; an answer for a name no longer typed is dropped.
#[gpui_kit::test]
fn a_late_answer_is_dropped(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[], cx);
    cx.simulate_keystrokes("secondary-k");
    types("gi", cx);
    pause(cx);
    types("ta", cx);
    pause(cx);
    assert_eq!(names_asked(&view, cx), ["gi"], "the first is still out");
    comes(&view, &found("gi", &[("u-gil", "Gil Osei")]), cx);
    assert_eq!(names_asked(&view, cx), ["gi", "gita"]);
    assert_eq!(rows(cx), ["Looking for people…"]);
    comes(&view, &found("gita", &[("u-gita", "Gita Holm")]), cx);
    assert_eq!(rows(cx)[0], "Gita Holm");
    // More of the name keeps who has it, before the server says so.
    types(" h", cx);
    assert_eq!(rows(cx)[0], "Gita Holm");
    types("u", cx);
    assert!(!rows(cx).contains(&"Gita Holm".to_owned()));
}

/// The highlighted row stays, whether the reader went there or not, and
/// Enter picks it.
#[gpui_kit::test]
fn an_answer_does_not_move_the_highlight(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[("dm-known", "Zedd Known")], cx);
    let first = "Zedd Known";
    for (down, stays, at) in [(0, first, 0), (1, SEARCH, 1)] {
        cx.simulate_keystrokes("secondary-k");
        types("zed", cx);
        for _ in 0..down {
            cx.simulate_keystrokes("down");
        }
        pause(cx);
        assert_eq!(highlighted(&view, cx).as_deref(), Some(stays));
        comes(&view, &found("zed", ZED), cx);
        assert_eq!(highlighted(&view, cx).as_deref(), Some(stays));
        assert_eq!(rows(cx)[at], stays, "nothing came in above it");
        assert!(rows(cx).contains(&"Zed Last".to_owned()));
        cx.simulate_keystrokes("escape escape");
        cx.run_until_parked();
    }
    // Nor does a change of the sidebar.
    cx.simulate_keystrokes("secondary-k down");
    let on = highlighted(&view, cx);
    assert_ne!(on, None);
    let rows = vec![channel("town", "O", 0, 0), channel("zeppelin", "O", 0, 0)];
    let dms = conversations(&[("dm-known", "Zedd Known"), ("dm-new", "Uma Voss")]);
    comes(
        &view,
        &change::sidebar("t1", [section("c1", rows), dms]),
        cx,
    );
    assert_eq!(highlighted(&view, cx), on);
}

/// With nothing local to pick, the list waits for the answer, but not for
/// long, and Enter goes on to the message search meanwhile.
#[gpui_kit::test]
fn nothing_found_is_said_after_the_answer(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[], cx);
    cx.simulate_keystrokes("secondary-k");
    types("zed", cx);
    assert_eq!(rows(cx), ["Looking for people…"]);
    pause(cx);
    comes(&view, &directory(), cx);
    comes(&view, &found("zed", &[]), cx);
    assert_eq!(rows(cx)[0], SEARCH);
    // Nobody called "zed" is called "zedx" either.
    types("x", cx);
    assert_eq!(rows(cx)[0], "Search messages for “zedx”");
    cx.simulate_keystrokes("escape escape");
    cx.run_until_parked();

    cx.simulate_keystrokes("secondary-k");
    types("zed", cx);
    pause(cx);
    assert_eq!(rows(cx), ["Looking for people…"]);
    cx.executor().advance_clock(Duration::from_millis(1010));
    cx.run_until_parked();
    assert_eq!(rows(cx)[0], SEARCH, "the server takes long");
    comes(&view, &found("zed", ZED), cx);
    assert_eq!(rows(cx)[..2], [SEARCH, "Zed Last"]);
    assert_eq!(highlighted(&view, cx).as_deref(), Some(SEARCH));
    cx.simulate_keystrokes("escape escape");
    cx.run_until_parked();

    cx.simulate_keystrokes("secondary-k");
    types("zed", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let searched = view.read_with(cx, |this, cx| {
        matches!(
            this.right_pane.read(cx).content(),
            Some(crate::right_pane::RightPaneContent::Search(model)) if model.query == "zed"
        )
    });
    assert!(searched);
}

/// Offline nobody is asked for, and the list does not wait.
#[gpui_kit::test]
fn offline_nobody_is_asked_for(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[], cx);
    view.update(cx, |this, cx| {
        this.set_connection(super::ConnectionState::Offline, cx)
    });
    cx.simulate_keystrokes("secondary-k");
    types("zed", cx);
    pause(cx);
    assert_eq!(names_asked(&view, cx), [""; 0]);
    assert_eq!(rows(cx)[0], SEARCH);
}

/// A server that keeps direct messages within a team is asked for the
/// team's people, and someone whose messages the user hid is not offered.
#[gpui_kit::test]
fn who_cannot_be_written_to_is_left_out(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[], cx);
    cx.update(|_, cx| {
        let mut features = crate::priority::Features::read(cx);
        features.gates.dms_within_team = true;
        crate::priority::Features::set(features, cx);
    });
    let hidden = preference(crate::hidden_users::CATEGORY, "u-zoe", "true");
    comes(&view, &hidden, cx);
    cx.simulate_keystrokes("secondary-k");
    types("z", cx);
    pause(cx);
    assert_eq!(asked(&view, cx), [("z".to_owned(), Some("t1".to_owned()))]);
    comes(&view, &found("z", &[("u-zoe", "Zoe Voss"), ZED[0]]), cx);
    let rows = rows(cx);
    assert!(rows.contains(&"Zed Last".to_owned()), "{rows:?}");
    assert!(!rows.contains(&"Zoe Voss".to_owned()), "{rows:?}");
}

/// A conversation past the number the sidebar shows is found by typing,
/// without the server, and opens without asking for it again.
#[gpui_kit::test]
fn a_conversation_the_sidebar_has_no_room_for_is_found(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[("dm-pia", "Pia Novak"), ("dm-zed", "Zed Last")], cx);
    let limit = preference("sidebar_settings", "limit_visible_dms_gms", "1");
    comes(&view, &limit, cx);
    cx.simulate_keystrokes("secondary-k");
    assert!(!rows(cx).contains(&"Zed Last".to_owned()), "as the sidebar");
    types("zed", cx);
    assert_eq!(rows(cx)[0], "Zed Last");
    pause(cx);
    comes(&view, &found("zed", &[("dm-zed-user", "Zed Last")]), cx);
    let named = |rows: Vec<String>| rows.iter().filter(|row| *row == "Zed Last").count();
    assert_eq!(named(rows(cx)), 1);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(selected(&view, cx).as_deref(), Some("dm-zed"));
    assert!(messaged(&view, cx).is_empty());
    assert!(in_composer(cx));
}

/// The people found show whether they are online, as they change.
#[gpui_kit::test]
fn people_found_show_their_presence(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[], cx);
    cx.simulate_keystrokes("secondary-k");
    types("zed", cx);
    pause(cx);
    comes(&view, &found("zed", ZED), cx);
    let watched =
        |command: &Command| matches!(command, Command::WatchUsers { ids } if ids == &["u-zed"]);
    assert!(sent(&view, cx).iter().any(watched));
    let online = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, cx| this.switcher.read(cx).online_for_tests())
    };
    assert_eq!(online(cx), 0);
    let status = matty_api::models::Status {
        user_id: "u-zed".into(),
        status: "online".into(),
        ..Default::default()
    };
    comes(&view, &change::presence([status]), cx);
    assert_eq!(online(cx), 1);
}

/// The dialog's top is a third of the way down and stays there, however long
/// the list: while typing and when an answer adds rows. A low window gets it
/// higher, so that the longest list fits.
#[gpui_kit::test]
fn the_dialog_stays_where_it_is(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[("dm-known", "Zedd Known")], cx);
    // The first row's top, below the field and a heading, and the last's
    // bottom.
    let list = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let rows = window.find_all_by_role(Role::ListBoxOption);
            (
                rows[0].bounds().top(),
                rows[rows.len() - 1].bounds().bottom(),
            )
        })
    };
    let third = gpui_kit::px(300.);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1000.), third * 3.));
    cx.simulate_keystrokes("secondary-k");
    // It slides in as it opens.
    pause(cx);
    types("z", cx);
    let (top, _) = list(cx);
    assert!(top > third && top < third + gpui_kit::px(100.), "{top:?}");
    types("ed", cx);
    let (typed, short) = list(cx);
    assert_eq!(typed, top, "typing");
    pause(cx);
    let people = [ZED[0], ("u-zoe", "Zedina Voss"), ("u-zac", "Zedric Ito")];
    comes(&view, &found("zed", &people), cx);
    assert_eq!(rows(cx).len(), 5, "as many as fit");
    let (answered, long) = list(cx);
    assert_eq!(answered, top, "an answer");
    assert!(long > short, "it grew from {short:?} to {long:?}");

    let low = gpui_kit::px(480.);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1000.), low));
    let (top, bottom) = list(cx);
    assert!(top < low / 3., "{top:?}");
    assert!(bottom < low, "{bottom:?}");
}

/// The user stays on the team they are on, though another team's sidebar
/// has the new conversation first.
#[gpui_kit::test]
fn a_new_conversation_does_not_change_the_team(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[], cx);
    comes(&view, &change::unreads(&["t1", "t2"]), cx);
    cx.simulate_keystrokes("secondary-k");
    types("zed", cx);
    pause(cx);
    comes(&view, &found("zed", ZED), cx);
    cx.simulate_keystrokes("enter");
    let ready = ChangeSet::ChannelReady {
        channel_id: "dm-zed".into(),
        people: vec!["u-zed".into()],
    };
    comes(&view, &ready, cx);
    for team in ["t2", "t1"] {
        assert_eq!(selected(&view, cx).as_deref(), Some("town"));
        let rows = vec![channel(
            if team == "t1" { "town" } else { "lab" },
            "O",
            0,
            0,
        )];
        let dms = conversations(&[("dm-zed", "Zed Last")]);
        comes(
            &view,
            &change::sidebar(team, [section("c1", rows), dms]),
            cx,
        );
    }
    assert_eq!(selected(&view, cx).as_deref(), Some("dm-zed"));
    let team = view.read_with(cx, |this, _| {
        this.live
            .as_ref()
            .and_then(|live| live.team().map(str::to_owned))
    });
    assert_eq!(team.as_deref(), Some("t1"));
}

/// The channel that Enter would open is asked for while it is highlighted,
/// once the highlight rests, and nothing is when the switcher closes first.
#[gpui_kit::test]
fn the_highlighted_channel_is_asked_for_ahead(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[("dm-ada", "Ada Lund")], cx);
    let ahead = |cx: &mut VisualTestContext| -> Vec<String> {
        let commands = sent(&view, cx).into_iter();
        commands
            .filter_map(|command| match command {
                Command::Prefetch { channel_id } => Some(channel_id),
                _ => None,
            })
            .collect()
    };
    cx.simulate_keystrokes("secondary-k");
    types("zepp", cx);
    cx.simulate_keystrokes("escape");
    pause(cx);
    assert!(!ahead(cx).contains(&"zeppelin".to_owned()), "closed first");
    cx.simulate_keystrokes("secondary-k");
    types("zepp", cx);
    pause(cx);
    let asked = ahead(cx);
    assert_eq!(asked.iter().filter(|id| *id == "zeppelin").count(), 1);
    assert_eq!(
        selected(&view, cx),
        Some("town".into()),
        "nothing opens by itself"
    );
}

/// Ctrl+K, or Cmd+K, over selected text in the message box links it, as in
/// Mattermost. Nothing selected, it is the switcher's.
#[gpui_kit::test]
fn selected_text_is_linked_instead(cx: &mut TestAppContext) {
    let (view, cx) = launch(&[], cx);
    let draft = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|_, cx| {
            let channel = view.read(cx).channel.read(cx);
            channel.composer.read(cx).value(cx)
        })
    };
    view.update_in(cx, |this, window, cx| {
        this.channel
            .update(cx, |channel, cx| channel.focus_composer(window, cx))
    });
    cx.run_until_parked();
    cx.simulate_input("the plan");
    cx.simulate_keystrokes("secondary-a secondary-k");
    assert_eq!(draft(cx), "[the plan](url)");
    assert!(in_composer(cx), "the switcher stays closed");

    cx.simulate_keystrokes("end secondary-k");
    assert_eq!(draft(cx), "[the plan](url)");
    assert!(!in_composer(cx), "the switcher opens");
}
