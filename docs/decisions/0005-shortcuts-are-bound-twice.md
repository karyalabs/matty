# 0005: Every window shortcut is bound twice, in several spellings

**Decision.** A shortcut is one row in `actions::bindings()`, with a few second
keys for the same action added in `actions::bind`, which
turns a row for the main window into several GPUI bindings: as written, again in
the context `MainWindow > !Nowhere`, and, for Shift with a symbol, in each
spelling a platform reports.

**Why it looks wrong.** `Nowhere` is a context that nothing sets, the second
binding seems to repeat the first, and `cmd->` next to `cmd-shift-.` looks like a
typo.

**Why it is so.**

- GPUI gives a key to the binding whose context matches *deepest* in the stack
  of what has focus. A row bound on `MainWindow` is shallow, so any text field,
  and any toolkit binding without a context, wins against it. The shortcut then
  works or not depending on where the caret is. `MainWindow > !Nowhere` is true
  at every depth inside the window, so it ties with the deepest, and the later
  binding wins.
- `!X` holds just above an `X` too. A row that must not work while typing
  therefore needs `!Input && (…)` around the whole, not
  `MainWindow > !Input`.
- No keyboard sends `cmd-shift-.`. macOS and Linux report `cmd->`, a browser
  `cmd-shift->`. Tests replay the written form, so such a row passes them and
  does nothing for a person.

**What keeps it so.** `crates/matty-app/tests/suite/keymap_reach.rs` presses
every row of `bindings()` from the window, the composer, a draft, a reply and the
sidebar, in every spelling, except those its `ELSEWHERE` list explains. The second
keys in `bind`, and a key bound anywhere else, escape it.
[first-minutes.md](../journeys/first-minutes.md) tells what this cost.
