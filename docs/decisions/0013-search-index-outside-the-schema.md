# 0013: The search index is not a migration, and only narrows a search

**Decision.** The full-text index over cached posts (`posts_search`,
`crates/matty-store/src/search_index.rs`) is not in `migrations/`. The sync
engine looks once a minute and builds it when a cache holds 100,000 posts, never
in the browser. The search still reads each post that the index names. A search in a
named channel, or for common words only, doesn't use it.

**Why it looks wrong.** Every other table comes from a numbered migration. An
index that needs its answers checked seems to do half its job, and "why does my
cache have no index?" looks like a bug.

**Why it is so.**

- The schema version doesn't move, so an older Matty still opens the cache, and
  the triggers keep the index right while it writes.
- Reading every post takes about a millisecond for each thousand. Under 100,000
  that is quick, and an index costs disk and slower writes.
- SQLite's word list and Matty's search don't agree on what a word is: to SQLite,
  an emoji newer than its Unicode table is a letter. Posts where that matters are always read.
  So a search finds the same with the index as without it.
- A damaged index is taken off by itself and costs nothing but speed.

**What keeps it so.** `crates/matty-store/tests/suite/search_index.rs` for the
index and the older Matty, and the test in `crates/matty-sync/src/engine.rs` that
searches one cache with it and one without.

**Look again when** the cache's schema moves for another reason and old versions
need not open it any more.
