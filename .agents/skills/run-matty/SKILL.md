---
name: run-matty
description: Start Matty's desktop app on Linux without a screen, click and type in it, and take screenshots. Use to see a change working, to take before and after pictures, or to do the first-minutes walk.
---

# Run Matty and look at it

Needs `sudo apt-get install -y xvfb openbox xdotool imagemagick webp mesa-vulkan-drivers`.
Without `mesa-vulkan-drivers` Matty can't create a surface.

## Drive it

`xapp`, next to this file, runs a build on a display of its own:

```sh
cargo build -p matty
x=.agents/skills/run-matty/xapp
$x start 1200x800 light          # MATTY_PREVIEW=1 data
$x do xdotool key ctrl+k
$x do xdotool type --delay 12 design
$x shot /tmp/switcher.png        # then look at the picture
$x do xdotool mousemove 60 476 click 1
$x log
$x stop
```

- `MATTY_PREVIEW=<name>` picks another state: `loading`, `long-names`,
  `login-mfa` and so on. The names are in `scripts/design-doc/desktop.screens`
  (third column) and `crates/matty-app/src/preview.rs`.
- `MATTY_PREVIEW= $x start` shows the sign-in card, for a real server (skill
  `live-server`). Nothing is remembered between starts: there is no keyring.
- Two builds side by side: a worktree of master, `MATTY_BIN=<its target/debug/matty>`
  and `XAPP_DISPLAY=98`. The last release's Linux tarball works as "before" too.
- A debug build is slow to start and answer. Look at a picture before the next
  step instead of assuming the last one landed.

## Pictures of known screens

```sh
scripts/design-doc/capture /tmp/shots --theme light --only main msg-menu
```

takes any screen listed in `desktop.screens` at 2x, one start each. Use the same
line before and after a change, and `--slow 2.5` if a step is missed.

## The first-minutes walk

For a change to chrome, focus or the keymap, do every step of the table in
`docs/journeys/first-minutes.md` with real pointer moves and keys, looking at a
picture after each, before the pull request is ready for review. Say in it where
the walk ran.

## What Linux can't show

The traffic lights and menu bar of macOS, Windows' caption buttons, and Safari.
Say so instead of claiming them. GIFs stand still under Xvfb without a focused
window; frame times under its software renderer say nothing about a real one.
