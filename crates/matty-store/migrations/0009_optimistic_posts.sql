-- Reconcile an incoming post against local echoes in send order. Acknowledged
-- posts can still carry a pending id, but it no longer equals their id.
CREATE INDEX posts_optimistic ON posts (channel_id, create_at) WHERE id = pending_post_id;
