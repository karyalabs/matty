//! Post, thread, reaction, file, draft and cursor queries (#29).

use matty_api::models::{Draft, FileInfo, Post, PostMetadata, Reaction, User, UserThread};
use matty_store::Store;
use matty_store::posts::{self, Window};

use super::count;
use super::sidebar::{channel, member};

fn post(id: &str, channel: &str, at: i64) -> Post {
    Post {
        id: id.into(),
        channel_id: channel.into(),
        user_id: "u1".into(),
        create_at: at,
        message: format!("text of {id}"),
        ..Post::default()
    }
}

fn reply(id: &str, root: &str, at: i64) -> Post {
    Post {
        root_id: root.into(),
        ..post(id, "c", at)
    }
}

fn reaction(post: &str, user: &str, emoji: &str, at: i64) -> Reaction {
    Reaction {
        post_id: post.into(),
        user_id: user.into(),
        emoji_name: emoji.into(),
        create_at: at,
    }
}

fn file(id: &str, post: &str, at: i64) -> FileInfo {
    FileInfo {
        id: id.into(),
        post_id: post.into(),
        channel_id: "c".into(),
        name: format!("{id}.png"),
        extension: "png".into(),
        size: 1234,
        mime_type: "image/png".into(),
        width: 10,
        height: 20,
        has_preview_image: true,
        create_at: at,
        ..FileInfo::default()
    }
}

fn ids(posts: &[Post]) -> Vec<&str> {
    posts.iter().map(|p| p.id.as_str()).collect()
}

#[test]
fn window_is_in_create_at_order_with_reactions_and_files() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let mut with_extras = post("b", "c", 20);
    with_extras.metadata = PostMetadata {
        reactions: vec![
            reaction("b", "u2", "smile", 2),
            reaction("b", "u1", "+1", 1),
        ],
        files: vec![file("f2", "b", 2), file("f1", "b", 1)],
        ..PostMetadata::default()
    };
    // Out of order on purpose, plus another channel.
    posts::insert_posts(
        conn,
        &[
            post("c", "c", 30),
            post("a", "c", 10),
            with_extras,
            post("x", "other", 15),
        ],
    )
    .unwrap();

    let latest = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&latest), ["a", "b", "c"]);
    let b = &latest[1];
    let emoji: Vec<&str> = b
        .metadata
        .reactions
        .iter()
        .map(|r| r.emoji_name.as_str())
        .collect();
    assert_eq!(emoji, ["+1", "smile"]);
    let files: Vec<&str> = b.metadata.files.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(files, ["f1", "f2"]);
    assert_eq!(b.metadata.files[0], file("f1", "b", 1));
    assert!(latest[0].metadata.reactions.is_empty());

    // The newest two, still oldest first.
    let two = posts::posts_window(conn, "c", Window::Latest, 2, false).unwrap();
    assert_eq!(ids(&two), ["b", "c"]);
    let before = posts::posts_window(conn, "c", Window::Before(30), 1, false).unwrap();
    assert_eq!(ids(&before), ["b"]);
    let after = posts::posts_window(conn, "c", Window::After(10), 1, false).unwrap();
    assert_eq!(ids(&after), ["b"]);
    let between = posts::posts_window(conn, "c", Window::Between(20, 30), 10, false).unwrap();
    assert_eq!(ids(&between), ["b", "c"]);
}

#[test]
fn roots_only_and_threads() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    posts::insert_posts(
        conn,
        &[
            post("root", "c", 10),
            reply("r2", "root", 30),
            reply("r1", "root", 20),
            post("other", "c", 25),
        ],
    )
    .unwrap();
    let all = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&all), ["root", "r1", "other", "r2"]);
    let roots = posts::posts_window(conn, "c", Window::Latest, 10, true).unwrap();
    assert_eq!(ids(&roots), ["root", "other"]);

    assert_eq!(
        ids(&posts::thread(conn, "root").unwrap()),
        ["root", "r1", "r2"]
    );
    assert!(posts::thread(conn, "missing").unwrap().is_empty());
}

#[test]
fn replace_pending_keeps_the_position() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let mut optimistic = post("pending-1", "c", 20);
    optimistic.pending_post_id = "pending-1".into();
    posts::insert_posts(conn, &[post("a", "c", 10), optimistic, post("c", "c", 30)]).unwrap();

    let mut server = post("real-1", "c", 21);
    server.metadata.reactions = vec![reaction("real-1", "u2", "+1", 22)];
    posts::replace_pending(conn, "pending-1", &server).unwrap();

    let window = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&window), ["a", "real-1", "c"]);
    assert_eq!(window[1].pending_post_id, "pending-1");
    assert_eq!(window[1].metadata.reactions.len(), 1);
    assert!(posts::post(conn, "pending-1").unwrap().is_none());

    // The WebSocket echo of the same post changes nothing.
    let mut echo = post("real-1", "c", 21);
    echo.pending_post_id = "pending-1".into();
    posts::insert_posts(conn, &[echo]).unwrap();
    let window = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&window), ["a", "real-1", "c"]);
}

#[test]
fn an_older_copy_of_a_post_does_not_undo_an_edit_or_a_delete() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let sent = Post {
        update_at: 10,
        ..post("p", "c", 10)
    };
    let edited = Post {
        message: "edited".into(),
        update_at: 20,
        metadata: PostMetadata {
            reactions: vec![reaction("p", "bea", "heart", 20)],
            ..PostMetadata::default()
        },
        ..sent.clone()
    };
    posts::insert_posts(conn, &[sent.clone(), edited]).unwrap();
    posts::insert_posts(conn, std::slice::from_ref(&sent)).unwrap();
    posts::replace_pending(conn, "pending", &sent).unwrap();
    let stored = posts::post(conn, "p").unwrap().unwrap();
    assert_eq!((stored.message.as_str(), stored.update_at), ("edited", 20));
    assert_eq!(stored.metadata.reactions.len(), 1);

    // `post_deleted` does not always say when.
    for (id, at, deleted) in [("dated", 30, 30), ("undated", 0, 1)] {
        let live = Post {
            update_at: 10,
            ..post(id, "c", 10)
        };
        posts::insert_posts(conn, std::slice::from_ref(&live)).unwrap();
        posts::mark_deleted(conn, id, at).unwrap();
        posts::insert_posts(conn, std::slice::from_ref(&live)).unwrap();
        assert_eq!(posts::post(conn, id).unwrap().unwrap().delete_at, deleted);
        // A newer one does.
        let kept = Post {
            update_at: 40,
            ..live
        };
        posts::insert_posts(conn, &[kept]).unwrap();
        assert_eq!(posts::post(conn, id).unwrap().unwrap().delete_at, 0);
    }
}

/// A reviewer who keeps a reported post restores it, and the server leaves
/// its version at the time it was deleted.
#[test]
fn a_restored_post_shows_again() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let sent = Post {
        update_at: 10,
        ..post("p", "c", 10)
    };
    posts::insert_posts(conn, std::slice::from_ref(&sent)).unwrap();
    posts::mark_deleted(conn, "p", 30).unwrap();
    let restored = Post {
        message: "kept".into(),
        update_at: 30,
        ..sent.clone()
    };
    posts::insert_posts(conn, &[restored, sent]).unwrap();
    let stored = posts::post(conn, "p").unwrap().unwrap();
    assert_eq!((stored.delete_at, stored.message.as_str()), (0, "kept"));
}

#[test]
fn the_servers_post_replaces_one_from_a_clock_that_is_ahead() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let pending = Post {
        pending_post_id: "pending".into(),
        update_at: 9_000,
        ..post("pending", "c", 9_000)
    };
    posts::insert_posts(conn, &[pending]).unwrap();
    let server = Post {
        update_at: 20,
        message: "as the server has it".into(),
        ..post("real", "c", 20)
    };
    posts::replace_pending(conn, "pending", &server).unwrap();
    let stored = posts::post(conn, "real").unwrap().unwrap();
    assert_eq!(stored.message, "as the server has it");
    assert_eq!((stored.create_at, stored.update_at), (20, 20));
}

#[test]
fn server_post_arriving_first_drops_the_optimistic_row() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let mut optimistic = post("pending-2", "c", 20);
    optimistic.pending_post_id = "pending-2".into();
    posts::insert_posts(conn, &[optimistic]).unwrap();

    // `posted` over the WebSocket, before the REST response.
    let mut posted = post("real-2", "c", 21);
    posted.pending_post_id = "pending-2".into();
    posts::insert_posts(conn, &[posted]).unwrap();
    let window = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&window), ["real-2"]);

    // Then the REST response.
    posts::replace_pending(conn, "pending-2", &post("real-2", "c", 21)).unwrap();
    let window = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&window), ["real-2"]);
}

#[test]
fn a_fetched_post_takes_the_place_of_its_optimistic_row() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    // Two sends of the same text, and one of other text.
    for (id, at, text) in [("p-1", 20, "ok"), ("p-2", 21, "ok"), ("p-3", 22, "other")] {
        let mut optimistic = post(id, "c", at);
        optimistic.pending_post_id = id.into();
        optimistic.message = text.into();
        posts::insert_posts(conn, &[optimistic]).unwrap();
    }

    // A channel fetch returns the first send without its pending id.
    let mut fetched = post("real-1", "c", 23);
    fetched.message = "ok".into();
    posts::insert_posts(conn, &[fetched.clone()]).unwrap();
    let window = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&window), ["p-2", "p-3", "real-1"]);
    assert_eq!(window[2].pending_post_id, "p-1");

    // Fetching it again, then the REST response, change nothing.
    posts::insert_posts(conn, &[fetched]).unwrap();
    let mut response = post("real-1", "c", 23);
    response.message = "ok".into();
    posts::replace_pending(conn, "p-1", &response).unwrap();
    let window = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&window), ["p-2", "p-3", "real-1"]);

    // Another author's identical text is not ours.
    let mut theirs = post("real-9", "c", 24);
    theirs.user_id = "u2".into();
    theirs.message = "ok".into();
    posts::insert_posts(conn, &[theirs]).unwrap();
    let window = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&window), ["p-2", "p-3", "real-1", "real-9"]);
}

/// History that loads while a send waits can hold the same words, said
/// before: that post is not the send.
#[test]
fn an_older_post_with_the_same_text_leaves_the_unsent_one() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let hour = 3_600_000;
    let mut optimistic = post("p-1", "c", 2 * hour);
    optimistic.pending_post_id = "p-1".into();
    optimistic.message = "ok".into();
    posts::insert_posts(conn, &[optimistic]).unwrap();
    let mut old = post("old", "c", hour);
    old.message = "ok".into();
    posts::insert_posts(conn, &[old]).unwrap();
    let window = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&window), ["old", "p-1"]);

    // The send itself still replaces its row, on a server whose clock is
    // a little behind this computer's.
    let mut real = post("real", "c", 2 * hour - 30_000);
    real.message = "ok".into();
    posts::insert_posts(conn, &[real]).unwrap();
    let window = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&window), ["old", "real"]);
}

/// #163: the Pinned pane offline lists a channel's live pins as cached.
#[test]
fn pinned_lists_a_channels_live_pins_with_reactions() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let pin = |id: &str, channel: &str, at: i64| Post {
        is_pinned: true,
        ..post(id, channel, at)
    };
    let mut reacted = pin("a", "c", 10);
    reacted.metadata.reactions = vec![reaction("a", "u2", "+1", 1)];
    posts::insert_posts(
        conn,
        &[
            reacted,
            pin("gone", "c", 20),
            post("plain", "c", 30),
            pin("other", "d", 40),
        ],
    )
    .unwrap();
    posts::mark_deleted(conn, "gone", 99).unwrap();

    let pinned = posts::pinned(conn, "c").unwrap();
    assert_eq!(ids(&pinned), ["a"]);
    assert_eq!(pinned[0].metadata.reactions.len(), 1);
    assert!(posts::pinned(conn, "e").unwrap().is_empty());
}

#[test]
fn deleted_posts_leave_the_window_but_stay_stored() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let mut gone = post("gone", "c", 10);
    gone.metadata.reactions = vec![reaction("gone", "u2", "+1", 1)];
    gone.metadata.files = vec![file("f", "gone", 1)];
    posts::insert_posts(conn, &[gone, post("kept", "c", 20)]).unwrap();
    posts::mark_deleted(conn, "gone", 99).unwrap();

    let window = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    assert_eq!(ids(&window), ["kept"]);
    let stored = posts::post(conn, "gone").unwrap().unwrap();
    assert_eq!(stored.delete_at, 99);
    assert_eq!(stored.message, "");
    assert!(posts::reactions(conn, "gone").unwrap().is_empty());
    assert!(stored.metadata.files.is_empty());
}

#[test]
fn reactions_add_and_remove() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    posts::insert_posts(conn, &[post("p", "c", 1)]).unwrap();
    let thumbs = reaction("p", "u2", "+1", 5);
    posts::add_reaction(conn, &thumbs).unwrap();
    posts::add_reaction(conn, &thumbs).unwrap();
    // A reaction to a post Matty has not cached is dropped, not an error.
    posts::add_reaction(conn, &reaction("unknown", "u2", "+1", 5)).unwrap();
    assert_eq!(
        posts::reactions(conn, "p").unwrap(),
        std::slice::from_ref(&thumbs)
    );
    posts::remove_reaction(conn, &thumbs).unwrap();
    assert!(posts::reactions(conn, "p").unwrap().is_empty());
}

#[test]
fn drafts_per_channel_and_thread() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let draft = |root: &str, message: &str, at: i64| Draft {
        channel_id: "c".into(),
        root_id: root.into(),
        message: message.into(),
        update_at: at,
        ..Draft::default()
    };
    posts::upsert_draft(conn, &draft("", "channel draft", 10)).unwrap();
    posts::upsert_draft(conn, &draft("root", "thread draft", 10)).unwrap();
    assert_eq!(
        posts::draft(conn, "c", "").unwrap().unwrap().message,
        "channel draft"
    );
    assert_eq!(
        posts::draft(conn, "c", "root").unwrap().unwrap().message,
        "thread draft"
    );

    // An older copy (say, from another device's late sync) does not win.
    posts::upsert_draft(conn, &draft("", "stale", 5)).unwrap();
    assert_eq!(
        posts::draft(conn, "c", "").unwrap().unwrap().message,
        "channel draft"
    );

    // Clearing the text deletes it.
    posts::upsert_draft(conn, &draft("", "", 20)).unwrap();
    assert!(posts::draft(conn, "c", "").unwrap().is_none());
    posts::delete_draft(conn, "c", "root").unwrap();
    assert!(posts::draft(conn, "c", "root").unwrap().is_none());
}

#[test]
fn every_draft_lists_newest_first_with_its_files() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let draft = |channel: &str, root: &str, message: &str, at: i64| Draft {
        channel_id: channel.into(),
        root_id: root.into(),
        message: message.into(),
        update_at: at,
        ..Draft::default()
    };
    posts::upsert_draft(conn, &draft("a", "", "older", 10)).unwrap();
    posts::upsert_draft(conn, &draft("b", "root", "newer", 20)).unwrap();
    // Files alone keep a draft, and their ids come back in order.
    let files = Draft {
        file_ids: vec!["f1".into(), "f2".into()],
        ..draft("c", "", "", 30)
    };
    posts::upsert_draft(conn, &files).unwrap();
    let all = posts::drafts(conn).unwrap();
    let keys: Vec<(&str, &str)> = all
        .iter()
        .map(|d| (d.channel_id.as_str(), d.root_id.as_str()))
        .collect();
    assert_eq!(keys, [("c", ""), ("b", "root"), ("a", "")]);
    assert_eq!(all[0].file_ids, ["f1", "f2"]);
    assert_eq!(all[1].message, "newer");
    // A relaunch reads back exactly what was saved.
    assert_eq!(posts::draft(conn, "c", "").unwrap().unwrap(), all[0]);
}

#[test]
fn a_threads_page_keeps_its_cached_roots_files_and_reactions() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let mut root = post("root", "c", 1);
    root.message = String::new();
    root.file_ids = vec!["f1".into()];
    root.metadata.files = vec![file("f1", "root", 1)];
    root.metadata.reactions = vec![reaction("root", "u2", "tada", 2)];
    posts::insert_posts(conn, &[root]).unwrap();

    // As the threads API sends it: no metadata.
    let mut bare = post("root", "c", 1);
    bare.message = String::new();
    bare.file_ids = vec!["f1".into()];
    bare.reply_count = 4;
    let thread = UserThread {
        id: "root".into(),
        reply_count: 4,
        post: bare,
        ..UserThread::default()
    };
    posts::upsert_threads(conn, "t", &[thread]).unwrap();

    let cached = posts::post(conn, "root").unwrap().unwrap();
    assert_eq!(cached.reply_count, 4);
    assert_eq!(cached.metadata.files.len(), 1);
    assert_eq!(cached.metadata.reactions.len(), 1);
}

/// A `thread_updated` after the user's own reply sends its root with no
/// reply count; the cached root keeps the thread's count, so the channel's
/// "N replies" footer stays.
#[test]
fn a_thread_update_keeps_its_roots_reply_count() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let mut root = post("root", "c", 1);
    root.reply_count = 1;
    posts::insert_posts(conn, &[root]).unwrap();

    let thread = UserThread {
        id: "root".into(),
        reply_count: 2,
        post: post("root", "c", 1),
        ..UserThread::default()
    };
    posts::upsert_threads(conn, "t", &[thread]).unwrap();

    assert_eq!(posts::post(conn, "root").unwrap().unwrap().reply_count, 2);
}

#[test]
fn threads_list_with_unread_replies() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let thread = |id: &str, last: i64, unread: i64| UserThread {
        id: id.into(),
        reply_count: 3,
        last_reply_at: last,
        unread_replies: unread,
        participants: vec![User {
            id: "u2".into(),
            ..User::default()
        }],
        post: post(id, "c", 1),
        ..UserThread::default()
    };
    // Threads count in channels the user is in.
    matty_store::sidebar::upsert_channels(conn, &[channel("c", "t", "O")]).unwrap();
    matty_store::sidebar::upsert_channel_members(conn, &[member("c")]).unwrap();
    posts::upsert_threads(
        conn,
        "t",
        &[
            thread("old", 10, 0),
            thread("new", 30, 2),
            thread("mid", 20, 1),
        ],
    )
    .unwrap();

    let all = posts::threads(conn, "t", false, 10).unwrap();
    let order: Vec<&str> = all.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(order, ["new", "mid", "old"]);
    assert_eq!(all[0].participants, ["u2"]);
    // The root posts are stored too.
    assert!(posts::post(conn, "new").unwrap().is_some());

    let unread = posts::threads(conn, "t", true, 10).unwrap();
    assert_eq!(unread.len(), 2);
    posts::mark_thread_read(conn, "mid", 40, 0, 0).unwrap();
    posts::set_following(conn, "new", false).unwrap();
    assert!(posts::threads(conn, "t", true, 10).unwrap().is_empty());
    assert!(
        posts::threads(conn, "other-team", false, 10)
            .unwrap()
            .is_empty()
    );
}

/// Unread threads the list has not come to are read and deleted like others,
/// and listed once they come with their page.
#[test]
fn unlisted_threads_are_kept_apart_until_their_page_comes() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    matty_store::sidebar::upsert_channels(conn, &[channel("c", "t", "O")]).unwrap();
    matty_store::sidebar::upsert_channel_members(conn, &[member("c")]).unwrap();
    let thread = |id: &str, at: i64| UserThread {
        id: id.into(),
        last_reply_at: at,
        unread_replies: 1,
        unread_mentions: 2,
        post: post(id, "c", at),
        ..UserThread::default()
    };
    let beyond = |limit| {
        let listed = posts::threads(conn, "t", false, limit).unwrap();
        posts::unread_beyond(conn, "t", &listed).unwrap()
    };
    let listed = || -> Vec<String> {
        let threads = posts::threads(conn, "t", false, 10).unwrap();
        threads.into_iter().map(|thread| thread.id).collect()
    };
    let unread = || -> Vec<String> {
        let threads = posts::unread_team_threads(conn, "t").unwrap();
        threads.into_iter().map(|(id, _)| id).collect()
    };
    posts::upsert_threads(conn, "t", &[thread("a", 30)]).unwrap();
    let older = [thread("a", 30), thread("b", 20), thread("c", 10)];
    posts::set_unlisted_threads(conn, "t", &older, true).unwrap();
    assert_eq!((listed(), unread().len()), (vec!["a".to_owned()], 3));
    assert!(posts::post(conn, "b").unwrap().is_none());
    assert_eq!(beyond(10), [("b".to_owned(), 2), ("c".to_owned(), 2)]);

    // An unfollow that the server refuses is undone, and a read one is not
    // listed either.
    posts::set_following(conn, "c", false).unwrap();
    assert_eq!(unread(), ["a", "b"]);
    posts::set_following(conn, "c", true).unwrap();
    assert_eq!((listed(), unread().len()), (vec!["a".to_owned()], 3));
    let mut read = thread("c", 10);
    (read.unread_replies, read.unread_mentions) = (0, 0);
    assert!(posts::update_unlisted_thread(conn, &read).unwrap());
    assert!(!posts::update_unlisted_thread(conn, &thread("a", 30)).unwrap());
    assert_eq!((listed(), unread().len()), (vec!["a".to_owned()], 2));
    // An answer that is not whole takes none away.
    posts::set_unlisted_threads(conn, "t", &[], false).unwrap();
    assert_eq!(unread().len(), 2);

    posts::upsert_threads(conn, "t", &[thread("b", 20)]).unwrap();
    posts::set_unlisted_threads(conn, "t", &[], true).unwrap();
    assert_eq!(listed(), ["a", "b"]);
    assert_eq!((beyond(10), beyond(1)), (vec![], vec![("b".to_owned(), 2)]));
    posts::set_unlisted_threads(conn, "t", &[thread("c", 10)], true).unwrap();
    posts::mark_team_threads_read(conn, "t", 40).unwrap();
    assert!(unread().is_empty());
}

#[test]
fn threads_in_direct_messages_are_in_every_teams_list() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    matty_store::sidebar::upsert_channels(
        conn,
        &[
            channel("town", "t1", "O"),
            channel("ops", "t2", "O"),
            channel("dm", "", "D"),
        ],
    )
    .unwrap();
    matty_store::sidebar::upsert_channel_members(
        conn,
        &[member("town"), member("ops"), member("dm")],
    )
    .unwrap();
    let thread = |id: &str, channel: &str| UserThread {
        id: id.into(),
        last_reply_at: 10,
        unread_replies: 1,
        post: post(id, channel, 1),
        ..UserThread::default()
    };
    // The server lists the direct message's thread under each team; the
    // cache keeps it under whichever came last.
    posts::upsert_threads(conn, "t1", &[thread("in-town", "town")]).unwrap();
    posts::upsert_threads(
        conn,
        "t2",
        &[thread("in-ops", "ops"), thread("direct", "dm")],
    )
    .unwrap();
    let ids = |team: &str| -> Vec<String> {
        let mut ids: Vec<String> = posts::threads(conn, team, false, 10)
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        ids.sort();
        ids
    };
    assert_eq!(ids("t1"), ["direct", "in-town"]);
    assert_eq!(ids("t2"), ["direct", "in-ops"]);
    assert_eq!(
        posts::thread_team(conn, "direct").unwrap().as_deref(),
        Some("")
    );
    assert_eq!(
        posts::thread_team(conn, "in-ops").unwrap().as_deref(),
        Some("t2")
    );

    // Mark all as read in one team reads the direct message's thread too.
    posts::mark_team_threads_read(conn, "t1", 20).unwrap();
    assert!(posts::threads(conn, "t1", true, 10).unwrap().is_empty());
    let unread: Vec<String> = posts::threads(conn, "t2", true, 10)
        .unwrap()
        .into_iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(unread, ["in-ops"]);
}

#[test]
fn an_open_thread_knows_the_user_follows_it() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let mut root = post("root", "c", 1);
    root.reply_count = 1;
    posts::upsert_threads(
        conn,
        "t",
        &[UserThread {
            id: "root".into(),
            reply_count: 1,
            post: root,
            ..UserThread::default()
        }],
    )
    .unwrap();
    posts::insert_posts(conn, &[reply("reply", "root", 2)]).unwrap();
    let following = || posts::thread(conn, "root").unwrap()[0].is_following;
    assert_eq!(following(), Some(true));
    posts::set_following(conn, "root", false).unwrap();
    assert_eq!(following(), Some(false));
}

#[test]
fn cursors_are_kept_and_since_only_moves_forward() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    assert!(posts::cursor(conn, "k").unwrap().is_none());
    posts::set_cursor(conn, "k", "conn-1:42").unwrap();
    assert_eq!(
        posts::cursor(conn, "k").unwrap().as_deref(),
        Some("conn-1:42")
    );

    let key = posts::channel_since_key("c");
    assert_eq!(posts::advance_since(conn, &key, 100).unwrap(), 100);
    assert_eq!(posts::advance_since(conn, &key, 50).unwrap(), 100);
    assert_eq!(posts::advance_since(conn, &key, 150).unwrap(), 150);
    assert_eq!(
        posts::channel_cursors(conn).unwrap(),
        [("c".to_owned(), 150)]
    );
}

/// A root's reply footer (#123): what a collapsed-threads fetch says about
/// its replies is kept, a fetch without it keeps what was known, a live
/// reply moves it, and a followed thread's record wins.
#[test]
fn reply_footers_are_kept_and_follow_live_replies() {
    let mut store = Store::open_in_memory().unwrap();
    let conn = store.conn_mut();
    let user = |id: &str| User {
        id: id.into(),
        ..User::default()
    };
    let root = Post {
        reply_count: 2,
        last_reply_at: 300,
        participants: vec![user("ada"), user("sam")],
        is_following: Some(false),
        ..post("root", "c", 100)
    };
    posts::insert_posts(conn, std::slice::from_ref(&root)).unwrap();
    // The same root from a fetch that leaves the thread fields out.
    posts::insert_posts(
        conn,
        &[Post {
            last_reply_at: 0,
            participants: Vec::new(),
            is_following: None,
            ..root.clone()
        }],
    )
    .unwrap();
    let footer = |conn: &rusqlite::Connection| {
        let posts = posts::posts_window(conn, "c", Window::Latest, 10, true).unwrap();
        let root = posts.into_iter().find(|p| p.id == "root").unwrap();
        let ids: Vec<String> = root.participants.into_iter().map(|u| u.id).collect();
        (root.last_reply_at, ids, root.is_following)
    };
    assert_eq!(
        footer(conn),
        (300, vec!["ada".into(), "sam".into()], Some(false))
    );

    posts::note_reply(conn, "root", "ada", 400).unwrap();
    assert_eq!(
        footer(conn),
        (400, vec!["sam".into(), "ada".into()], Some(false))
    );
    // Not cached: nothing to move.
    posts::note_reply(conn, "gone", "ada", 400).unwrap();

    let thread = UserThread {
        id: "root".into(),
        reply_count: 3,
        last_reply_at: 500,
        participants: vec![user("lena")],
        post: root,
        ..UserThread::default()
    };
    posts::upsert_threads(conn, "t", &[thread]).unwrap();
    assert_eq!(footer(conn), (500, vec!["lena".into()], Some(true)));
}

#[test]
fn clearing_the_outbox_drops_queued_sends_and_their_rows_only() {
    use matty_store::outbox::{self, Outgoing};
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    posts::insert_posts(
        conn,
        &[
            post("sent", "c", 10),
            post("me:1", "c", 20),
            post("me:2", "d", 30),
        ],
    )
    .unwrap();
    posts::upsert_files(conn, &[file("f1", "me:1", 20)]).unwrap();
    for (id, channel) in [("me:1", "c"), ("me:2", "d")] {
        outbox::push(
            conn,
            &Outgoing {
                pending_post_id: id.into(),
                channel_id: channel.into(),
                message: "queued".into(),
                ..Outgoing::default()
            },
        )
        .unwrap();
    }
    assert_eq!(outbox::clear(conn).unwrap(), 2);
    assert!(outbox::channels(conn).unwrap().is_empty());
    assert!(posts::post(conn, "me:1").unwrap().is_none());
    assert!(posts::post(conn, "me:2").unwrap().is_none());
    assert_eq!(count(conn, "files"), 0);
    assert!(posts::post(conn, "sent").unwrap().is_some());
    assert_eq!(outbox::clear(conn).unwrap(), 0);
}

/// Deleting a thread's root takes its sent replies with it, but not one
/// still waiting to go: the server never had it, and its text is nowhere
/// else.
#[test]
fn deleting_a_root_keeps_the_replies_still_in_the_outbox() {
    use matty_store::outbox::{self, Outgoing};
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let reply = |id: &str, at: i64| Post {
        root_id: "root".into(),
        message: "written offline".into(),
        ..post(id, "c", at)
    };
    posts::insert_posts(
        conn,
        &[post("root", "c", 10), reply("sent", 20), reply("me:1", 30)],
    )
    .unwrap();
    posts::upsert_files(conn, &[file("f1", "sent", 20), file("f2", "me:1", 30)]).unwrap();
    outbox::push(
        conn,
        &Outgoing {
            pending_post_id: "me:1".into(),
            channel_id: "c".into(),
            root_id: "root".into(),
            message: "written offline".into(),
            ..Outgoing::default()
        },
    )
    .unwrap();
    assert!(!outbox::get(conn, "me:1").unwrap().unwrap().root_gone);

    posts::mark_deleted(conn, "root", 40).unwrap();
    posts::mark_replies_deleted(conn, "root", 40).unwrap();
    let sent = posts::post(conn, "sent").unwrap().unwrap();
    assert_eq!((sent.delete_at, sent.message.as_str()), (40, ""));
    assert!(sent.metadata.files.is_empty());
    let unsent = posts::thread(conn, "root").unwrap();
    assert_eq!(unsent.len(), 1);
    assert_eq!(unsent[0].message, "written offline");
    assert_eq!(unsent[0].metadata.files.len(), 1);
    assert!(outbox::get(conn, "me:1").unwrap().unwrap().root_gone);
    // Nor does starting the channel over drop it, and a root no longer
    // cached is no thread to go back to either.
    posts::clear_channel(conn, "c").unwrap();
    assert_eq!(posts::thread(conn, "root").unwrap().len(), 1);
    assert!(outbox::get(conn, "me:1").unwrap().unwrap().root_gone);
}

#[test]
fn a_queued_send_keeps_its_priority() {
    use matty_api::models::PostPriority;
    use matty_store::outbox::{self, Outgoing};
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let urgent = PostPriority {
        priority: PostPriority::URGENT.into(),
        requested_ack: true,
        persistent_notifications: false,
    };
    for (id, priority) in [("me:1", Some(urgent.clone())), ("me:2", None)] {
        outbox::push(
            conn,
            &Outgoing {
                pending_post_id: id.into(),
                channel_id: "c".into(),
                priority,
                ..Outgoing::default()
            },
        )
        .unwrap();
    }
    assert_eq!(
        outbox::get(conn, "me:1").unwrap().unwrap().priority,
        Some(urgent)
    );
    assert_eq!(outbox::get(conn, "me:2").unwrap().unwrap().priority, None);
}

#[test]
fn acknowledgements_are_kept_in_the_posts_metadata() {
    use matty_api::models::PostAcknowledgement;
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    posts::insert_posts(conn, &[post("p", "c", 10)]).unwrap();
    let ack = |user: &str, at| PostAcknowledgement {
        user_id: user.into(),
        post_id: "p".into(),
        acknowledged_at: at,
    };
    assert!(posts::set_acknowledgement(conn, &ack("u2", 20), true).unwrap());
    assert!(posts::set_acknowledgement(conn, &ack("u3", 30), true).unwrap());
    // Again for the same person replaces theirs.
    assert!(posts::set_acknowledgement(conn, &ack("u2", 40), true).unwrap());
    let stored = posts::post(conn, "p").unwrap().unwrap();
    assert_eq!(
        stored.metadata.acknowledgements,
        vec![ack("u3", 30), ack("u2", 40)]
    );
    assert!(posts::set_acknowledgement(conn, &ack("u2", 0), false).unwrap());
    let stored = posts::post(conn, "p").unwrap().unwrap();
    assert_eq!(stored.metadata.acknowledgements, vec![ack("u3", 30)]);
    // A post the cache does not hold is left alone.
    let mut elsewhere = ack("u2", 50);
    elsewhere.post_id = "missing".into();
    assert!(!posts::set_acknowledgement(conn, &elsewhere, true).unwrap());
}

#[test]
fn a_shared_channel_post_keeps_where_it_came_from() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let remote = Post {
        remote_id: "r1".into(),
        ..post("a", "c", 10)
    };
    posts::insert_posts(conn, &[remote, post("b", "c", 20)]).unwrap();
    let stored = posts::posts_window(conn, "c", Window::Latest, 10, false).unwrap();
    let remote_ids: Vec<&str> = stored.iter().map(|p| p.remote_id.as_str()).collect();
    assert_eq!(remote_ids, ["r1", ""]);
}

/// A search kept to channels or authors finds what the same search finds
/// when it checks each post itself, newest first.
#[test]
fn find_keeps_to_the_channels_and_authors_it_is_given() {
    use matty_store::posts::Narrow;
    use matty_store::sidebar;

    let mut store = Store::open_in_memory().unwrap();
    let tx = store.write().unwrap();
    let channels = [
        channel("a", "t", "O"),
        channel("b", "t", "O"),
        channel("d", "", "D"),
    ];
    sidebar::upsert_channels(&tx, &channels).unwrap();
    let mut batch = Vec::new();
    for i in 0..60i64 {
        batch.push(Post {
            user_id: format!("u{}", i % 4),
            ..post(
                &format!("p{i:02}"),
                ["a", "b", "d", "gone"][(i % 4) as usize],
                100 + i / 8,
            )
        });
    }
    posts::insert_posts(&tx, &batch).unwrap();
    posts::mark_deleted(&tx, "p08", 500).unwrap();
    tx.commit().unwrap();
    let conn = store.conn();

    let everything = |keep: &dyn Fn(&posts::Scanned<'_>) -> bool| -> Vec<String> {
        let found = posts::find(conn, Some("t"), Narrow::default(), 0, 100, |post| {
            keep(post)
        });
        found.unwrap().into_iter().map(|post| post.id).collect()
    };
    let narrowed = |channels: &[&str], authors: &[&str]| -> Vec<String> {
        let narrow = Narrow {
            channels,
            authors,
            rows: None,
        };
        let found = posts::find(conn, Some("t"), narrow, 0, 100, |_| true);
        found.unwrap().into_iter().map(|post| post.id).collect()
    };
    for (channels, authors) in [
        (&["a"][..], &[][..]),
        (&["a", "d"], &[]),
        (&[], &["u1"]),
        (&[], &["u0", "u2"]),
        (&["a", "b"], &["u1", "u2"]),
        (&["d"], &["u2"]),
        // A channel the user left has no posts to find.
        (&["gone"], &[]),
        (&["nowhere"], &["nobody"]),
    ] {
        let want = everything(&|post| {
            (channels.is_empty() || channels.contains(&post.channel_id))
                && (authors.is_empty() || authors.contains(&post.user_id))
        });
        assert_eq!(
            narrowed(channels, authors),
            want,
            "{channels:?} {authors:?}"
        );
    }
    // Two posts share each millisecond: narrowed or not, they come in the
    // same order, so a page holds the same posts.
    let all = everything(&|_| true);
    for channels in [&["a"][..], &["a", "b"], &["a", "b", "d"]] {
        let kept: Vec<_> = all
            .iter()
            .filter(|id| narrowed(channels, &[]).contains(id))
            .collect();
        assert_eq!(narrowed(channels, &[]).iter().collect::<Vec<_>>(), kept);
    }
    // Something was there to find, and the deleted post is not among it.
    let in_a = narrowed(&["a"], &[]);
    assert_eq!(in_a.len(), 14);
    assert!(!in_a.contains(&"p08".to_owned()));
    // A page of a narrowed search starts where the one before ended.
    let narrow = Narrow {
        channels: &["a"],
        authors: &[],
        rows: None,
    };
    let page = posts::find(conn, Some("t"), narrow, 5, 3, |_| true).unwrap();
    assert_eq!(
        ids(&page),
        in_a[5..8].iter().map(String::as_str).collect::<Vec<_>>()
    );
}

/// A thread read from one reply on is the whole thread without the replies
/// before that one: the root stays, deleted replies stay out, and replies
/// made in the same millisecond are told apart by id.
#[test]
fn a_thread_read_from_a_reply_on_is_the_end_of_the_whole_thread() {
    let mut store = Store::open_in_memory().unwrap();
    let tx = store.write().unwrap();
    let mut batch = vec![Post {
        reply_count: 40,
        ..post("root", "c", 10)
    }];
    for i in 0..40i64 {
        batch.push(Post {
            metadata: PostMetadata {
                reactions: vec![reaction(&format!("r{i:02}"), "u2", "+1", 1)],
                ..PostMetadata::default()
            },
            ..reply(&format!("r{i:02}"), "root", 100 + i / 3)
        });
    }
    batch.push(reply("other", "elsewhere", 105));
    posts::insert_posts(&tx, &batch).unwrap();
    posts::mark_deleted(&tx, "r30", 900).unwrap();
    tx.commit().unwrap();
    let conn = store.conn();

    let whole = posts::thread(conn, "root").unwrap();
    assert_eq!(whole.len(), 40);
    for (at, id) in [
        (0, ""),
        (104, "r13"),
        (104, "r14"),
        (110, "r30"),
        (113, "r39"),
        (999, ""),
    ] {
        let want: Vec<&Post> = whole
            .iter()
            .filter(|post| post.id == "root" || (post.create_at, post.id.as_str()) >= (at, id))
            .collect();
        let since = posts::thread_since(conn, "root", at, id).unwrap();
        assert_eq!(since.iter().collect::<Vec<_>>(), want, "from {at} {id}");
    }
    // Without its root cached, the replies that are.
    posts::remove_post(conn, "root").unwrap();
    let since = posts::thread_since(conn, "root", 112, "r36").unwrap();
    assert_eq!(ids(&since), ["r36", "r37", "r38", "r39"]);
}

/// "More than this many" agrees with counting them all, deleted posts and
/// replies left out as the channel view leaves them.
#[test]
fn has_more_than_agrees_with_the_count() {
    let mut store = Store::open_in_memory().unwrap();
    let tx = store.write().unwrap();
    let mut batch: Vec<Post> = (0..9).map(|i| post(&format!("p{i}"), "c", i)).collect();
    batch.extend((0..4).map(|i| reply(&format!("r{i}"), "p0", 20 + i)));
    posts::insert_posts(&tx, &batch).unwrap();
    posts::mark_deleted(&tx, "p3", 50).unwrap();
    tx.commit().unwrap();
    let conn = store.conn();
    for roots_only in [false, true] {
        let count = posts::count_after(conn, "c", i64::MIN, roots_only).unwrap();
        assert_eq!(count, if roots_only { 8 } else { 12 });
        for shown in 0..15 {
            let more = posts::has_more_than(conn, "c", shown, roots_only).unwrap();
            assert_eq!(
                more,
                count > shown,
                "{shown} shown, roots only: {roots_only}"
            );
        }
    }
    assert!(!posts::has_more_than(conn, "empty", 0, false).unwrap());
}
