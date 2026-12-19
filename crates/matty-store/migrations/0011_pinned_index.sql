-- Partial index matching posts::pinned verbatim (is_pinned != 0 AND delete_at = 0).
CREATE INDEX posts_pinned ON posts (channel_id) WHERE is_pinned != 0 AND delete_at = 0;
