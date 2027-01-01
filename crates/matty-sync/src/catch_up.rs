//! Which cached channels have all their news, after events were missed.
//!
//! A channel's `since` cursor says where its catch-up starts. It stands
//! still from the moment events are missed until the channel has caught up,
//! so a channel left alone, a request that failed, a quit or a crash needs
//! no other mark: a new session trusts no channel, and asks from the cursor.

use std::collections::HashMap;

/// A channel that missed events catches up when it opens, but after this
/// many events at the latest. They come again with what it missed, and the
/// server sends no more than [`crate::load::SINCE_LIMIT`] posts at once.
const CATCH_UP_EVERY: usize = 100;

/// A channel since events were last missed.
#[derive(Debug, Default)]
struct Channel {
    /// Has what it missed: from here on, live events are all its news.
    caught_up: bool,
    /// Its catch-up is on its way.
    asked: bool,
    /// What is on its way is its first page, which needs no catch-up after it.
    first: bool,
    /// The live events that came before it caught up.
    events: usize,
}

/// The channels that caught up, or are about to.
#[derive(Debug, Default)]
pub(crate) struct CatchUps {
    channels: HashMap<String, Channel>,
    /// How many times events were missed. An answer to a request made
    /// before the last of them does not cover it.
    pub(crate) gap: u64,
}

impl CatchUps {
    /// Events were missed: every channel is behind.
    pub(crate) fn missed(&mut self) {
        self.channels.clear();
        self.gap += 1;
    }

    pub(crate) fn caught_up(&self, channel_id: &str) -> bool {
        self.channels.get(channel_id).is_some_and(|c| c.caught_up)
    }

    /// Whether to ask what the channel missed. The caller then does.
    pub(crate) fn ask(&mut self, channel_id: &str) -> bool {
        let channel = self.channels.entry(channel_id.to_owned()).or_default();
        !channel.caught_up && !std::mem::replace(&mut channel.asked, true)
    }

    /// The first page of a channel the cache never held is asked for.
    pub(crate) fn ask_first(&mut self, channel_id: &str) {
        let channel = self.channels.entry(channel_id.to_owned()).or_default();
        channel.asked = true;
        channel.first = true;
    }

    /// Whether the channel's first page is on its way, and nothing was missed
    /// since it was asked for.
    pub(crate) fn first(&self, channel_id: &str) -> bool {
        self.channels.get(channel_id).is_some_and(|c| c.first)
    }

    /// Whether the channel's catch-up, or its first page, is on its way.
    pub(crate) fn asked(&self, channel_id: &str) -> bool {
        self.channels.get(channel_id).is_some_and(|c| c.asked)
    }

    /// The channel's request failed, so the next one may go.
    pub(crate) fn failed(&mut self, channel_id: &str) {
        if let Some(channel) = self.channels.get_mut(channel_id) {
            channel.asked = false;
            channel.first = false;
        }
    }

    /// The channel has everything up to an answer to a request made at `gap`.
    pub(crate) fn answered(&mut self, channel_id: &str, gap: u64) {
        if gap == self.gap {
            let channel = self.channels.entry(channel_id.to_owned()).or_default();
            channel.caught_up = true;
            channel.first = false;
        }
    }

    /// A page replaced the channel's posts, and with them what live events
    /// brought since. Returns whether any did, so that it must ask again.
    pub(crate) fn replaced(&mut self, channel_id: &str, gap: u64) -> bool {
        let events = self.channels.get(channel_id).map_or(0, |c| c.events);
        if events == 0 {
            self.answered(channel_id, gap);
        } else {
            self.channels.remove(channel_id);
        }
        events > 0
    }

    /// A live event came to a channel that is behind. Returns whether it is
    /// time to catch up; `spread` differs between users, so that those in a
    /// busy channel do not all ask at the same post.
    pub(crate) fn event(&mut self, channel_id: &str, spread: usize) -> bool {
        let channel = self.channels.entry(channel_id.to_owned()).or_default();
        channel.events += 1;
        (channel.events + spread).is_multiple_of(CATCH_UP_EVERY)
    }
}
