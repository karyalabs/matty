//! The open channel's "New messages" line for what the user missed while
//! the channel was open: messages that came while the window was behind
//! another or something covered the channel, or while Matty was closed,
//! asleep or offline.

use matty_api::models::Post as ServerPost;

use super::Live;

/// What the user has had in front of them of the open channel.
#[derive(Default)]
pub(super) struct Sight {
    /// When the newest message they have seen was sent; `None` until the
    /// channel's first posts come.
    to: Option<i64>,
    /// The messages after it that came over the live connection, by id, and
    /// whether the channel was in front of the user as they did.
    came: std::collections::HashMap<String, bool>,
    /// The line is there for missed messages, not from opening the channel.
    pub(super) line: bool,
}

/// Where the "New messages" line goes in a channel already on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewLine {
    /// The first message under it.
    pub post: gpui_kit::SharedString,
    /// The messages under it came all at once, after a time without a
    /// connection: a reader at the end goes to the line, as when a channel
    /// opens. Messages that come one by one scroll past as usual.
    pub jump: bool,
}

/// Whether the server knows `post`, whose time is the server's then.
fn sent(post: &ServerPost) -> bool {
    post.id != post.pending_post_id
}

impl Live {
    /// Notes a message that came over the live connection, and whether the
    /// open channel was `in_sight` as it did.
    pub(super) fn came(&mut self, post: &ServerPost, in_sight: bool) {
        if self.is_open(&post.channel_id) {
            self.view.sight.came.insert(post.id.clone(), in_sight);
        }
    }

    /// The user sees the open channel's newest message.
    pub fn saw_newest(&mut self) {
        let newest = self.view.posts.as_deref().and_then(newest);
        self.see_to(newest);
    }

    /// The open channel is unread after `at` again.
    pub(super) fn unread_after_mark(&mut self, at: i64) {
        self.see_to(Some(at));
        self.view.sight.line = false;
    }

    fn see_to(&mut self, at: Option<i64>) {
        if at.is_some() {
            self.view.sight.to = at;
            self.view.sight.came.clear();
        }
    }

    /// Takes the open channel's latest posts. Puts the line above the first
    /// one the user missed, where it stays until they have seen them and
    /// miss others; whether to go there, if it moved ([`NewLine::jump`]).
    pub(super) fn find_missed(&mut self, posts: &[ServerPost]) -> Option<bool> {
        let newest = newest(posts);
        let Some(seen_to) = self.view.sight.to else {
            let read = self.view.viewed_before.max(newest);
            self.view.sight.to = self.view.unread_since.or(read);
            return None;
        };
        // Whoever wrote had read what came before, here or on another device.
        let mine = posts
            .iter()
            .filter(|post| sent(post) && post.user_id == self.me.0);
        let seen_to = mine
            .map(|post| post.create_at)
            .fold(seen_to, std::cmp::Ord::max);
        let sight = &self.view.sight;
        let mut missed = posts
            .iter()
            .filter(|post| {
                sent(post)
                    && post.create_at > seen_to
                    && post.user_id != self.me.0
                    && !post.kind.starts_with("system_")
                    && sight.came.get(&post.id) != Some(&true)
            })
            .peekable();
        if missed.peek().is_none() {
            // The messages the line was for are deleted: it is not for the
            // next ones, which the user sees.
            if sight.line
                && let Some(since) = self.view.unread_since
                && !posts.iter().any(|post| {
                    post.user_id != self.me.0 && (since + 1..=seen_to).contains(&post.create_at)
                })
            {
                self.view.unread_since = None;
                self.view.sight.line = false;
            }
            self.see_to(newest.max(Some(seen_to)));
            return None;
        }
        if self.view.unread_since == Some(seen_to) {
            return None;
        }
        let at_once = missed.all(|post| !sight.came.contains_key(&post.id));
        self.view.unread_since = Some(seen_to);
        self.view.sight.line = true;
        Some(at_once)
    }
}

/// When the newest of `posts` the server knows was sent.
fn newest(posts: &[ServerPost]) -> Option<i64> {
    let sent = posts.iter().filter(|post| sent(post));
    sent.map(|post| post.create_at).max()
}

#[cfg(test)]
mod tests {
    use matty_sync::ChangeSet;

    use super::super::tests::{arrived, change, channel, live, section, written};
    use super::super::{ChannelUpdate, Live, Update};
    use super::{NewLine, ServerPost};
    use crate::sidebar::{ChannelKind, ChannelRow};

    fn post(id: &str, user: &str, at: i64) -> ServerPost {
        ServerPost {
            create_at: at,
            ..written(id, "c1", user, id)
        }
    }

    /// The channel c1, read up to 20, with its stored posts on screen.
    fn reading(posts: &[ServerPost]) -> Live {
        let mut live = live();
        live.apply(&change::unreads(&["t1"]));
        let mut town = channel("c1", "O", 0, 0);
        town.last_viewed_at = 20;
        live.apply(&change::sidebar("t1", [section("c", vec![town])]));
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        live.apply(&change::posts("c1", posts.to_vec()));
        live
    }

    /// `post` comes over the live connection, then the channel's posts.
    fn comes(live: &mut Live, posts: &mut Vec<ServerPost>, new: ServerPost, seen: bool) -> Update {
        let change = ChangeSet::Arrived(std::sync::Arc::new(arrived(new.clone(), "town")));
        live.apply_seeing(&change, None, seen);
        posts.push(new);
        live.apply(&change::posts("c1", posts.clone()))
    }

    fn line(update: &Update) -> Option<(&str, bool)> {
        assert!(!matches!(update.channel, Some(ChannelUpdate::Replace(_))));
        let NewLine { post, jump } = update.new_line.as_ref()?;
        Some((post.as_ref(), *jump))
    }

    /// Messages that come while nobody looks get the line once; it stays
    /// while they are read, and moves down with the next ones missed.
    #[test]
    fn messages_that_come_while_away_get_the_new_messages_line() {
        let mut posts = vec![post("a", "bob", 10), post("b", "bob", 20)];
        let mut live = reading(&posts);
        let live = &mut live;
        let update = comes(live, &mut posts, post("seen", "bob", 30), true);
        assert_eq!(line(&update), None);
        let update = comes(live, &mut posts, post("mine", "me", 40), false);
        assert_eq!(line(&update), None, "the user's own is not news");
        let update = comes(live, &mut posts, post("c", "bob", 50), false);
        assert_eq!(line(&update), Some(("c", false)));
        let update = comes(live, &mut posts, post("d", "bob", 60), false);
        assert_eq!(line(&update), None, "it keeps its place");

        live.saw_newest();
        let update = comes(live, &mut posts, post("e", "bob", 70), true);
        assert_eq!(line(&update), None);
        assert_eq!(live.channel_model().unwrap().first_unread, Some(4));
        let update = comes(live, &mut posts, post("f", "bob", 80), false);
        assert_eq!(line(&update), Some(("f", false)));
    }

    /// What was posted while Matty was closed, asleep or offline comes with
    /// the channel's posts alone, and the reader goes to its start.
    #[test]
    fn messages_from_before_the_connection_came_back_get_the_line() {
        let mut posts = vec![post("a", "bob", 10), post("b", "bob", 20)];
        let mut live = reading(&posts);
        posts.extend([post("c", "bob", 50), post("d", "ada", 60)]);
        let update = live.apply(&change::posts("c1", posts.clone()));
        assert_eq!(line(&update), Some(("c", true)));
        // More come before the user has reached the end.
        let update = comes(&mut live, &mut posts, post("e", "bob", 70), true);
        assert_eq!(line(&update), None);
        assert_eq!(live.channel_model().unwrap().first_unread, Some(2));
    }

    /// Read and answered on another device meanwhile: only what came after
    /// the answer is new.
    #[test]
    fn an_answer_from_another_device_reads_what_came_before() {
        let mut posts = vec![post("a", "bob", 10), post("b", "bob", 20)];
        let mut live = reading(&posts);
        posts.extend([post("c", "bob", 50), post("mine", "me", 60)]);
        let update = live.apply(&change::posts("c1", posts.clone()));
        assert_eq!(line(&update), None);
        let update = comes(&mut live, &mut posts, post("d", "bob", 70), false);
        assert_eq!(line(&update), Some(("d", false)));
    }

    /// The line goes with the messages it was for.
    #[test]
    fn a_deleted_message_takes_its_line_with_it() {
        let mut posts = vec![post("a", "bob", 10), post("b", "bob", 20)];
        let mut live = reading(&posts);
        let update = comes(&mut live, &mut posts, post("c", "bob", 50), false);
        assert_eq!(line(&update), Some(("c", false)));
        posts.pop();
        live.apply(&change::posts("c1", posts.clone()));
        let update = comes(&mut live, &mut posts, post("d", "bob", 60), true);
        assert_eq!(line(&update), None);
        assert_eq!(live.channel_model().unwrap().first_unread, None);
    }

    /// An older page, an edit and someone joining miss nobody anything.
    #[test]
    fn nothing_missed_draws_no_line() {
        let mut posts = vec![post("a", "bob", 10), post("b", "bob", 20)];
        let mut live = reading(&posts);
        posts.insert(0, post("older", "bob", 5));
        posts[1].message = "edited".into();
        posts.push(ServerPost {
            kind: "system_join_channel".into(),
            ..post("joined", "ada", 30)
        });
        let update = live.apply(&change::posts("c1", posts.clone()));
        assert_eq!(line(&update), None);
        assert!(update.channel.is_some());
    }
}
