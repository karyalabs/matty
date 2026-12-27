//! Mentions in muted channels. The server's mention count mixes the user's
//! own mentions (`@username`, their first name, their keywords) with
//! `@channel`, `@all` and `@here`, which it counts in a muted channel only
//! when the user turned "Ignore mentions for @channel, @here and @all" off
//! there. The badge counts the first kind and, unless the user asks for
//! them, not the second; this tells them apart by reading the unread posts
//! Matty has cached.
//!
//! Only what is surely channel-wide is set apart: a mention the cached posts
//! cannot explain (a post not cached yet, a group mention, a direct
//! message) keeps counting, and the unread posts are fetched once so the
//! next count can explain it. Fetched posts are only read here: they never
//! reach the transcript's store, where a late answer could bring back the
//! text of a post edited or deleted since.

use std::collections::{HashMap, HashSet};

use matty_api::models::{Post, User};
use matty_model::sidebar::UnreadMode;
use matty_notify::MentionKeys;
use matty_store::sidebar::MutedMentions;
use matty_store::{StoreError, posts};
use rusqlite::Connection;

/// How many unread posts per muted channel are read, and fetched when the
/// cache lacks them.
pub(crate) const UNREAD_POSTS: usize = 60;

/// What the muted channels' mentions are made of.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Split {
    /// Channel id to its team and the mentions only `@channel`, `@all` or
    /// `@here` made.
    pub(crate) wide: HashMap<String, (String, i64)>,
    /// Muted channels whose mentions the cached posts do not all explain,
    /// with their read time and count: their unread posts are worth a fetch.
    pub(crate) unexplained: Vec<(String, i64, i64)>,
    /// Every muted channel with unread mentions.
    pub(crate) channels: HashSet<String>,
}

impl Split {
    /// The channel-wide mentions in `channel_id`.
    pub(crate) fn wide_in(&self, channel_id: &str) -> i64 {
        self.wide.get(channel_id).map_or(0, |(_, wide)| *wide)
    }

    /// The channel-wide mentions in `team_id`'s channels.
    pub(crate) fn wide_in_team(&self, team_id: &str) -> i64 {
        self.wide
            .values()
            .filter(|(team, _)| team == team_id)
            .map(|(_, wide)| wide)
            .sum()
    }
}

/// Splits the mentions in `channels`, every muted one of `me`'s with some,
/// reading the cached posts and, for those the cache lacks, the ones
/// `fetched`.
pub(crate) fn split(
    conn: &Connection,
    me: &User,
    mode: UnreadMode,
    channels: Vec<MutedMentions>,
    fetched: &HashMap<String, Vec<Post>>,
) -> Result<Split, StoreError> {
    let keys = MentionKeys::from_props(&me.username, &me.first_name, &me.notify_props);
    let roots_only = mode == UnreadMode::CollapsedThreads;
    let mut split = Split::default();
    for channel in channels {
        let mut messages = posts::unread_messages(
            conn,
            &channel.channel_id,
            &me.id,
            channel.last_viewed_at,
            roots_only,
            UNREAD_POSTS,
        )?;
        // The store's copy, edited or deleted, wins over a fetched one.
        let candidates: Vec<&Post> = fetched
            .get(&channel.channel_id)
            .into_iter()
            .flatten()
            .filter(|post| {
                post.create_at > channel.last_viewed_at
                    && post.user_id != me.id
                    && post.delete_at == 0
                    && (!roots_only || post.root_id.is_empty())
            })
            .collect();
        if !candidates.is_empty() {
            let ids: Vec<&str> = candidates.iter().map(|post| post.id.as_str()).collect();
            let existing = posts::existing_ids(conn, &ids)?;
            for post in candidates {
                if !existing.contains(post.id.as_str()) {
                    messages.push(post.message.clone());
                }
            }
        }
        split.channels.insert(channel.channel_id.clone());
        let (wide, explained) = classify(&keys, &channel, &messages);
        if wide > 0 {
            split
                .wide
                .insert(channel.channel_id.clone(), (channel.team_id.clone(), wide));
        }
        if explained < channel.mentions {
            split
                .unexplained
                .push((channel.channel_id, channel.last_viewed_at, channel.mentions));
        }
    }
    Ok(split)
}

/// Of `channel`'s mentions, how many only `@channel`, `@all` or `@here`
/// made, and how many the unread `messages` explain at all.
fn classify(keys: &MentionKeys, channel: &MutedMentions, messages: &[String]) -> (i64, i64) {
    // The server's rule: in a muted channel, "default" ignores them too.
    let ignored = matches!(
        channel
            .notify_props
            .get("ignore_channel_mentions")
            .map(String::as_str),
        Some("on" | "default")
    );
    let counted_wide = keys.channel_wide && !ignored;
    let mut wide = 0;
    let mut explained = 0;
    for message in messages {
        let own = keys.mentioned(message);
        let channel_wide = counted_wide && keys.channel_mentioned(message);
        if own || channel_wide {
            explained += 1;
        }
        if channel_wide && !own {
            wide += 1;
        }
    }
    (wide.min(channel.mentions), explained)
}

/// The channels in `split` worth fetching the unread posts of: each once
/// for a given read time and count, so a mention no post explains (a group
/// mention, a direct message) asks only once.
pub(crate) fn to_fetch(split: &Split, tried: &mut HashSet<(String, i64, i64)>) -> Vec<String> {
    split
        .unexplained
        .iter()
        .filter(|key| tried.insert((*key).clone()))
        .map(|(channel_id, _, _)| channel_id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> MentionKeys {
        MentionKeys {
            channel_wide: true,
            ..MentionKeys::username("arya")
        }
    }

    fn muted(mentions: i64, ignore: &str) -> MutedMentions {
        MutedMentions {
            channel_id: "c1".into(),
            mentions,
            notify_props: HashMap::from([
                ("mark_unread".to_owned(), "mention".to_owned()),
                ("ignore_channel_mentions".to_owned(), ignore.to_owned()),
            ]),
            ..MutedMentions::default()
        }
    }

    fn texts(messages: &[&str]) -> Vec<String> {
        messages.iter().map(|text| (*text).to_owned()).collect()
    }

    #[test]
    fn channel_wide_mentions_are_set_apart_from_the_users_own() {
        let messages = texts(&["@here standup", "@channel and @arya", "lunch?"]);
        // @here alone is channel-wide; naming the user as well is theirs.
        assert_eq!(classify(&keys(), &muted(2, "off"), &messages), (1, 2));
    }

    #[test]
    fn channel_wide_mentions_the_server_ignored_are_not_subtracted() {
        // Muted with the default setting, the server never counted @here,
        // so the one mention is the user's own, whatever the posts say.
        let messages = texts(&["@here standup"]);
        assert_eq!(classify(&keys(), &muted(1, "default"), &messages), (0, 0));
        assert_eq!(classify(&keys(), &muted(1, "on"), &messages), (0, 0));
    }

    #[test]
    fn never_more_than_the_server_counted() {
        let messages = texts(&["@all one", "@all two"]);
        assert_eq!(classify(&keys(), &muted(1, "off"), &messages), (1, 2));
    }

    #[test]
    fn an_unexplained_mention_is_fetched_once() {
        let split = Split {
            unexplained: vec![("c1".into(), 50, 1)],
            ..Split::default()
        };
        let mut tried = HashSet::new();
        assert_eq!(to_fetch(&split, &mut tried), ["c1"]);
        assert!(to_fetch(&split, &mut tried).is_empty());
        let newer = Split {
            unexplained: vec![("c1".into(), 50, 2)],
            ..Split::default()
        };
        assert_eq!(to_fetch(&newer, &mut tried), ["c1"]);
    }
}
