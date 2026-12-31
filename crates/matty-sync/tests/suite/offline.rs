//! What works from the cache with no server, and how commands that need
//! one are refused (#163).

use std::time::Duration;

use crate::common::{
    ME, connect, get, next, on, opened, saved_preferences, server_unpooled, spawned_over, until,
    wait_for,
};
use matty_store::demo::DemoAccount;
use matty_sync::{Answered, ChangeSet, Command, CommandError, Listing, Request, SyncHandle};
use serde_json::json;
use wiremock::MockServer;

/// A server whose channel holds a pinned post and a post the user saved.
async fn cached_server() -> MockServer {
    let server = server_unpooled().await;
    get(
        &format!("users/{ME}/channels/c1/posts/unread"),
        json!({"order": ["p2", "p1"], "posts": {
            "p1": {"id": "p1", "channel_id": "c1", "user_id": "u2", "create_at": 100,
                   "update_at": 100, "message": "pinned `saved`", "is_pinned": true},
            "p2": {"id": "p2", "channel_id": "c1", "user_id": "u2", "create_at": 200,
                   "update_at": 200, "message": "saved-bot is up"},
        }}),
    )
    .with_priority(1)
    .mount(&server)
    .await;
    get(
        "users/me/preferences",
        json!([{"user_id": ME, "category": "flagged_post", "name": "p2", "value": "true"}]),
    )
    .with_priority(1)
    .mount(&server)
    .await;
    server
}

fn ids(change: &ChangeSet) -> Vec<&str> {
    match change {
        ChangeSet::Listing { posts, .. }
        | ChangeSet::Posts { posts, .. }
        | ChangeSet::Search { posts, .. } => posts.iter().map(|post| post.id.as_str()).collect(),
        _ => Vec::new(),
    }
}

fn listed(want: Listing) -> impl Fn(&ChangeSet) -> bool {
    move |c| matches!(c, ChangeSet::Listing { listing, .. } if *listing == want)
}

fn refused(change: &ChangeSet) -> Option<&'static str> {
    match change {
        ChangeSet::Failed(CommandError::Offline { action }) => Some(action),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_the_cache_answers_and_server_commands_are_refused() {
    let server = cached_server().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    {
        let sync = matty_sync::spawn_at(path.clone(), None).unwrap();
        let changes = sync.subscribe();
        sync.send(Command::OpenChannel {
            channel_id: "c1".into(),
        });
        sync.send(connect(&server));
        next(&changes, |c| ids(c) == ["p1", "p2"]).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = server.received_requests().await.unwrap().len();

    // `matty --offline`: the cache with no session.
    let sync = matty_sync::spawn_at(path, None).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::ShowCache);
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    next(&changes, |c| ids(c) == ["p1", "p2"]).await;

    // The oldest cached post is not the channel's first: only the server
    // knows whether there are older ones.
    sync.send(Command::LoadOlder {
        channel_id: "c1".into(),
    });
    let page = wait_for!(
        changes, ChangeSet::History { at_start, failed, .. } => (at_start, failed)
    );
    assert_eq!(page, (false, true));

    // Saved and pinned come from the cache instead of loading forever.
    sync.send(Command::LoadListing(Listing::Saved));
    assert_eq!(ids(&next(&changes, listed(Listing::Saved)).await), ["p2"]);
    let pinned = Listing::Pinned {
        channel_id: "c1".into(),
    };
    sync.send(Command::LoadListing(pinned.clone()));
    assert_eq!(ids(&next(&changes, listed(pinned)).await), ["p1"]);
    // Mentions are the cached posts that hold a mention key, read as the
    // notifications read them: `saved-bot` has it, and code does not count.
    let mentions = Listing::Mentions {
        team_id: "t1".into(),
        terms: "@me saved".into(),
        page: 0,
    };
    sync.send(Command::LoadListing(mentions.clone()));
    assert_eq!(ids(&next(&changes, listed(mentions)).await), ["p2"]);
    // Older ones are the server's to tell.
    sync.send(Command::LoadListing(Listing::Mentions {
        team_id: "t1".into(),
        terms: "@me saved".into(),
        page: 1,
    }));
    next(&changes, |change| {
        matches!(change, ChangeSet::Failed(error) if error.action() == Some("load recent mentions"))
    })
    .await;

    // Search is answered from the cache.
    sync.send(Command::Search {
        id: 1,
        team_id: "t1".into(),
        terms: "pinned".into(),
        time_zone_offset: 0,
        page: 0,
        all_teams: true,
        cached_first: true,
    });
    let found = next(&changes, |c| matches!(c, ChangeSet::Search { .. })).await;
    assert_eq!(ids(&found), ["p1"]);
    assert!(
        matches!(
            found,
            ChangeSet::Search {
                by: Answered::Cache,
                ..
            }
        ),
        "it says it is only what this computer has"
    );

    // Each command that needs the server says which it was, and changes
    // nothing here.
    let commands = [
        (
            Command::ToggleReaction {
                post_id: "p1".into(),
                emoji_name: "+1".into(),
            },
            "add reaction",
        ),
        (
            Command::SetSaved {
                post_id: "p1".into(),
                saved: true,
            },
            "save message",
        ),
        (
            Request::SetPinned {
                post_id: "p2".into(),
                pinned: true,
            }
            .into(),
            "pin message",
        ),
        (
            Command::EditPost {
                post_id: "p1".into(),
                message: "changed".into(),
                file_ids: None,
            },
            "edit",
        ),
        (
            Command::DeletePost {
                post_id: "p2".into(),
            },
            "delete",
        ),
    ];
    for (command, action) in commands {
        sync.send(command);
        let change = next(&changes, |c| refused(c).is_some()).await;
        assert_eq!(refused(&change), Some(action));
    }
    // Still as cached: no reaction, not saved, nothing edited or gone.
    sync.send(Command::LoadListing(Listing::Saved));
    assert_eq!(ids(&next(&changes, listed(Listing::Saved)).await), ["p2"]);
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    let ChangeSet::Posts { posts, .. } = next(&changes, |c| ids(c) == ["p1", "p2"]).await else {
        unreachable!()
    };
    assert!(posts[0].metadata.reactions.is_empty());
    assert_eq!(posts[0].message, "pinned `saved`");
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        before,
        "offline made requests"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_network_reads_as_offline_and_listings_fall_back_to_the_cache() {
    let server = cached_server().await;
    let (sync, changes) = opened(&server);
    next(&changes, |c| ids(c) == ["p1", "p2"]).await;
    // The network goes: nothing answers at the server's address.
    drop(server);

    sync.send(Command::ToggleReaction {
        post_id: "p2".into(),
        emoji_name: "+1".into(),
    });
    let change = next(&changes, |c| matches!(c, ChangeSet::Failed(_))).await;
    assert_eq!(refused(&change), Some("add reaction"));
    // The reaction shown at once is taken back.
    next(&changes, |c| match c {
        ChangeSet::Posts { posts, .. } => {
            posts.iter().all(|post| post.metadata.reactions.is_empty())
        }
        _ => false,
    })
    .await;

    sync.send(Command::EditPost {
        post_id: "p1".into(),
        message: "changed".into(),
        file_ids: None,
    });
    let change = next(&changes, |c| matches!(c, ChangeSet::Failed(_))).await;
    assert_eq!(refused(&change), Some("edit"));

    let pinned = Listing::Pinned {
        channel_id: "c1".into(),
    };
    sync.send(Command::LoadListing(pinned.clone()));
    assert_eq!(ids(&next(&changes, listed(pinned)).await), ["p1"]);
}

/// What the user keeps for themselves, such as a note or a setting, is not
/// refused without a network: it goes with the next connection.
#[tokio::test(flavor = "multi_thread")]
async fn a_preference_made_without_a_network_goes_later() {
    let server = cached_server().await;
    let (sync, changes) = opened(&server);
    next(&changes, |c| ids(c) == ["p1", "p2"]).await;
    drop(server);
    let preferences = vec![matty_api::models::Preference {
        category: "advanced_settings".into(),
        name: "note".into(),
        value: "kept".into(),
        ..Default::default()
    }];
    sync.send(Command::SetPreferences { preferences });
    let shown = |c: &ChangeSet| match c {
        ChangeSet::Failed(error) => panic!("{error:?}"),
        ChangeSet::AccountPreferences(all) => all.iter().any(|one| one.value == "kept"),
        _ => false,
    };
    next(&changes, shown).await;

    let server = cached_server().await;
    on(&server, "PUT", format!("users/{ME}/preferences"))
        .answer(json!({"status": "OK"}))
        .await;
    let client = matty_api::Client::new(server.uri()).unwrap();
    sync.send(Command::Connect { client });
    // Windows takes two seconds to say that nothing answers at an address.
    // When that comes after the new connection, the preference goes 15
    // seconds later, and `until` gives up after ten.
    let saved = async || !saved_preferences(&server).await.is_empty();
    assert!(until(saved).await || until(saved).await, "it never goes");
    assert_eq!(saved_preferences(&server).await[0]["value"], "kept");
}

/// A server that is up again but busy has not refused what waited, and one
/// change that it does refuse takes none of the others with it.
#[tokio::test(flavor = "multi_thread")]
async fn preferences_wait_for_a_busy_server_and_go_without_a_refused_one() {
    use wiremock::{Mock, Request as Asked, ResponseTemplate, matchers};

    let set = |name: &str| Command::SetPreferences {
        preferences: vec![matty_api::models::Preference {
            category: "advanced_settings".into(),
            name: name.into(),
            value: "new".into(),
            ..Default::default()
        }],
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    let waiting = || {
        let store = matty_store::Store::open(&path).unwrap();
        let kept = matty_store::unsent::kept_preferences(store.conn()).unwrap();
        kept.len()
    };
    let saves = || format!("/api/v4/users/{ME}/preferences");

    let server = cached_server().await;
    let busy = Mock::given(matchers::method("PUT"))
        .and(matchers::path(saves()))
        .respond_with(ResponseTemplate::new(503))
        .mount_as_scoped(&server)
        .await;
    let (sync, changes) = spawned_over(matty_store::Store::open(&path).unwrap(), &server);
    next(&changes, |c| matches!(c, ChangeSet::AccountPreferences(_))).await;
    sync.send(set("good"));
    sync.send(set("bad"));
    until(async || saved_preferences(&server).await.len() == 2).await;
    drop(busy);
    drop((sync, changes, server));
    until(async || waiting() == 2).await;

    let server = cached_server().await;
    Mock::given(matchers::method("PUT"))
        .and(matchers::path(saves()))
        .respond_with(|asked: &Asked| {
            let bad = String::from_utf8_lossy(&asked.body).contains("\"bad\"");
            ResponseTemplate::new(if bad { 400 } else { 200 })
                .set_body_json(json!({"status": "OK"}))
        })
        .mount(&server)
        .await;
    let (_sync, changes) = spawned_over(matty_store::Store::open(&path).unwrap(), &server);
    next(
        &changes,
        |c| matches!(c, ChangeSet::Failed(error) if error.action() == Some("save preferences")),
    )
    .await;
    until(async || waiting() == 0).await;
    // Both at once, then each by itself.
    let sent = saved_preferences(&server).await;
    let sent: Vec<_> = sent
        .iter()
        .map(|one| one["name"].as_str().unwrap())
        .collect();
    assert_eq!(sent, ["bad", "good", "bad", "good"]);
}

/// The demo's snapshot, an engine over it, whose workspace it is and what
/// the engine publishes.
fn demo() -> (
    rusqlite::Connection,
    SyncHandle,
    DemoAccount,
    async_channel::Receiver<ChangeSet>,
) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../matty-web/demo/demo.sqlite");
    let snapshot = std::fs::read(path).unwrap();
    let (sync, account) = matty_sync::spawn_demo(&snapshot).unwrap().unwrap();
    let changes = sync.subscribe();
    let db = rusqlite::Connection::open(path).unwrap();
    (db, sync, account, changes)
}

/// The web demo has no server: an older page comes from its snapshot until
/// the channel's first post, instead of failing.
#[tokio::test(flavor = "multi_thread")]
async fn the_demo_pages_older_posts_from_its_snapshot() {
    let (db, sync, _, changes) = demo();
    // The demo's busiest channel, and how many posts it holds.
    let (channel_id, stored): (String, i64) = db
        .query_row(
            "SELECT channel_id, count(*) FROM posts WHERE root_id = '' \
             GROUP BY channel_id ORDER BY count(*) DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(
        stored as usize > matty_sync::POSTS_WINDOW,
        "the demo has a long channel"
    );
    sync.send(Command::OpenChannel {
        channel_id: channel_id.clone(),
    });
    let shown = |change: &ChangeSet| match change {
        ChangeSet::Posts {
            channel_id: id,
            posts,
        } if *id == channel_id => Some(posts.len()),
        _ => None,
    };
    let mut before = shown(&next(&changes, |c| shown(c).is_some()).await).unwrap();
    loop {
        sync.send(Command::LoadOlder {
            channel_id: channel_id.clone(),
        });
        let (at_start, failed) = wait_for!(
            changes, ChangeSet::History { channel_id: id, at_start, failed, .. }
                if id == channel_id => (at_start, failed)
        );
        assert!(!failed, "a page from the snapshot does not fail");
        if at_start {
            break;
        }
        let after = shown(&next(&changes, |c| shown(c).is_some()).await).unwrap();
        assert!(after > before, "each page adds older posts");
        before = after;
    }
}

/// Without a server, the unread digest comes from the cache: each unread
/// channel's posts after the user last viewed it, instead of loading forever.
#[tokio::test(flavor = "multi_thread")]
async fn the_demo_lists_unread_messages_from_its_snapshot() {
    let (db, sync, _, changes) = demo();
    // A channel with posts the demo's user has not viewed yet.
    let (channel_id, unread): (String, i64) = db
        .query_row(
            "SELECT p.channel_id, count(*) FROM posts p
             JOIN channel_members m ON m.channel_id = p.channel_id
             JOIN sync_cursors c ON c.key = 'me' AND c.value = m.user_id
             WHERE p.create_at > m.last_viewed_at AND p.root_id = '' AND p.delete_at = 0
             GROUP BY p.channel_id ORDER BY count(*) LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let digest = Listing::Unreads {
        channel_ids: vec![channel_id.clone()],
        collapsed_threads: true,
    };
    sync.send(Command::LoadListing(digest.clone()));
    let ChangeSet::Listing { posts, .. } = next(&changes, listed(digest)).await else {
        unreachable!()
    };
    assert_eq!(posts.len() as i64, unread.min(5));
    assert!(posts.iter().all(|post| post.channel_id == channel_id));
    assert!(
        posts
            .windows(2)
            .all(|pair| pair[0].create_at <= pair[1].create_at)
    );
}

/// Without a server, Browse channels and New message list what the cache
/// knows instead of nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_demo_browses_channels_and_people_from_its_snapshot() {
    let (db, sync, _, changes) = demo();
    let (team_id, public): (String, i64) = db
        .query_row(
            "SELECT team_id, count(*) FROM channels WHERE kind = 'O' GROUP BY team_id LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let people: i64 = db
        .query_row("SELECT count(*) FROM users", [], |row| row.get(0))
        .unwrap();

    sync.send(Command::Browse {
        team_id: team_id.clone(),
    });
    let channels = wait_for!(changes, ChangeSet::Directory { channels, .. } => channels);
    assert_eq!(channels.len() as i64, public);

    sync.send(Command::FindPeople { team_id });
    let users = wait_for!(changes, ChangeSet::People { users, .. } => users);
    assert_eq!(users.len() as i64, people);
}

/// Without a server, search answers from the cache: words match the start
/// of a word, and `from:`, `-from:` and `-word` narrow the results.
#[tokio::test(flavor = "multi_thread")]
async fn the_demo_searches_its_snapshot() {
    let (_, sync, _, changes) = demo();
    for (terms, want) in [
        ("screenshot", 22),
        ("screenshot from:aiko", 6),
        ("screenshot -from:aiko", 16),
        ("screenshot -store", 4),
        ("\"final store screenshots\"", 2),
        ("on:2026-01-01", 0),
    ] {
        sync.send(Command::Search {
            id: 1,
            team_id: String::new(),
            terms: terms.into(),
            time_zone_offset: 0,
            page: 0,
            all_teams: true,
            cached_first: true,
        });
        let (posts, more) = wait_for!(
            changes, ChangeSet::Search { posts, more, terms: asked, .. }
                if asked == terms => (posts, more)
        );
        assert_eq!(posts.len(), want, "{terms}");
        assert!(!more, "{terms}");
        assert!(
            posts
                .windows(2)
                .all(|pair| pair[0].create_at >= pair[1].create_at)
        );
    }
}

/// The web demo has no server, so what a visitor does stays on the page
/// and reads as done: a post sends, a reaction and a save show, and none
/// of them says "You're offline".
#[tokio::test(flavor = "multi_thread")]
async fn the_demo_sends_reacts_and_saves_on_the_page() {
    let (db, sync, account, changes) = demo();
    let (channel_id, post_id): (String, String) = db
        .query_row(
            "SELECT channel_id, id FROM posts WHERE root_id = '' AND delete_at = 0 \
             ORDER BY create_at DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    sync.send(Command::OpenChannel {
        channel_id: channel_id.clone(),
    });

    sync.send(Command::SendPost {
        pending_post_id: format!("{}:1", account.user_id),
        channel_id: channel_id.clone(),
        root_id: String::new(),
        message: "hello from the demo".into(),
        file_ids: Vec::new(),
        local_files: Vec::new(),
        props: Default::default(),
        kind: String::new(),
        priority: None,
    });
    let sent = wait_for!(changes, ChangeSet::Sent { post_id: sent, .. } => sent);
    assert_eq!(sent.len(), 26, "the post gets an id like the server's");

    sync.send(Command::ToggleReaction {
        post_id: post_id.clone(),
        emoji_name: "tada".into(),
    });
    next(&changes, |c| match c {
        ChangeSet::Posts { posts, .. } => posts.iter().any(|post| {
            post.id == post_id
                && post
                    .metadata
                    .reactions
                    .iter()
                    .any(|r| r.user_id == account.user_id && r.emoji_name == "tada")
        }),
        ChangeSet::Failed(error) => panic!("the reaction failed: {error:?}"),
        _ => false,
    })
    .await;

    sync.send(Command::SetSaved {
        post_id: post_id.clone(),
        saved: true,
    });
    next(&changes, |c| match c {
        ChangeSet::Saved(ids) => ids.contains(&post_id),
        ChangeSet::Failed(error) => panic!("the save failed: {error:?}"),
        _ => false,
    })
    .await;
}

/// A server shown again lists what still waits to be sent in every channel,
/// not only in the one that opens.
#[tokio::test]
async fn showing_the_cache_lists_the_unsent_messages_of_every_channel() {
    let store = matty_store::Store::open_in_memory().unwrap();
    let waiting = matty_store::outbox::Outgoing {
        pending_post_id: "me:1".into(),
        channel_id: "c9".into(),
        message: "hello".into(),
        ..Default::default()
    };
    matty_store::outbox::push(store.conn(), &waiting).unwrap();
    let sync = matty_sync::spawn(store).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::ShowCache);
    let sends = wait_for!(
        changes, ChangeSet::Outbox { channel_id, sends } if channel_id == "c9" => sends
    );
    assert_eq!(sends[0].message, "hello");
}

/// Before the account has loaded, an unfollow is refused and the thread
/// stays in the list.
#[tokio::test]
async fn an_unfollow_without_a_connection_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = matty_store::Store::open(&crate::events::cache(dir.path(), ME)).unwrap();
    let thread: matty_api::models::UserThread = serde_json::from_value(json!({
        "id": "root1", "reply_count": 1, "last_reply_at": 300, "last_viewed_at": 300,
        "participants": [],
        "post": {"id": "root1", "channel_id": "c1", "user_id": "ada", "create_at": 100,
                 "update_at": 100, "message": "Plan?"}
    }))
    .unwrap();
    matty_store::posts::upsert_threads(store.conn(), "t1", &[thread]).unwrap();
    let sync = matty_sync::spawn(store).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::FollowThread {
        team_id: "t1".into(),
        root_id: "root1".into(),
        follow: false,
    });
    next(&changes, |c| refused(c) == Some("unfollow thread")).await;
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    let threads = wait_for!(changes, ChangeSet::ThreadList { threads, .. } => threads);
    assert_eq!(threads.len(), 1);
}
