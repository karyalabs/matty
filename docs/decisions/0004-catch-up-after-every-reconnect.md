# 0004: Every reconnect asks the server again, even when the socket resumed

**Decision.** After any reconnect the sync engine treats every channel as
behind, and asks `posts?since=` for it from its stored cursor: at once for what
is on screen, later for the rest (`crates/matty-sync/src/catch_up.rs`).

**Why it looks wrong.** Mattermost can resume a WebSocket: send the old
`connection_id` and the next `seq`, and it replays what was missed. When that
works, with no gap in `seq`, asking again over REST seems to be wasted work.

**Why it is so.** The server replays events addressed to the user. Events of a
channel, new posts among them, that were sent more than about a second after the
old socket closed are dropped, with no gap in `seq` and no new `hello`. A client
that trusts the resume shows a channel with messages missing and no sign of it.
This was read in Mattermost 10.5's source and seen against a development server.
The comment on `ResyncRequired` in `crates/matty-api/src/ws/reconnect.rs` says
the same.

The cursor stands still from the moment events are missed until the channel has
caught up, so a failed request, a quit or a crash loses nothing. `since` takes
the last time the *server* gave, never this computer's clock.

**What keeps it so.** `crates/matty-sync/tests/suite/resync.rs` and
`catch_up.rs`, and the live suite.

**Look again when** the oldest supported server replays channel events.
