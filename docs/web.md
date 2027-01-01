# Matty on the web

Matty also runs in the browser, on GPUI's web platform. It is the same app
as the desktop build: the same UI, sync engine and API client, compiled to
WebAssembly by `crates/matty-web`. One build serves two addresses:

| Address | Opens |
| --- | --- |
| <https://karyalabs.dev/matty/app/> | the sign-in card, for your own server |
| <https://demo.karyalabs.dev/matty/> | [the demo workspace](#the-demo-workspace); **Connect your server** goes to karyalabs.dev/matty/app |

<https://karyalabs.dev/matty/> is Matty's website (`site/`), with the
downloads. The app was there until 0.1.0-beta.29; links to it with the app's
options (`?demo=0`, `?preview=1`) go on to `/matty/app/`, and the old
service worker removes itself (`site/public/sw.js`). The old address,
`matty.jha.sh`, redirects to the demo.

Anyone can also [host their own copy](self-hosting.md). `scripts/web
package` makes what they download, and each release carries it.

## What the server needs

The page talks to each Mattermost server from another origin, so a server
admin has to allow it once (**System Console → Integrations → CORS**, or
`config.json`):

| Setting | Value |
| --- | --- |
| `ServiceSettings.AllowCorsFrom` | `https://karyalabs.dev` (space separated, add others as needed) |
| `ServiceSettings.CorsExposedHeaders` | `Token ETag X-Request-Id X-Ratelimit-Limit X-Ratelimit-Remaining X-Ratelimit-Reset` |

Restart the Mattermost server afterwards: it reads these two only as it
starts. To avoid them altogether, [host Matty](self-hosting.md) under the
server's own address.

Matty reads the session from the `Token` header that signing in returns, and
a browser only shows a page that header when the server exposes it. Without
these, the sign-in card says it can't reach the server from this page.

The dev server (`scripts/dev-server`) already allows `http://127.0.0.1:8080`
and `http://localhost:8080`, which `scripts/web serve` uses.

## Building and running locally

```sh
scripts/web setup        # once: nightly toolchain, wasm-bindgen CLI, and on macOS Homebrew llvm + binaryen
scripts/web check        # type-check only; pull request CI does not do this
scripts/web serve        # release build, then http://127.0.0.1:8080/matty/app/
scripts/web serve --dev  # faster build, ~200 MB of WebAssembly
```

The build goes to `crates/matty-web/dist`, with the app in `dist/matty/app/`
as it is served and a copy in `dist/matty/` for the demo; the page loads
everything by relative path, so it works under any folder. Locally it opens the demo; `?demo=0` goes to the sign-in
card. Open `http://127.0.0.1:8080/matty/app/?preview=1` for the design fixtures
(`MATTY_PREVIEW=1` on the desktop). `?backend=webgl` skips WebGPU, which
headless browsers need for screenshots.

On Linux, install binaryen (`wasm-opt`) before a release build. Without it the
WebAssembly is over Cloudflare's 25 MiB limit and `scripts/web serve` stops
with "too big". Version 123 was enough when this was written (CI uses 132).
`serve --dev` doesn't need it.

Why nightly: GPUI's web platform runs work on Web Workers that share the
app's WebAssembly memory, which needs a standard library rebuilt with
atomics (`-Z build-std`). The page must be cross-origin isolated (the
`Cross-Origin-Opener-Policy` and `Cross-Origin-Embedder-Policy` headers in
`crates/matty-web/web/_headers`) for the browser to allow that memory.

Browsers: Chrome and Edge 91, Firefox 89 and Safari 16.4 (March 2023) are
the oldest that run it, because the app is built with WebAssembly SIMD, which
makes it about half a megabyte smaller. `index.html` checks for SIMD first
and tells an older browser to update.

## The demo workspace

On demo.karyalabs.dev (any `demo.` host) and locally, with no account
signed in, the page opens a sample workspace instead of the sign-in card: Lumen Labs, a made-up company of twelve people a few weeks
before a launch, with 22 channels, direct and group messages, threads,
reactions, pinned and saved posts, images and files, a CI bot's message
attachments, unread channels and mentions, and a **Formatting Tour**
channel with one post per kind of message. A banner says it is a demo and
offers **Connect your server**, which goes to the app in `app/` under the
same path without `demo.` (karyalabs.dev/matty/app), so servers only need
to allow that one origin; locally it goes to the sign-in card. `?demo=0` skips the demo
anywhere and `?demo=1` opens it anywhere: `web/index.html` decides.

Nothing in the demo talks to a server. It is a snapshot of the cache the
desktop app would have after signing in to a seeded server: one SQLite file,
`crates/matty-web/demo/demo.sqlite` (about 4 MB, 6,000 posts), with the
avatars and images inside it. `scripts/web build` gzips it next to the app
(`demo.sqlite.gz`, about 1 MB), the page downloads both side by side, and
the app opens the snapshot in memory and moves every timestamp forward so
the story always reads as the last three weeks, with about half a year of
older history (`scripts/demo/history.py`) behind it. Scrolling up pages
through that history from the snapshot. What you send stays in the outbox,
since there is no server to take it.

To change it, edit `scripts/demo/content.py` (people, channels and every
post), then rebuild the snapshot and commit it:

```sh
scripts/demo/run   # fresh dev server, scripts/demo/seed.py, then matty-demo snapshots it
```

It needs Docker (for `scripts/dev-server`) and Pillow (`pip install pillow`)
for the generated avatars and images. `matty-demo` (`crates/matty-demo`) is
the snapshot tool: it signs in as the demo user and has the sync engine load
every channel, thread, avatar and image the way the app would. A snapshot
from an older schema still opens, because the store migrates it on load.

## Deploying

The site is one Cloudflare Worker (`crates/matty-web/wrangler.jsonc`) that
serves `dist/` as static assets on three routes:

- `karyalabs.dev/matty/app*` and `demo.karyalabs.dev/matty*`, Worker routes
  in the `karyalabs.dev` zone. They are routes, not custom domains, so the
  rest of karyalabs.dev and demo.karyalabs.dev stays free for other things:
  Matty's website has `karyalabs.dev/matty*` (`site/`), and the more
  specific route wins, so `/matty/app` comes here. A
  route only runs on a host that has a **proxied** (orange cloud) DNS record.
- `matty.jha.sh`, a custom domain, where `worker.js` answers every request
  with a 301 to `https://demo.karyalabs.dev/matty/`.

Each release deploys it from the `release` environment (`.github/workflows/release.yml`).
To deploy without a release (a web fix, a hosting change), run **Release**
by hand with "Only deploy the web build" ticked: it deploys the chosen
branch's web build and nothing else. To deploy from your own machine:

```sh
scripts/web deploy
```

It builds the release, checks every file is under Cloudflare's 25 MiB limit,
makes [patches](#updates) from the version it replaces
(`crates/matty-web/patch.mjs`), packs the app's files with Brotli
(`crates/matty-web/compress.mjs`) and runs `npx wrangler@4 deploy`. The
first run opens a browser to sign in to Cloudflare; on a machine without one, set `CLOUDFLARE_API_TOKEN` and
`CLOUDFLARE_ACCOUNT_ID`.

The after-merge web build is stricter: with `MATTY_WEB_MARGIN=102400` it
fails once the wasm has less than 100 KiB to spare, so master turns red
(and opens its "master is failing" issue) while a release can still deploy.
Make room before merging more web code: move data out of the wasm the way
the IBM Plex files are, or build a crate for size in `[profile.web.package]`.

Once, in the Cloudflare dashboard:

1. The `karyalabs.dev` zone is on the account that deploys (and `jha.sh`,
   for the redirect).
2. DNS records for both hosts, proxied, unless they already exist:
   `karyalabs.dev` (`@`) and `demo`, each `AAAA` to `100::` if nothing else
   serves them. The Worker answers only under `/matty/app` and the demo's `/matty`.
3. The API token (**Edit Cloudflare Workers** template) covers both zones:
   **Workers Scripts: Edit** on the account and **Workers Routes: Edit** on
   `karyalabs.dev` and `jha.sh`.

Without the toolchain: every After merge run ([CI.md](CI.md)) uploads the
release build as the `matty-web` artifact, kept for 7 days. Unzip it
into `crates/matty-web/dist` and run
`cd crates/matty-web && node compress.mjs && npx wrangler@4 deploy`.

What a browser downloads is the Brotli copy, about 6.5 MB for the app.
Cloudflare compresses files by itself, but only as well as it can while
answering (9.2 MB), so `worker.js` answers for the app's own files
(`matty-web*`) and sends the copy `compress.mjs` made. A browser that doesn't
take Brotli, or a deploy without the copies, gets the plain file.
`scripts/web package` makes the same copies for people who host their own
([self-hosting.md](self-hosting.md)), and the Docker image's nginx sends them.

### Updates

A browser that has an earlier version downloads a patch of 1 to 1.5 MB
instead of the whole app. `patch.mjs` makes one from the version served now
and, in the release workflow, from each of the last releases, and names them
in `index.html`. `sw.js` makes the new app from the one it keeps
(`sw-patch.js`, about 50 ms, in the service worker) and checks its SHA-256.
If there is no patch for its version, or anything goes wrong, it downloads
the whole app as before. A new `sw.js` starts with the next
update, so the release that first has it is still a whole download.

Chrome keeps the machine code it compiled with the kept copy, so a later
launch doesn't compile the app again, but only for a copy that has an address
(`Response.url`). One that `sw.js` makes has none, so 5 seconds after such a
launch the page puts the same copy back through a `fetch` of its own, which
`sw.js` answers without asking the host.

`patch.mjs` skips a version whose patch would be more than a third of the
whole app: a change of compiler settings moves nearly all of the code, as
between 1.1.0 and 1.2.0. The deploy must not depend on patches, so a failure
to make them doesn't stop it. After a change to any of this, run
`node --test crates/matty-web/patch.test.mjs`.

The patches need nothing of the host but plain files. The browser's own way,
Compression Dictionary Transport, works only in Chrome and Edge, needs the
server to choose an answer for each version, and its Brotli patch between
1.2.0 and 1.3.0 is 1.5 MB instead of 1.05.

## Performance

Everything, including the sync engine, runs on the page's one thread, and a
GPUI frame costs a few times what it does natively, so the web build is
where slow frames show first. What keeps it smooth:

- After a change to how the app is built, compare processor time per frame,
  not clock time: in #2301 the clock swung by 10% between runs of one build.
- The `web` build profile uses `opt-level = "s"`: `"z"` made every frame
  about 30% slower for 15% less download.
- The sidebar and the right pane are cached views (`cached_pane` in
  `main_window.rs`): scrolling or hovering the channel doesn't lay them out
  again. A view that reads a global must be refreshed when it changes
  (`apply_theme` refreshes the windows).
- The channel's header and composer are views of their own too
  (`pane_part.rs`), so scrolling or hovering the messages keeps their last
  frame. They follow the channel view's `notify`: something they show that
  changes without one stays as it was.
- Transcript rows read posts from the shared channel model instead of a
  copy per frame, and only the hovered or selected row builds the hover
  toolbar.
- GPUI's background tasks run on the main thread too, unless the page has
  `threads=1`. The browser forbids blocking the main thread, so with web
  workers, the first time the main thread finds a lock a worker holds (GPUI
  Kit's text views share a channel with their background parser),
  `Atomics.wait` traps, the App stays borrowed and the page stops
  responding for good. Signed in under live traffic that happened in most
  runs; without workers it hasn't happened, and frames cost the same.

Launch, with nothing cached in the browser:

- The app's `.wasm` and `.js` are named by their content (`scripts/web`)
  and `_headers` lets the browser keep them for a year, so a warm launch
  downloads only `index.html`, and Chrome reuses the compiled app. Under
  one name with `no-cache`, every launch first asked Cloudflare about the
  22 MB file, and the public site took about a second longer than the same
  build served locally (1.75 s against 0.7 s, beta.16 bench).
- Even then the page itself was a round trip to Cloudflare, about 380 ms
  before any script ran (1.17 s ready against 0.67 s locally). `sw.js`, a
  service worker registered on hosted (https) builds, serves the app's
  files from the browser's copy. It asks the host for `index.html` first,
  so a reload always shows the latest deploy (the demo once lagged a
  release behind when the page came from the copy too), and falls back to
  the kept page when the host doesn't answer within 1.5 s or at all. A
  copy that fails to start unregisters it. `?sw=1` tries it on a local
  build.
- `index.html` starts every download at once: the `.js`, the `.wasm` and the
  fonts wait neither for each other nor for a self-hosted copy's
  `config.json`, which is asked for first. It also opens the connection to
  the server the account is on (`preconnect`), so the app's first requests
  don't wait for DNS, TCP and TLS.
- Sync loads drafts, scheduled messages and emoji beside the teams, and
  fetches the channel last shown on the server with the account
  (`Command::Prefetch`, `Settings::opens_on`), so the first channel doesn't
  wait for the sidebar (#816).
- `index.html` asks the server for the account and the channel last shown,
  with its messages and its team's sidebar categories, while the app still
  downloads and compiles (`askEarly`), with the saved session. The app's own
  requests get those answers until its WebSocket opens, and for 15 seconds at
  most, so a launch normally sends no more requests. A request the app adds to
  or drops from the start of `load::run` belongs in that list too. The unread
  counts don't: nothing would tell of a message between an answer that early
  and the WebSocket.

To measure, `node scripts/web-bench.mjs <label> <dist dir or URL> --headed`
drives Chrome (through Playwright) over a build or the live site: startup,
wheel scrolling, hovering, typing, with the main-thread time of every frame.
`--trace` also writes a Chrome trace per scenario.

## What differs from the desktop

- **Storage.** Settings and the session token live in the origin's
  `localStorage` (karyalabs.dev and demo.karyalabs.dev are separate
  origins, so the demo never sees a real session); the message cache is SQLite in memory, so each visit syncs
  from the server again. It stays under 64 MB (`MEMORY_CACHE_CAP` in
  `matty-sync`): the app's memory ends at 1 GB and never shrinks, and past
  that the page stops answering. Persisting the cache (SQLite on OPFS) is follow-up
  work.
- **Network.** Requests are browser `fetch` calls and the WebSocket is the
  browser's. The browser does TLS with its own trust store, follows
  redirects itself, and cannot send headers on the WebSocket, so the socket
  signs in with `authentication_challenge` only.
- **Runtime.** There are no threads for the sync engine, so it runs on the
  page's event loop (`matty_api::rt`). Timers go through `matty_api::rt`
  too, since tokio's have no driver in the browser.
- **Fonts.** GPUI's web text system has no system fonts and falls back to
  IBM Plex Sans; Matty's own text is Plex too. The wasm doesn't carry the
  Plex files: `index.html` downloads them beside it (hashed names, kept by
  `sw.js`) and hands them over as `window.mattyFonts`, which keeps the app
  about 1.1 MB further under Cloudflare's 25 MiB file limit. What Plex lacks
  is drawn with the browser's own fonts, letter by letter, which suits
  Chinese, Japanese, Korean, Hebrew, Hindi and Thai but not Arabic and
  Persian, whose letters join. For those, `web_fonts.rs` downloads IBM Plex
  Sans Arabic (about 480 KB) the first time a message needs it.
- **Input methods.** `node scripts/web-ime.mjs <dist dir or URL>` types
  Japanese through Chrome's composition events and checks that Enter chooses
  a word before it sends one. The checks by hand are in
  [journeys/input-methods.md](journeys/input-methods.md).
- **Notifications.** The browser's Notification API, asked for on the first
  click or key press (`matty-notify` `web.rs`). When the browser blocks them,
  Settings → Notifications says so and where to allow them again.
- **Not on the web.** The tray and opening downloaded files. Downloads go
  through the browser's own download, and files attach through the browser's
  file picker (`web_files.rs`).
