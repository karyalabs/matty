---
name: bump-ui-stack
description: Move Matty to a new gpuicn, gpui-icons, GPUI Kit, GPUI or Rust version. Use for a pin bump, when a gpuicn release opens its pull request, or to try Matty against an unreleased gpuicn.
---

# Moving the UI stack

gpui-icons, gpuicn, GPUI Kit and GPUI share types, so they move together and by
exact version. One pull request, nothing else in it.

## gpuicn alone (a patch release)

A gpuicn release opens this pull request itself, as a draft from `karya-karta`.
Prefer it. By hand, the version is in four places:

- `Cargo.toml` (`gpuicn = "=X"`) and `Cargo.lock` (`cargo update -p gpuicn --precise X`)
- `crates/matty-app/gpuicn.toml`
- the table in `docs/PINS.md`, with the date

## GPUI Kit or GPUI as well

1. gpuicn moves first and is released (its skill `bump-gpui-kit`).
2. Match every pin with gpuicn's `release-pins.toml`: `gpui-kit`,
   `gpui_platform`, `gpui-icons` in `Cargo.toml`.
3. `gpui-base` follows the Kit: put its new checksum in
   `scripts/prepare-gpui.py`, then rebase or drop `patches/gpui-base`.
4. GPUI: `docs/PINS.md`, "Changing a pin", step 3. Upstream may already have
   some of the patches.

## Rust

`rust-toolchain.toml` and `crates/matty-mobile/rust-toolchain.toml` (a test
keeps them equal), `scripts/ci/setup-linux-runners`,
`docs/self-hosted-runners.md`, `docs/PINS.md`. The web build has its own nightly
in `scripts/web`, `after-merge.yml`, `release.yml` and
`scripts/ci/setup-linux-runners`. The minimum version
(`rust-version`) moves only when something needs it.

## Check

Everything in AGENTS.md's block, `scripts/web check`, `scripts/web build` for
the size, and before and after pictures of the main window, Settings and a
dialog (skill `run-matty`).

## Matty against an unreleased gpuicn

```sh
cargo test -p matty-app --config 'patch.crates-io.gpuicn.path="../gpuicn/crates/ui"'
git checkout Cargo.lock
```
