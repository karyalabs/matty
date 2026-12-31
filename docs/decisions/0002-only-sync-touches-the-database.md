# 0002: Only the sync thread touches the database, and every write takes the lock first

**Decision.** The SQLite connection lives on the sync engine's thread. The app
sees immutable snapshots and change sets, never a query. A batch is written
through `Store::write()`, which begins an *immediate* transaction. Cutting the
cache back and building the search index begin their own.

**Why it looks wrong.** Reading a small local database from the view that needs
it would save a round trip and a model. And `rusqlite`'s ordinary
`transaction()` is right there, one word shorter.

**Why it is so.**

- A read can wait for a write, a disk or a lock, and a frame can't
  ([PLAN §6.2](../PLAN.md)).
- An ordinary transaction asks for the write lock at its first write. If
  another connection wrote after this one first read, SQLite answers "database
  is locked" at once, without the busy timeout, and the whole batch is lost.
  With two engines over one file that dropped nearly every new message (#929).
  An immediate transaction waits for its turn.

**What keeps it so.** `scripts/check-app-no-db.sh` fails when `matty-app`,
its tests aside, depends directly on the store or on `rusqlite`. The comment on `Store::write` in
`crates/matty-store/src/open.rs` tells the story of the second part. Nothing
checks it, so look for a bare `transaction()` in review.
