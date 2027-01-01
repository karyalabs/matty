---
name: web-build
description: Type-check, build, serve and test Matty in the browser (WebAssembly). Use after touching matty-app, matty-web or a shared dependency, because a pull request only type-checks it, and when master's web job is red.
---

# The browser build

A pull request type-checks the browser app (`web` in check.yml) and no more. The
linked app and its size are checked after the merge, and nobody runs it there.

## Type-check (minutes)

```sh
scripts/web check
```

It takes the toolchain and flags from `scripts/web`. The first time, run
`scripts/web setup`.

## Build and serve

```sh
scripts/web serve --dev    # http://127.0.0.1:8080/matty/app/
scripts/web build          # release; what is deployed
```

- `?preview=1` shows the made-up data, `?demo=0` the sign-in card, nothing the
  demo workspace. Add `&backend=webgl` in a headless browser: it has no WebGPU.
- The page draws on one canvas, so Playwright finds no elements in it: use
  `page.mouse`, `page.keyboard` and screenshots.
- The development server (skill `live-server`) allows port 8080 on `127.0.0.1` and
  `localhost` as an origin. For another, set `MATTY_MM_CORS` before `up`.
- Playwright's `deviceScaleFactor` stretches a 1x canvas. For sharpness, start
  Chrome with `--force-device-scale-factor=2` and no viewport.
- `node scripts/web-ime.mjs crates/matty-web/dist` types Japanese through the
  browser's input method events. Run it after a change to keys or the composer.
- "Offline" in the developer tools does not cut a WebSocket.

## The size limit

Cloudflare refuses a file over 25 MiB, and the app is one `.wasm` near it. The
build prints its size; CI's fails under 100 KiB
(`MATTY_WEB_MARGIN=102400 scripts/web build` does the same). To make room, move
data out of the wasm as the fonts are, or build a crate no frame runs through
with `opt-level = "z"` in `[profile.web.package]`. Don't lower `opt-level` for
the rest: `docs/decisions/0007-web-build-profile.md`.

What makes it jump: a second way to decode the models. Serde compiles every
model once more for each kind of deserializer, hundreds of kilobytes.
Decode through `matty_api::lenient` or `serde_json::from_slice`.

`wasm-opt` (binaryen 132) must be on `PATH` for a real size. Without it the
build is larger and can fail the limit that CI passes.

## What is different in the browser

Everything, sync too, runs on the page's one thread
(`docs/decisions/0006-web-runs-on-one-thread.md`). There is no tokio timer (use
`matty_api::rt`), no `std::time::Instant` (use `web_time`), no file system and
no system fonts. The cache is SQLite in the page's memory, which ends at 1 GB and
never shrinks: it is held to 64 MB (`MEMORY_CACHE_CAP`). `docs/web.md` has the rest, with deploying and updates.
