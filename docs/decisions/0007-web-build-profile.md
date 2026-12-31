# 0007: The browser build is neither the smallest nor the fastest profile

**Decision.** `[profile.web]` uses `opt-level = "s"` with thin LTO. A long list
of crates that no frame runs through is `"z"`. The desktop's `opt-level = 3`
overrides are set back to `"s"` one by one, and `matty-app` gets 16 codegen units.

**Why it looks wrong.** A download wants `"z"`, a renderer wants `3`, and `lto =
"fat"` with one unit is the usual advice for small wasm.

**Why it is so.** Measured on the demo workspace:

- `"z"` everywhere made each frame about 30% slower for 15% less download.
- `3` is no faster than `"s"` here and outgrows the 25 MiB that Cloudflare
  allows for one file. The app is a single `.wasm`.
- Thin LTO, with how much it copies between crates kept low, came out smaller
  than fat and links in 2 minutes instead of 5 (#2301).
- `web` inherits `release`, so the desktop's overrides apply unless they are
  undone.

The comments in `Cargo.toml` and [web.md](../web.md) have the numbers.

**What keeps it so.** The build after each merge fails with less than 100 KiB to
spare.

**Look again when** the wasm can be split, or the host takes larger files.
Compare processor time per frame, not the clock: it swings by 10% between runs
of one build.
