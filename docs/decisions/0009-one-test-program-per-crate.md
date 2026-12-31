# 0009: One test program per crate, and optimized libraries in debug builds

**Decision.** A crate's integration tests are modules of `tests/suite/main.rs`,
not files in `tests/`. `[profile.dev.package]` optimizes some forty libraries,
image decoders and text shaping among them.

**Why it looks wrong.** Cargo's own convention is a file per test program. And a
debug build that optimizes `png` looks like a leftover.

**Why it is so.**

- Every program links all of GPUI, or SQLite and TLS, again, and macOS takes
  about a second to start each new one.
- Decoding the pictures in the preview's messages was most of the time it took to
  open a window in a test. A debug build of the text shaper makes a long
  transcript unusable to look at.

**What it asks of you.** Name a new test file in `main.rs`, or it never runs.
Changing the profile table rebuilds the UI crates once everywhere.
[dev-loop.md](../dev-loop.md) has the rest.

The exceptions are programs that need a process of their own, such as
`matty-sync/tests/integration` and `matty-api/tests/live.rs`.
