---
name: live-server
description: Run a real Mattermost server in Docker for Matty, sign in to it, and run the live test suites. Use for changes to matty-api, matty-sync or matty-store, for states the preview can't show, and for bugs that need a server.
---

# A real Mattermost server

Docker has to be running (`docker info`; in a container, `sudo dockerd &`).

```sh
scripts/dev-server up            # http://localhost:8065, ready when it returns
scripts/seed.py                  # teams, channels, 2,000 posts; ids in docker/seed-output.json
```

`tester` is the ordinary account, `admin` the system admin. Every password is
`Password1!`. `scripts/dev-server reset` deletes everything;
`MATTY_MM_VERSION=12.0` picks another server than 10.5: `export` it, because every
command reads it, then `reset`: the old data may not suit the new version.
Everything else: `docs/dev-server.md`.

## The live suites

```sh
MATTY_TEST_SERVER=http://localhost:8065 \
  MATTY_TEST_PASSWORD='Password1!' \
  scripts/ci/live-tests
```

That is what CI runs: the live tests of `matty-api`, `matty-sync` and the phone app, which
comes last because it leaves a channel behind. Before a second run,
`scripts/dev-server reset`, then seed again.

**Without `MATTY_TEST_SERVER` these tests return at once and count as passed.**
A green run proves nothing about the server unless the variable was set.
Pull requests never run them. After merge runs them against 12.0, nightly against 12.0, 11.7, 10.11 and 10.5.

## In the app

Start it with `MATTY_PREVIEW= .agents/skills/run-matty/xapp start`, type
`http://localhost:8065`, Return, then the name and password.

- Without a license, scheduled messages, bookmarks and acknowledgements are off.
  To look at one, force it in `crates/matty-api/src/capabilities.rs` and never
  commit that.
- The channel menu's admin items appear some seconds after signing in, once the
  permissions are there.
- To make something happen from "someone else", post through the REST API as
  another seeded user while `tester` is signed in.

## What the server does that surprises

- A resumed WebSocket drops channel posts sent after the disconnect, without a
  gap in `seq`. That is why every reconnect asks `posts?since=`
  (`docs/decisions/0004-catch-up-after-every-reconnect.md`).
- `posts?since=` stops at 1,000 posts and doesn't say so.
- Category ids are per user and team. Match categories by kind.
- From 12.0, signing in with a `device_id` that is not a push token is refused.
