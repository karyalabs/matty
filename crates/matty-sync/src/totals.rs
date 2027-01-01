//! A channel's message count, from the server's answers and the events
//! between them. An answer and an event can cross: the answer may already
//! hold a post whose event comes later, or not yet one whose event came
//! first. The server moves a channel's last post time together with its
//! count, so that time says which posts an answer holds.

use std::collections::HashMap;
use std::time::Duration;

use matty_api::models::Channel;
use matty_store::{StoreError, sidebar};
use rusqlite::Connection;
use web_time::Instant;

/// How long an answer may be on its way.
const CROSSING: Duration = Duration::from_secs(60);

/// How much later than an answer that holds its post an event may come.
const LATE: Duration = Duration::from_secs(10);

/// A post that an event brought.
struct Arrived {
    at: Instant,
    create_at: i64,
    is_root: bool,
}

/// What came of each channel's posts.
#[derive(Default)]
pub(crate) struct Totals {
    /// The newest last post time the server answered, and when. Only for a
    /// while: a post can also be given an old time on purpose.
    answered: HashMap<String, (i64, Instant)>,
    /// The posts that count and that an answer still on its way may miss.
    arrived: HashMap<String, Vec<Arrived>>,
}

impl Totals {
    /// An event brought a post that counts. Whether the count already has it,
    /// from an answer.
    pub(crate) fn arrived(&mut self, channel_id: &str, create_at: i64, is_root: bool) -> bool {
        if self
            .answered
            .get(channel_id)
            .is_some_and(|(last, at)| create_at <= *last && at.elapsed() < LATE)
        {
            return true;
        }
        let posts = self.arrived.entry(channel_id.to_owned()).or_default();
        posts.retain(|post| post.at.elapsed() < CROSSING);
        posts.push(Arrived {
            at: Instant::now(),
            create_at,
            is_root,
        });
        false
    }

    /// Adds to the server's answer about a channel the posts it is too old
    /// to hold.
    pub(crate) fn complete(
        &mut self,
        conn: &Connection,
        channel: &mut Channel,
    ) -> Result<(), StoreError> {
        let held = channel.last_post_at;
        let cached = sidebar::channel(conn, &channel.id)?;
        // The store keeps a newer channel, and its counts with it.
        let taken = cached
            .as_ref()
            .is_none_or(|cached| channel.update_at >= cached.update_at);
        let newest = self.answered.get(&channel.id).map_or(0, |(last, _)| *last);
        // An answer without a time says nothing about a post.
        if taken && held > 0 && held >= newest {
            self.answered
                .insert(channel.id.clone(), (held, Instant::now()));
        }
        if let Some(posts) = self.arrived.get_mut(&channel.id) {
            posts.retain(|post| !taken || post.create_at > held);
            for post in &*posts {
                channel.total_msg_count += 1;
                channel.total_msg_count_root += i64::from(post.is_root);
            }
        }
        // Posts from longer ago, which the server's own cache can miss.
        if let Some(cached) = cached
            && cached.last_post_at > held
        {
            channel.total_msg_count = channel.total_msg_count.max(cached.total_msg_count);
            channel.total_msg_count_root = channel
                .total_msg_count_root
                .max(cached.total_msg_count_root);
            channel.last_post_at = cached.last_post_at;
        }
        Ok(())
    }
}
