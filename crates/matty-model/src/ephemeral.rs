//! Ephemeral messages (#211): what an integration answers only this user.
//! The server never stores them, so the apps keep them in memory and show
//! them among the others.

use std::sync::Arc;

use matty_api::models::Post;

/// The post type of an ephemeral message.
pub const EPHEMERAL: &str = "system_ephemeral";

/// Whether `post` is an ephemeral message.
pub fn is_ephemeral(post: &Post) -> bool {
    post.kind == EPHEMERAL
}

/// `posts` with the ephemeral messages for `channel_id` among them, by
/// time; `None` when there are none, so the caller keeps its own slice.
pub fn with_ephemeral(
    posts: Option<&[Post]>,
    ephemeral: &[Post],
    channel_id: &str,
) -> Option<Vec<Post>> {
    let posts = posts?;
    let mine: Vec<&Post> = ephemeral
        .iter()
        .filter(|post| post.channel_id == channel_id)
        .collect();
    if mine.is_empty() {
        return None;
    }
    let mut merged: Vec<Post> = posts.to_vec();
    merged.extend(mine.into_iter().cloned());
    merged.sort_by_key(|post| post.create_at);
    Some(merged)
}

/// A thread's posts, root first, with the ephemeral replies under its root
/// among them by time: with collapsed reply threads on, the channel leaves
/// them out, so the thread is where they show.
pub fn with_thread_ephemeral(posts: &Arc<[Post]>, ephemeral: &[Post]) -> Arc<[Post]> {
    let Some(root) = posts.first() else {
        return posts.clone();
    };
    let replies: Vec<&Post> = ephemeral
        .iter()
        .filter(|post| post.root_id == root.id && !posts.iter().any(|kept| kept.id == post.id))
        .collect();
    if replies.is_empty() {
        return posts.clone();
    }
    let mut merged: Vec<Post> = posts[1..].to_vec();
    merged.extend(replies.into_iter().cloned());
    merged.sort_by_key(|post| post.create_at);
    std::iter::once(root.clone()).chain(merged).collect()
}

/// Keeps the ephemeral messages up to date with one from the server: a new
/// or changed one replaces any with its id, and a removed one (`delete_at`
/// set) goes. Returns whether anything changed.
pub fn take_ephemeral(ephemeral: &mut Vec<Post>, post: &Post) -> bool {
    let before = ephemeral.len();
    ephemeral.retain(|kept| kept.id != post.id);
    if post.delete_at == 0 {
        let mut post = post.clone();
        // The server does not always stamp one; it shows now.
        if post.create_at == 0 {
            post.create_at = jiff::Timestamp::now().as_millisecond();
        }
        ephemeral.push(post);
        return true;
    }
    ephemeral.len() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ephemeral(id: &str, channel: &str, at: i64) -> Post {
        Post {
            id: id.into(),
            channel_id: channel.into(),
            create_at: at,
            kind: EPHEMERAL.into(),
            ..Post::default()
        }
    }

    #[test]
    fn ephemeral_messages_join_their_channel_by_time() {
        let posts = [
            Post {
                id: "a".into(),
                channel_id: "c1".into(),
                create_at: 10,
                ..Post::default()
            },
            Post {
                id: "b".into(),
                channel_id: "c1".into(),
                create_at: 30,
                ..Post::default()
            },
        ];
        let kept = [ephemeral("e1", "c1", 20), ephemeral("e2", "c2", 25)];
        let merged = with_ephemeral(Some(&posts), &kept, "c1").unwrap();
        let ids: Vec<&str> = merged.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["a", "e1", "b"]);
        assert!(with_ephemeral(Some(&posts), &kept, "c3").is_none());
        assert!(with_ephemeral(None, &kept, "c1").is_none(), "still loading");
    }

    /// With collapsed reply threads on, an ephemeral reply shows in its
    /// thread, by time, and in no other.
    #[test]
    fn ephemeral_replies_join_their_thread() {
        let post = |id: &str, root: &str, at: i64| Post {
            id: id.into(),
            channel_id: "c1".into(),
            root_id: root.into(),
            create_at: at,
            ..Post::default()
        };
        let thread: Arc<[Post]> = vec![
            post("root", "", 1),
            post("r1", "root", 10),
            post("r2", "root", 30),
        ]
        .into();
        let reply = Post {
            kind: EPHEMERAL.into(),
            ..post("e1", "root", 20)
        };
        let elsewhere = Post {
            kind: EPHEMERAL.into(),
            ..post("e2", "other", 25)
        };
        let merged = with_thread_ephemeral(&thread, &[reply, elsewhere.clone()]);
        let ids: Vec<&str> = merged.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["root", "r1", "e1", "r2"]);
        let alone = with_thread_ephemeral(&thread, &[elsewhere]);
        assert!(Arc::ptr_eq(&alone, &thread), "nothing to add");
    }

    #[test]
    fn ephemeral_messages_are_replaced_and_removed() {
        let mut kept = Vec::new();
        assert!(take_ephemeral(&mut kept, &ephemeral("e1", "c1", 20)));
        let mut changed = ephemeral("e1", "c1", 20);
        changed.message = "Done".into();
        assert!(take_ephemeral(&mut kept, &changed));
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].message, "Done");
        let mut gone = ephemeral("e1", "c1", 20);
        gone.delete_at = 99;
        assert!(take_ephemeral(&mut kept, &gone));
        assert!(kept.is_empty());
        assert!(!take_ephemeral(&mut kept, &gone), "nothing left to remove");
    }
}
