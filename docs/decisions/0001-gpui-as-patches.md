# 0001: GPUI is upstream plus a patch series, not a fork

**Decision.** `scripts/prepare-gpui.py` fetches one upstream commit, applies
`patches/gpui/*.patch` in the order of `series.json`, checks the resulting Git
tree id and writes it to the ignored `vendor/gpui`. Cargo's `[patch.crates-io]`
points all 19 GPUI crates there. Six other crates are patched the same way.

**Why it looks wrong.** A fresh clone doesn't build until a Python script has
run. Nearly fifty patch files are harder to edit than a branch, and Cargo can depend on
a Git fork directly.

**Why it is so.**

- Each difference from upstream stays one file with one reason
  ([PINS.md](../PINS.md)), so a GPUI bump can drop the ones upstream took and
  port the rest one by one. On a fork's branch they blur together.
- The tree id makes the source the same everywhere, and the check needs no
  network once it is there.
- All 19 crates have to come from one place. GPUI's crates depend on each other
  by path, and types from two sources are different types.
- `cargo-deny` can refuse every Git source (`unknown-git = "deny"`).

Before this, the same patches lived on a branch of a fork.

**What keeps it so.** The script fails on an unexpected tree or on local edits,
and every workflow that builds Matty runs it before Cargo.

**Look again when** the series is down to a few patches, or GPUI offers what
they add.
