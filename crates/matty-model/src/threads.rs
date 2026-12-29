//! The threads the user follows.

/// A followed thread as the Threads view lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadSummary {
    /// The root post's id.
    pub id: String,
    /// The root post's channel.
    pub channel_id: String,
    /// Replies in the thread.
    pub reply_count: i64,
    /// When the last reply arrived.
    pub last_reply_at: i64,
    /// When the user last read it.
    pub last_viewed_at: i64,
    /// Replies since then.
    pub unread_replies: i64,
    /// Mentions of the user in them.
    pub unread_mentions: i64,
    /// Ids of people who replied.
    pub participants: Vec<String>,
}
