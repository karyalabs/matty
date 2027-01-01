# Agent guide

Matty is a native Mattermost client in Rust on GPUI, for macOS, Linux, Windows
and the browser, with a Flutter phone app over the same Rust core. This page is
what to know before changing it. Longer guides are linked where they apply;
step-by-step procedures are skills in `.agents/skills/` (list at the end).

## Set up

Rust comes from `rust-toolchain.toml` through rustup. On Debian or Ubuntu:

```sh
sudo apt-get install -y clang pkg-config libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libfontconfig-dev libvulkan-dev libx11-xcb-dev libxcb1-dev dbus-daemon
python3 scripts/prepare-gpui.py   # always first, and again after pulling
```

`prepare-gpui.py` writes the patched GPUI and a few patched crates into the
ignored `vendor/`. Until it has run, every Cargo command fails. It stops if
`vendor/gpui` holds edits of yours, and says what to do with them.
On macOS without Xcode's Metal toolchain, add `--features matty/runtime_shaders`.

## Commands

| To | Run |
| --- | --- |
| build the app | `cargo build -p matty` (not `-p matty-app`, which is the library) |
| run it with made-up data, no server | `MATTY_PREVIEW=1 cargo run -p matty` |
| run it with hot reload | `scripts/dev` ([dev-loop.md](docs/dev-loop.md)) |
| run one file of tests | `cargo test -p matty-app --test suite composer::` |
| run the plain Rust crates' tests | `cargo test -p matty-api -p matty-model -p matty-store -p matty-sync -p matty-markdown` |
| check most of what a pull request checks | the block below |

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
scripts/check-no-gpui.sh && scripts/check-app-no-db.sh && scripts/check-orphans.py
python3 -B scripts/mobile-licenses.py --check
```

While you work, run only the test file you touch. Run the block once, at the end.
CI runs the tests on macOS and also `cargo deny --all-features check`; the Linux tests run after
the merge.

What the change touches decides what else to run:

| Touched | Also |
| --- | --- |
| `matty-app`, `matty-web`, or a dependency of either | the browser type-check, `scripts/web check` (skill `web-build`): a pull request runs it too, but builds and measures the app only after the merge |
| `matty-api`, `matty-sync`, `matty-store` | the live suites against a real server (skill `live-server`) |
| window chrome, focus, keymap | the walk in [first-minutes.md](docs/journeys/first-minutes.md) (skill `run-matty`) |
| a new control, screen or word on the desktop | the suite's `tab_walk::`, `screen_reader::` and `localization::`, and `cargo test -p matty-app --lib i18n::`; a look with `MATTY_LOCALE=ar-XB`, which mirrors most of the window ([what it doesn't](docs/journeys/persian-rtl.md)) |
| `site/` | `node site/build.mjs && node --test site/*.test.mjs` (the build asks GitHub for the latest release; `--release <file>` takes a saved answer) |
| `server-plugin/`, `push-relay/` | `scripts/server-plugin check` (Go and Node) |
| `apps/mobile`, `crates/matty-mobile`, or a type it bridges | `scripts/mobile check` and `scripts/mobile test` (skill `phone-app`); `scripts/mobile libraries` too if a plugin or Gradle file changed |
| `Cargo.lock`, `deny.toml` | `cargo deny --all-features check`; `python3 scripts/mobile-licenses.py` if a crate came or went |
| `crates/matty-store/migrations` | a new migration and its fixture ([CONTRIBUTING.md](CONTRIBUTING.md)) |
| `patches/` | skill `patch-gpui` |
| `scripts/ci/train*.py`, `scripts/ci/release-plan` | `python3 -B scripts/ci/test_train.py`, `python3 -B scripts/ci/test_release_plan.py` |

## Map

```
matty-app ──▶ matty-sync ──▶ matty-store ──▶ SQLite
   │              └────────▶ matty-api ───▶ Mattermost REST and WebSocket
   ├──▶ matty-markdown, matty-notify, matty-shrink, matty-spell, matty-update
   └──▶ gpuicn ──▶ gpui-kit ──▶ gpui (patched, in vendor/)
matty (the binary) and matty-web (the browser) start matty-app
apps/mobile (Flutter) ──▶ matty-mobile ──▶ matty-sync and the rest, no GPUI
matty-model: models and rules every app shares, under all of them
```

- **`matty-sync`** runs on its own thread. The app sends a `Command` through
  `SyncHandle` and gets `ChangeSet`s back. A server call that needs nothing
  from the cache is a `Request` (`request.rs`).
- **`matty-app/src`**: `live.rs` turns change sets into view models and draws
  nothing. `main_window.rs` owns every server's sync. `channel.rs` and
  `right_pane.rs` show posts; what they share is in `surface.rs` and
  `post_row.rs`. `window_host.rs` is what the main window and pop-outs do
  alike. `preview.rs` is the made-up data, `actions.rs` the shortcuts,
  `../locales/en/*.ftl` the words, `ui/` re-exports gpuicn.
- **Elsewhere:** `site/` the website, `server-plugin/` (Go) and `push-relay/`
  phone notifications, `bench/` the comparison with the official app,
  `docker/` the development server.

These files are large (`channel.rs` is over 14,000 lines). Search, then read
the part you need.

## Invariants

- **The main thread never does network or disk work**, and never opens the
  database. Only the sync engine writes the store, in immediate
  transactions (`Store::write()`). [0002](docs/decisions/0002-only-sync-touches-the-database.md)
- **A server's list may prune the cache only when it is whole.** An item that
  can't be read is left out of the answer, not gone from the server. Ask through
  `whole` in `matty-sync/src/load.rs`, and delete nothing when it says `false`.
- **A rule both apps need goes in `matty-model`**, which has no GPUI, database
  or network. Every decision over Mattermost data stays in Rust; Dart and
  views only show the answer. [0010](docs/decisions/0010-phone-app-is-flutter-over-rust.md)
- **Reusable UI comes from gpuicn.** Never build a local substitute for one of
  its components. Import GPUI types through `gpui_kit`.
- **A shortcut is a row in `actions::bindings()`**, never a binding made in a view.
  [0005](docs/decisions/0005-shortcuts-are-bound-twice.md)
- **A message's picture is drawn through `decoded_images::source`**, never
  `ImageSource::Image`, which GPUI keeps in memory for good.
- **Text a user reads goes through `t!`** and a `.ftl` file. `// i18n-ignore`
  marks a name shown as it is. A test reads every file of `matty-app` for
  forgotten words, but for those its list `NOT_SHOWN` names (`i18n.rs`).
- **Rows can run from right to left**: `.mirror_row(theme.direction)`, then
  `justify_reading_start` and not `justify_start`, which is always the left edge.
- **Tokens and message text never reach a log message**; log fields that hold
  user content are redacted (`logging.rs`).
- **Production code does not unwrap, print or use `unsafe`** without a stated
  reason (workspace lints).
- **Never edit generated code**: `apps/mobile/lib/src/rust`,
  `crates/matty-mobile/src/frb_generated.rs`, `vendor/`, the nix hashes. A
  shipped migration or its fixture never changes either.
- **UI stack versions move together** ([PINS.md](docs/PINS.md)), in a pull
  request of their own.
- **This repository is public.** Made-up data only (Ada Lovelace,
  `#town-square`) in tests, screenshots, issues and pull requests.

Some choices look like mistakes and are not. Read
[docs/decisions/](docs/decisions/README.md) before "fixing" one.

## Gotchas

- `MATTY_NO_USAGE_COUNT=1` belongs in every run of a release build, or it
  counts as an install. Unset it for `cargo test`: a usage test needs it off.
- Code under `cfg(target_family = "wasm")` is not seen by native clippy, and
  desktop-only code in shared files turns the pull request's `web` job red.
- `Window::on_next_frame` callbacks, and so `focus_soon`, do not run by themselves
  in tests. Call `window.simulate_next_frame(cx)`, then check focus by typing and
  reading the field.
- A dialog that focuses a field it is not drawing loses Escape and the
  click outside. Focus from render, once the field shows (`fields::focus_once`).
- A closure that updates `MainWindow` panics when it is called inside
  `MainWindow`'s own update. Wrap it in `cx.defer`.
- Preview data arrives at once, so loading and empty states only show against
  a server or in the previews made for them (`MATTY_PREVIEW=loading`).
- Sync tests wait for what they expect (`until`, `wait_for!`); a fixed sleep
  is a flaky test.
- `target/` grows past 50 GB with every profile and target. When the disk is
  full, delete `target/debug/incremental` first.
- `docs/PLAN.md` is the plan of record for scope and behaviour, but the
  versions it names are from the start; `Cargo.toml` and PINS.md are right.
- `docs/engineering-process.md` is history. [CI.md](docs/CI.md) is how CI works.

## Working rules

- Work is tracked as GitHub issues (milestone, epic, task). Link the task from
  every pull request, one task each, and follow
  `.github/pull_request_template.md` (skill `open-pr`).
- A visible change needs before and after screenshots, and a video or GIF for
  motion, published with `scripts/pr-screenshots.py`, never committed: CI rejects
  new images under `docs/`. On the desktop or the phone it also updates the
  design system document and its catalogue in `scripts/design-doc/` in the same
  piece of work ([design-doc.md](docs/design-doc.md)).
- Test a change to chrome, focus or the keymap the way it is used: move the
  pointer and click, press keys with focus where a user has it. Dispatching
  the action proves nothing.
- A change users notice gets a line under `## [Unreleased]` in `CHANGELOG.md`,
  in words a user knows. A bug that never shipped gets none.
- Merging a pull request that changes the version in `Cargo.toml` publishes a
  release. Merging, releasing, and changing secrets, signing or repository
  settings need the maintainer's yes.
- Never skip, weaken or delete a test to get a green check.
- Before starting a feature, look for an open contributor pull request on it,
  and build on that with its commits and authorship kept.

## Skills

| Skill | For |
| --- | --- |
| `run-matty` | starting the app without a screen, driving it, taking pictures |
| `live-server` | a real Mattermost in Docker, and the tests that need one |
| `web-build` | checking, building and serving the browser app |
| `phone-app` | the Flutter app, its bridge and its tests |
| `patch-gpui` | changing GPUI or another patched crate |
| `bump-ui-stack` | moving gpuicn, GPUI Kit, GPUI or Rust |
| `open-pr` | screenshots, design document, changelog, template |
| `triage-ci` | a red check, "Master is failing", "Nightly is failing" |
| `release-matty` | cutting a release and finishing one that failed |

They live in `.agents/skills/`; `.claude/skills/` links to them.
