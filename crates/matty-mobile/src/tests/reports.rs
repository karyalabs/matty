//! What the app shows after the engine reports something the demo workspace,
//! without a server, never has.

use std::sync::Arc;
use std::time::Duration;

use matty_api::models::{Channel, ChannelStats, Draft, Post};
use matty_store::sidebar::{SidebarChannel, SidebarSection, TeamWithUnreads, Unreads};
use matty_sync::{ChangeSet, Connection, Listing};

use super::{App, plain};
use crate::api::actions;
use crate::api::rows::{ActivityKind, ActivityRow, ChannelRow, CoreEvent, PostRow};
use crate::session::session;

/// The demo once it has nothing more to say, and one of its channels.
fn settled() -> (App, String) {
    let app = App::open();
    let channel = app.channels().remove(0).id;
    quiet(&app);
    (app, channel)
}

/// What the app was told until nothing more came.
fn quiet(app: &App) -> Vec<CoreEvent> {
    std::iter::from_fn(|| app.events.recv_timeout(Duration::from_millis(300)).ok()).collect()
}

fn channel(id: &str, kind: &str, last_post_at: i64, active_at: i64) -> SidebarChannel {
    SidebarChannel {
        id: id.to_lowercase(),
        kind: kind.into(),
        name: id.to_lowercase(),
        display_name: id.into(),
        dm_user_id: None,
        dm_user: None,
        unreads: Unreads::default(),
        muted: false,
        last_post_at,
        active_at,
        last_viewed_at: 0,
        shared: false,
        purpose: String::new(),
    }
}

fn section(kind: &str, sorting: &str, channels: Vec<SidebarChannel>) -> SidebarSection {
    SidebarSection {
        id: format!("{kind}-{sorting}"),
        kind: kind.into(),
        display_name: kind.into(),
        sorting: sorting.into(),
        collapsed: false,
        muted: false,
        channels,
    }
}

/// The names in each section, and the direct messages.
fn home(events: Vec<CoreEvent>) -> (Vec<String>, Vec<ChannelRow>) {
    let names = |rows: &[ChannelRow]| {
        let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
        names.join(" ")
    };
    let home = events.into_iter().find_map(|event| match event {
        CoreEvent::Home {
            sections, messages, ..
        } => Some((
            sections.iter().map(|s| names(&s.channels)).collect(),
            messages,
        )),
        _ => None,
    });
    home.expect("a home screen")
}

#[test]
fn mentions_from_while_the_phone_was_away_are_looked_for() {
    let (app, _) = settled();
    session().apply(ChangeSet::Connection(Connection::Resynced));
    let asked = quiet(&app);
    assert!(
        asked
            .iter()
            .any(|event| matches!(event, CoreEvent::Activity { .. }))
    );
}

#[test]
fn sections_and_direct_messages_are_in_the_desktops_order() {
    let _app = settled();
    let team_id = session().team();
    let shared = |id: &str, active_at| channel(id, "O", 0, active_at);
    let three = || vec![shared("Zoo", 2), shared("Ant", 1), shared("bee", 3)];
    let (sections, messages) = home(session().apply(ChangeSet::Sidebar {
        team_id,
        sections: Arc::new([
            section("channels", "", three()),
            section("custom", "alpha", three()),
            section("custom", "recent", three()),
            section("custom", "manual", three()),
            section(
                "direct_messages",
                "",
                vec![
                    // Its newest message is a reply in a thread.
                    channel("replied", "D", 9, 1),
                    channel("written", "D", 5, 5),
                    channel("started", "D", 0, 7),
                ],
            ),
        ]),
    }));
    assert_eq!(
        sections,
        ["Ant bee Zoo", "Ant bee Zoo", "bee Zoo Ant", "Zoo Ant bee"]
    );
    let messages: Vec<_> = messages
        .iter()
        .map(|row| (row.name.as_str(), row.last_post_at))
        .collect();
    // With the time of the message that shows.
    assert_eq!(messages, [("started", 0), ("written", 5), ("replied", 1)]);
}

#[test]
fn a_team_the_user_left_takes_its_channels_along() {
    let _app = settled();
    let team_id = session().team();
    let drafts = |events: Vec<CoreEvent>| {
        let drafts = events.into_iter().find_map(|event| match event {
            CoreEvent::Drafts { rows } => Some(rows.len()),
            _ => None,
        });
        drafts.unwrap()
    };
    session().apply(ChangeSet::Sidebar {
        team_id: "left".into(),
        sections: Arc::new([section("channels", "", vec![channel("c9", "O", 0, 0)])]),
    });
    let draft = Draft {
        message: "Hello".into(),
        ..Draft::default()
    };
    let before = drafts(session().apply(ChangeSet::Draft {
        channel_id: "c9".into(),
        root_id: String::new(),
        draft: Some(Arc::new(draft)),
        saved_here: true,
    }));
    let after = drafts(session().apply(ChangeSet::Unreads {
        teams: Arc::new([TeamWithUnreads {
            id: team_id,
            name: String::new(),
            display_name: String::new(),
            has_unreads: false,
            mentions: 0,
            wide_mentions: 0,
            icon: 0,
            group_constrained: false,
        }]),
    }));
    assert_eq!(before - after, 1);
}

#[test]
fn the_count_of_pinned_messages_follows() {
    let (app, channel) = settled();
    let id = "c1";
    let about = |events: Vec<CoreEvent>| {
        events.into_iter().find_map(|event| match event {
            CoreEvent::About { about, .. } => Some(about.pinned),
            _ => None,
        })
    };
    session().apply(ChangeSet::Channel {
        channel: Arc::new(Channel {
            id: id.into(),
            ..Channel::default()
        }),
        member: None,
    });
    session().apply(ChangeSet::Stats(Arc::new(ChannelStats {
        channel_id: id.into(),
        pinnedpost_count: 5,
        ..ChannelStats::default()
    })));
    // One that is not on the phone, or was deleted.
    let unpinned = session().apply(ChangeSet::PinCount {
        channel_id: id.into(),
        delta: -1,
    });
    assert_eq!(about(unpinned), Some(4));

    // The user's own is counted once.
    actions::open_channel(channel.clone());
    let post = app.posts(&channel, |posts| !posts.is_empty()).remove(0).id;
    quiet(&app);
    session().apply(ChangeSet::Stats(Arc::new(ChannelStats {
        channel_id: channel,
        pinnedpost_count: 5,
        ..ChannelStats::default()
    })));
    for (pinned, count) in [(true, 6), (false, 5)] {
        actions::set_pinned(post.clone(), pinned);
        assert_eq!(about(quiet(&app)), Some(count));
    }
}
