-- Performance indexes for hot-path lookups and joins (#784):
-- - threads_channel: avoids O(channels * threads) scans in sidebar joins.
-- - threads_unread: partial index covering unread followed threads by team/channel.
-- - posts_live_create: newest-first scan of live posts for offline search/mentions.
-- - users_username_nocase: matches COLLATE NOCASE lookup in user_by_username.
-- - files_channel: avoids full table scans when clearing/evicting a channel's files.
CREATE INDEX threads_channel ON threads (channel_id);
CREATE INDEX threads_unread ON threads (team_id, channel_id)
    WHERE is_following = 1 AND delete_at = 0 AND (unread_replies > 0 OR unread_mentions > 0);
CREATE INDEX posts_live_create ON posts (create_at DESC) WHERE delete_at = 0;
CREATE INDEX users_username_nocase ON users (username COLLATE NOCASE);
CREATE INDEX files_channel ON files (channel_id);
