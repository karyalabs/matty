# A fast development loop

`scripts/dev` prepares everything by itself. Before using Cargo directly, run
`python3 scripts/prepare-gpui.py`, and again after pulling: until it has, every
Cargo command fails. After a pull it writes only the GPUI files that changed.
If you forget, the build warns that `vendor/gpui` is older than the patches.

| To | Run |
| --- | --- |
| see edits in the open window | `scripts/dev` |
| look at the interface without a server | `MATTY_PREVIEW=1 scripts/dev` |
| run one file of tests | `cargo test -p matty-app --test suite composer::` |
| run a crate's window or server tests | `cargo test -p matty-app --test suite` |
| find the code behind an element | Ctrl+Shift+I (Cmd+Option+I on macOS) in a dev build |

## Hot reload

`scripts/dev` runs Matty under Dioxus's `dx`, which GPUI's `hot-reload`
feature listens to. Save a file in `crates/matty-app` and the changed
functions are swapped in the running app: what you had open, typed and
scrolled stays. Install `dx` once, at the version `Cargo.lock` has for
`subsecond` (the script prints the command). Without it, `scripts/dev` is
`cargo run`.

A change shows about as soon as a plain build would be done, 11 seconds on
four cores. What it saves is the way back to where you were.

The first run builds everything again in `target/x86_64-unknown-linux-gnu`
(or your platform's name), since a patchable build needs its own flags.

What it can't do:

- **Change the shape of a type.** A new field in a view, or a new view, needs
  a restart: press `r` in the terminal. A patch over a changed `struct` can
  crash the app.
- **Redo what ran once**: `init`, the constructor of an open view, a listener
  registered at the start.
- **Reach a function whose address a view keeps.** GPUI finds the new code of
  a view's `render` and of all it calls by name. A `fn` in a view's field stays the
  old one, so hand it over again on every draw, as `PanePart::draw` does.
- **Patch a crate `matty-demo` uses** (`matty-api`, `matty-store`,
  `matty-sync`, and `matty-model` and `matty-notify` through it). dx 0.7.10 rebuilds every workspace crate that depends on an
  edited one, and fails on those that are no part of the app. Press `r`.

It is for development only: GPUI leaves the feature out of any build without
debug assertions.

## Tests

Each crate has one test program, `tests/suite`, because every program links
all of GPUI (or of SQLite and TLS) again. Add a file there and name it in
`main.rs`. A test sets its preview with `common::main_window(cx, "servers")`;
the value belongs to the test's thread, so tests with different previews run
side by side.

A test earns its place by failing when Matty's own code breaks. Leave out
one that can only repeat a constant, a derived trait, or what a library
does, and one whose expected value comes from the code under test. Wait for
the thing you expect (`until`, `wait_for!`, the test clock) instead of
sleeping, and give a test that measures time a budget many times the normal
run, because CI shares its machines.

Pictures are decoded in tests too, so the crates that do it are built
optimized in `[profile.dev.package]`. Without that, decoding was most of the
time it took to open a window in a test.

## New worktrees and clean builds

[kache](https://github.com/kunobi-ninja/kache), a compiler cache, builds
Matty in a second worktree in 14 seconds instead of 6 minutes, since it
shares what the first one compiled. It is a choice for your own machine, not
something the repository needs:

```sh
cargo install kache --locked
export RUSTC_WRAPPER=kache    # in your shell's profile
```

Edits build as fast as without it once the first build after turning it on is
done. sccache cached only half as well here (3 minutes), because it skips
proc macros and programs.

No linker to set up either: Rust's own lld, the default on x86-64 Linux,
links the largest test program in 1.9 seconds, against 1.4 with mold.

## Profile

`[profile.dev]` in `Cargo.toml` keeps line numbers for Matty's crates only
and builds the crates every frame runs through with `opt-level = 1`. To step
through code in a debugger, add `--config profile.dev.debug=true`.
