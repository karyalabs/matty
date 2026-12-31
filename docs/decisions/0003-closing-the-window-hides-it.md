# 0003: Closing the main window hides it

**Decision.** On macOS, the close button and Cmd+W hide the app. On Linux and
Windows, closing hides the window while the tray icon is up. The `MainWindow`
is not dropped (`keep_running_on_close` in `crates/matty-app/src/lib.rs`).

**Why it looks wrong.** A closed window should free its views and memory. On
macOS other apps stay in the Dock with no window at all, and open a new one.

**Why it is so.** The main window owns every server's sync engine and the
notifier. Once, closing dropped it: the app looked alive in the Dock and
received nothing, so messages and notifications stopped until somebody clicked
the icon. The dropped engines also leaked, and two of them then wrote one
database (#929, [0002](0002-only-sync-touches-the-database.md)).

**What keeps it so.** `crates/matty-app/tests/suite/close_keeps_running.rs`.

**Look again when** sync and notifications belong to the app and not to its
window.
