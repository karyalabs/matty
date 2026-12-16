# Upstream pins

Matty pins its UI stack exactly. These versions move together: gpuicn is
built and tested against one GPUI Kit release, which in turn pins one
GPUI release. **Recheck before each milestone and never upgrade
silently**: a pin change is its own pull request that updates this table.

| Dependency | Pin | Source of truth | Checked |
| --- | --- | --- | --- |
| Rust toolchain | 1.100.1 (`rust-toolchain.toml`; MSRV 1.100) | gpuicn `release-pins.toml` `[rust]` | 2026-12-09, Claude for Arya |
| gpuicn | `=0.15.1` (tag `v0.15.1`), crate mode, `syntect` on native | crates.io `gpuicn` | 2026-12-16, Codex for Arya |
| GPUI Kit | `gpui-kit =1.0.0` (`9c586e3`), features `gpui-pre` (Kit's name for "use GPUI"; it pulls the official crates), `x11` and `component` | gpuicn `release-pins.toml` `[gpui_kit]` | 2026-12-16, Claude for Arya |
| GPUI runtime | `gpui_platform =0.3.0` (official GPUI, zed-industries/gpui tag `v0.3.0`, `531fd5d`) | gpuicn `release-pins.toml` `[gpui]` | 2026-12-16, Claude for Arya |
| GPUI fork | every GPUI crate (the patches touch `gpui`, `gpui_platform_apple`, `gpui_platform_macos` and `gpui_renderer_wgpu`) from the Zed fork network at `9bc643af558d0716ea846b1e7379f825dcdb0187` (`9bc643a`, upstream `v0.3.0` plus our patches), through `[patch.crates-io]` in `Cargo.toml` | [karya/README.md](https://github.com/zed-industries/zed/blob/9bc643af558d0716ea846b1e7379f825dcdb0187/karya/README.md); gpui-av `docs/spec.md` 4.3 | 2026-12-16, Claude for Arya |
| gpui-icons | `=0.11.0` (Lucide 1.89.0) | gpuicn `release-pins.toml` `[gpui_icons]` | 2026-12-16, Claude for Arya |
| IBM Plex Sans and Mono fonts | Google Fonts static instances (Plex Sans v23, Plex Mono v20; Mono Medium given the typographic family name "IBM Plex Mono" so it joins its family), `crates/matty-app/assets/fonts` | Google Fonts API, OFL | 2026-11-07, Claude for Arya |
| Web toolchain | `nightly-2026-11-28` with `rust-src` (atomics, `-Z build-std`), wasm-bindgen CLI = Cargo.lock's `wasm-bindgen`, binaryen 132 | gpuicn `release-pins.toml` `[wasm]`; `scripts/web` | 2026-12-09, Claude for Arya |

Gaps Matty reported in gpuicn, and their status, are listed in [`gpuicn-gaps.md`](gpuicn-gaps.md).

## How gpuicn is consumed

`crates/matty-app` uses gpuicn in **crate mode** (`gpuicn.toml`,
`mode = "crate"`): `src/ui/mod.rs` re-exports the `gpuicn` crate, so code
reads `ui::button::Button` and so on. A component is ejected (`gpuicn eject
<name>`) only to fix a bug that is also reported upstream; Matty never keeps a
local substitute for a gpuicn component.

Import GPUI types through `gpui_kit` so Matty and gpuicn share one set of GPUI
types.

## Karya Labs' GPUI fork

GPUI is the official release from zed-industries/gpui; Matty takes the crates
our patches touch from the exact Karya commit in the Zed fork network.
The former `karyalabs/zed` remote stopped resolving. Keep the full revision
until it has a durable mirror. The commit is upstream's `v<version>` tag plus our patches,
an ordinary GPUI workspace with the official crate names and versions, so
`[patch.crates-io]` in the root `Cargo.toml` swaps every GPUI crate in
straight from git. All of them, not only the patched ones: inside the fork's
workspace the crates depend on each other by path, so one left on crates.io
would be a second copy with its own types (the build fails on Windows and the
web, where those types meet). The patches keep GPUI's
API (10-bit and HDR video surfaces on macOS, redraws scoped to the views a
click, tooltip or focus change affects, color emoji from a fallback emoji
font on Linux, a smaller web build, with `App::set_nested_view_caching` as
the one new call), so gpuicn and GPUI Kit build unchanged, and each one is
also offered upstream and dropped once it lands there.
`deny.toml` allows this one git source. The plan of record is the fork's
`karya/README.md` and gpui-av `docs/spec.md` section 4.3.

## Changing a pin

1. Read the gpuicn release notes and its `release-pins.toml` for the new
   release.
2. Update `[workspace.dependencies]` in `Cargo.toml`, `rust-toolchain.toml`
   and the CI toolchain together, then this table with the date and who
   checked.
3. When the GPUI version moves, move the fork with it before this PR: on
   the maintained GPUI fork, start `gpui/<new version>` at zed-industries/gpui's
   `v<new version>` tag, cherry-pick the fork's patches onto it, run
   `cargo test -p gpui --features test-support --lib` there, push, then point
   the `[patch.crates-io]` entries at its verified SHA and update the fork row
   above. The release profiles name the same crates; rename them too if
   upstream renames a crate. A patch that no longer applies blocks the bump; never drop
   it silently.
4. Run the full CI locally (`cargo clippy`, `cargo test`, `scripts/check-no-gpui.sh`)
   and attach before/after screenshots when anything visible changes.
