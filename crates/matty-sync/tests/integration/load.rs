//! Signing in, the initial load, and opening a channel.

use matty_model::sidebar::UnreadMode;
use matty_store::Store;
use matty_store::sidebar;
use matty_sync::Command;

use crate::common::sign_in;
use crate::world::{Engine, User, World, server};

#[tokio::test(flavor = "multi_thread")]
async fn the_seeded_account_loads_with_the_servers_counts() {
    let Some((url, password)) = server() else {
        return;
    };
    // The seeded user has many teams, channels and unreads. Nothing else
    // changes this account's read state.
    let login = std::env::var("MATTY_TEST_LOGIN").unwrap_or_else(|_| "tester".into());
    let (client, user) = sign_in(&url, &login, &password).await;
    let id = user.id;
    let me = User {
        client: client.clone(),
        id: id.clone(),
        username: login,
    };
    let engine = Engine::start(&me).await;
    let path = engine.path.clone();
    let _dir = engine.stop().await;

    // Every channel's unreads in the store match the server's counts, with
    // threads expanded (the server's own message counts).
    let store = Store::open(&path).unwrap();
    for team in client.my_teams().await.unwrap() {
        let channels = client.my_channels(&team.id).await.unwrap();
        let members = client.my_channel_members(&id, &team.id).await.unwrap();
        let sections =
            sidebar::sidebar_snapshot(store.conn(), &team.id, &id, UnreadMode::AllPosts).unwrap();
        for channel in channels.iter().filter(|c| c.delete_at == 0) {
            let Some(member) = members.iter().find(|m| m.channel_id == channel.id) else {
                continue;
            };
            let expected = matty_model::sidebar::unreads(channel, member, UnreadMode::AllPosts);
            let shown = sections
                .iter()
                .flat_map(|s| s.channels.iter())
                .find(|c| c.id == channel.id)
                .unwrap_or_else(|| panic!("{} is not in the sidebar", channel.name));
            assert_eq!(shown.unreads, expected, "{}", channel.name);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_account_loads_its_unread_channel() {
    let Some(world) = World::new().await else {
        return;
    };
    for n in 0..3 {
        world.post(&world.other, &format!("load: {n}"), "").await;
    }
    let engine = Engine::start(&world.me).await;
    let shown = engine
        .sidebar(&world.channel.id, |c| c.unreads.messages == 3)
        .await;
    // Nobody mentioned anyone. When this fails, the server's own count says
    // whether the server or the engine is the one that is off.
    let member = world.me.client.my_channel_member(&world.channel.id).await;
    assert_eq!(
        shown.unreads.mentions,
        0,
        "the server counts {} mentions",
        member.unwrap().mention_count
    );
    assert_eq!(shown.display_name, world.channel.display_name);
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_a_channel_starts_at_the_first_unread() {
    let Some(world) = World::new().await else {
        return;
    };
    // More read and unread posts than one page around the first unread.
    let mut posts = Vec::new();
    for n in 0..70 {
        posts.push(world.post(&world.other, &format!("read {n}"), "").await);
    }
    world
        .me
        .client
        .view_channel(&world.channel.id, "")
        .await
        .unwrap();
    // The member read back can trail the view for a moment (seen on
    // Mattermost 12), and a post made before it lands would count as read.
    let last_read = posts[69].create_at;
    crate::world::eventually("the view to reach the channel member", || async {
        world.last_viewed_at(&world.me).await >= last_read
    })
    .await;
    for n in 0..70 {
        posts.push(world.post(&world.other, &format!("unread {n}"), "").await);
    }
    let first_unread = &posts[70];
    // The server, not the engine, picks the first unread: the first post
    // created after the member's last_viewed_at. Check that it is the one
    // this test expects before the engine asks, so a read position the
    // setup did not leave fails here with the times, not as a wait for a
    // window that cannot come.
    let viewed = world.last_viewed_at(&world.me).await;
    assert!(
        posts[69].create_at <= viewed && viewed < first_unread.create_at,
        "the server's read position {viewed} is not between the last read post ({}) and the first unread ({})",
        posts[69].create_at,
        first_unread.create_at
    );

    let engine = Engine::start(&world.me).await;
    let window = engine
        .open(&world.channel.id, |posts| {
            posts.iter().any(|p| p.id == first_unread.id)
        })
        .await;
    let has = |id: &str| window.iter().any(|p| p.id == id);
    assert!(has(&posts[69].id), "the post before the first unread");
    assert!(!has(&posts[0].id), "the oldest read post is past the page");
    // The rest of the unread posts come too, or the channel would end early
    // and count as read (#2749).
    assert!(has(&posts[139].id), "the newest post");
    engine.send(Command::CloseChannel {
        channel_id: world.channel.id.clone(),
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_out_revokes_the_session() {
    let Some(world) = World::new().await else {
        return;
    };
    let engine = Engine::start(&world.me).await;
    engine.send(Command::SignOut);
    engine
        .wait("the sign-out", |change| {
            matches!(
                change,
                matty_sync::ChangeSet::Connection(matty_sync::Connection::SignedOut)
            )
        })
        .await;
    let error = world.me.client.me().await.unwrap_err();
    assert!(
        matches!(error, matty_api::ApiError::Server { status: 401, .. }),
        "{error}"
    );
}

/// The server counts the mention in "added to the channel" before it sends
/// the message to whoever was added. An engine that has already fetched the
/// new channel must not count the mention again.
#[tokio::test(flavor = "multi_thread")]
async fn being_added_to_a_channel_is_one_mention() {
    let Some(world) = World::new().await else {
        return;
    };
    let engine = Engine::start(&world.me).await;
    let (url, password) = server().unwrap();
    let admin = std::env::var("MATTY_TEST_ADMIN").unwrap_or_else(|_| "admin".into());
    let (admin, _) = sign_in(&url, &admin, &password).await;
    let name = format!("{}-added", world.channel.name);
    let added: matty_api::models::Channel = admin
        .post(
            "channels",
            &serde_json::json!({
                "team_id": world.team_id, "name": name, "display_name": name, "type": "O",
            }),
        )
        .await
        .unwrap();
    admin
        .post::<_, serde_json::Value>(
            &format!("channels/{}/members", added.id),
            &serde_json::json!({"user_id": world.me.id}),
        )
        .await
        .unwrap();
    crate::world::eventually("the mention of who was added", || async {
        let member = world.me.client.my_channel_member(&added.id).await;
        member.is_ok_and(|member| member.mention_count == 1)
    })
    .await;
    engine.sidebar(&added.id, |c| c.unreads.mentions > 0).await;
    engine.settle(std::time::Duration::from_secs(1)).await;
    let shown = engine.sidebar(&added.id, |_| true).await;
    // As the server has it: a mention, and no message, since it leaves the
    // "added to the channel" message out of the channel's counts.
    assert_eq!((shown.unreads.messages, shown.unreads.mentions), (0, 1));
}

/// What a connected engine shows for a channel, and what a fresh load of
/// the same account shows: (messages, mentions).
async fn shown_and_fresh(world: &World, engine: &Engine, channel_id: &str) -> [(i64, i64); 2] {
    engine.settle(std::time::Duration::from_millis(1500)).await;
    let shown = engine.sidebar(channel_id, |_| true).await.unreads;
    let fresh = Engine::start(&world.me).await;
    let want = fresh.sidebar(channel_id, |_| true).await.unreads;
    fresh.stop().await;
    [
        (shown.messages, shown.mentions),
        (want.messages, want.mentions),
    ]
}

/// Posts made while a view is on its way to the server: the server reads
/// those it made before it took the view, and their events can arrive after
/// the view's. The connected engine must end up with what a fresh load of
/// the account shows, in a channel and in a direct message.
#[tokio::test(flavor = "multi_thread")]
async fn posts_racing_a_view_are_unread_as_the_server_has_them() {
    let Some(world) = World::new().await else {
        return;
    };
    let engine = Engine::start(&world.me).await;
    let direct: matty_api::models::Channel = world
        .other
        .client
        .post(
            "channels/direct",
            &serde_json::json!([world.other.id, world.me.id]),
        )
        .await
        .unwrap();
    let say = |channel_id: &str, message: &str, root_id: &str| {
        let new = matty_api::NewPost {
            channel_id: channel_id.into(),
            message: message.into(),
            root_id: root_id.into(),
            ..matty_api::NewPost::default()
        };
        let client = world.other.client.clone();
        async move { client.create_post(&new).await.unwrap() }
    };
    let text = format!("@{} around", world.me.username);
    let mut wrong = Vec::new();
    for round in 0..4 {
        for id in [&world.channel.id, &direct.id] {
            let root = say(id, &text, "").await;
            engine.sidebar(id, |c| c.unreads.mentions >= 1).await;
            engine.send(Command::ViewChannel {
                channel_id: id.clone(),
                prev_channel_id: String::new(),
            });
            tokio::join!(
                say(id, &text, ""),
                say(id, &text, &root.id),
                say(id, &text, "")
            );
            tokio::time::sleep(std::time::Duration::from_millis(700)).await;
            let [shown, fresh] = shown_and_fresh(&world, &engine, id).await;
            if shown != fresh {
                wrong.push(format!(
                    "round {round}, {}: shows {shown:?}, a fresh load {fresh:?}",
                    if *id == direct.id {
                        "direct"
                    } else {
                        "channel"
                    }
                ));
            }
            // Read it all before the next round.
            engine.send(Command::ViewChannel {
                channel_id: id.clone(),
                prev_channel_id: String::new(),
            });
            crate::world::eventually("the channel read on the server", || async {
                let member = world.me.client.my_channel_member(id).await.unwrap();
                member.mention_count == 0
            })
            .await;
            engine.sidebar(id, |c| c.unreads.mentions == 0).await;
        }
    }
    assert!(wrong.is_empty(), "(messages, mentions): {wrong:#?}");
}
