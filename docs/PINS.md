# Upstream pins

Matty pins its UI stack exactly. These versions move together: gpuicn is
built and tested against one GPUI Kit release, which in turn pins one
`gpui-pre` runtime. **Recheck before each milestone and never upgrade
silently**: a pin change is its own pull request that updates this table.

| Dependency | Pin | Source of truth | Checked |
| --- | --- | --- | --- |
| Rust toolchain | 1.100.1 (`rust-toolchain.toml`; MSRV 1.100) | gpuicn `release-pins.toml` `[rust]` | 2026-12-09, Claude for Arya |
| gpuicn | `=0.14.3` (tag `v0.14.3`), crate mode, `syntect` on native | crates.io `gpuicn` | 2026-12-14, Codex for Arya |
| GPUI Kit | `gpui-kit =0.13.0` (`24bbe05`), features `gpui-pre`, `x11` and `component` | gpuicn `release-pins.toml` `[gpui_kit]` | 2026-12-09, Claude for Arya |
| GPUI runtime | `gpui-pre-platform =0.3.16` (`gpui-pre` `344bcda`) | gpuicn `release-pins.toml` `[gpui]` | 2026-12-09, Claude for Arya |
| GPUI fork | `gpui-pre`, `gpui-pre-apple`, `gpui-pre-macos` and `gpui-pre-wgpu` from `karyalabs/zed` branch `crates/gpui-pre-0.3.16-perf` (`ccda7dc`, from `7714165`), through `[patch.crates-io]` in `Cargo.toml` | `karyalabs/zed` `karya/README.md`; gpui-av `docs/spec.md` 4.3 | 2026-12-09, Claude for Arya |
| Desktop media | `gpui-av-player` and `gpui-av-platform` at `b6a5517` (0.1.0 candidate) | [gpui-av revision](https://github.com/karyalabs/gpui-av/commit/b6a5517255851ffe3f1560f0547cec526cb22b20) | 2026-12-15, Codex |
| gpui-icons | `=0.10.0` (Lucide 1.89.0) | gpuicn `release-pins.toml` `[gpui_icons]` | 2026-12-09, Claude for Arya |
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

GPUI comes from Karya Labs' fork, `karyalabs/zed`, by default. The fork
publishes gpui-pre-compatible crates (same names, same versions) on the
branch `crates/gpui-pre-<version>`, holding only the crates its patches
change; `[patch.crates-io]` in the root `Cargo.toml` swaps those in and every
other crate stays on crates.io. The patches keep GPUI's API (today 10-bit and
HDR video surfaces on macOS, redraws scoped to the views a click, tooltip
or focus change affects, color emoji from a fallback emoji font on Linux, with `App::set_nested_view_caching` as the one new
call), so gpuicn and GPUI Kit build unchanged, and each one is also offered
upstream to Zed and dropped once it lands there.
`deny.toml` allows this fork and the pinned desktop media dependencies. The plan of record is the fork's
`karya/README.md` and gpui-av `docs/spec.md` section 4.3.

## Changing a pin

1. Read the gpuicn release notes and its `release-pins.toml` for the new
   release.
2. Update `[workspace.dependencies]` in `Cargo.toml`, `rust-toolchain.toml`
   and the CI toolchain together, then this table with the date and who
   checked.
3. When the `gpui-pre` version moves, move the fork with it before this PR:
   on `karyalabs/zed`, start `gpui-pre/<new version>` at the new snapshot's
   `zed-rev`, rebase the fork's patches onto it, run
   `karya/publish.sh <new version> crates/gpui-pre-<new version>-perf` to
   generate the crates branch,
   then point the `[patch.crates-io]` entries at that branch and update the
   fork row above. A patch that no longer applies blocks the bump; never drop
   it silently.
4. Run the full CI locally (`cargo clippy`, `cargo test`, `scripts/check-no-gpui.sh`)
   and attach before/after screenshots when anything visible changes.

## Desktop attachment playback check

[Matty #1987](https://github.com/karyalabs/matty/issues/1987) needs the
same GPUI runtime for Matty and gpui-av. The desktop preview uses `gpui-av-player`.
The integration test exercises `gpui-av-platform` directly without
controls. Both use the same exact Git revision until publication. The sync, API and store crates remain independent of GPUI.
Run `cargo tree --locked -p matty-app -i gpui-pre` to confirm a single
runtime. No renderer changes are needed for this check.

The default test uses an authenticated mock Mattermost endpoint and
the real sync download command. To exercise the system decoder as well,
supply an H.264/AAC MP4 and a PCM WAV, each longer than five seconds.
On Linux install the GStreamer playback, H.264, AAC and WAV plugins.
For example, with the gpui-av checkout beside Matty and FFmpeg installed,
run the following from the Matty root.

```sh
(cd ../gpui-av && bash scripts/fetch-real-clips.sh --sample)
export MATTY_VIDEO_CLIP="$PWD/../gpui-av/clips/real/Big Buck Bunny.mp4"
export MATTY_AUDIO_CLIP="$(mktemp -d)/voice.wav"
ffmpeg -v error -i "$MATTY_VIDEO_CLIP" -map 0:a:0 -t 8 -ac 1 -ar 44100 -c:a pcm_s16le "$MATTY_AUDIO_CLIP"
cargo test --locked -p matty-app --test media_attachments
cargo test --locked -p matty-app --test media_device -- --play
cargo test --locked -p matty-app --lib -- file_preview::tests changing_channel_or_server --test-threads=1
```

This uses [Big Buck Bunny](https://www.bigbuckbunny.org/) © 2008 Blender
Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/),
and a local eight-second mono conversion of its soundtrack. Neither file
is distributed. The muted test checks transport and cleanup without a
view. The device target runs on the process main thread and services
the macOS run loop between polls so AVFoundation can finish opening
and seeking. It only plays fixtures with the explicit `--play` argument.
The device test also switches a live AttachmentPlayer from the saved
video to the WAV and checks retained handles after replacement and close.
The dialog and channel tests run in ordinary CI with temporary files and
a test backend. This keeps native decoders off Rust test worker threads.

For a manual check, add both files to a channel or thread composer.
Open the MP4, seek, dismiss with Escape and play the WAV. Close it and
confirm playback stops. Open the same files from posted message cards.
Matty downloads through its authenticated sync client before opening
the local path. A separate Save should never start playback. Scroll
away and back, reopen, leave the channel and confirm no sound continues.
Check Open with system on a machine with an external player. Playback
depends on installed codecs. Web, popouts and server-only drafts keep
their existing previews.

### Check against the local Mattermost server

Only use a disposable [seeded development server](dev-server.md).
This opt-in test signs in as the seed's tester, uploads each clip, creates
a post in a public test channel, verifies that anonymous download fails,
and downloads with a second session through the sync engine. After
logout that session must get HTTP 401 for the same file while the
publishing session can still fetch the original bytes. The test deletes
the post, signs out the publisher and plays the saved file. The server can
retain uploads and deleted posts until its data is removed.

With the clip variables above, the seed password in
`MATTY_TEST_PASSWORD` and the server running locally, run

```sh
MATTY_MEDIA_TEST_PORT="${MATTY_MM_PORT:-8065}" cargo test --locked -p matty-app \
  --test media_device -- --play
```

The port selects a server on 127.0.0.1 only. With the variable unset,
the test uses the authenticated mock even if MATTY_TEST_SERVER is set.
