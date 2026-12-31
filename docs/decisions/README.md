# Decisions that look wrong

Each page is one choice in Matty that a careful reader would want to undo, with
the reason it is so and what would change that. Read it before "fixing" one.
Where another document has the numbers or the detail, the page links to it.

| | Decision |
| --- | --- |
| [0001](0001-gpui-as-patches.md) | GPUI is upstream plus a patch series, not a fork |
| [0002](0002-only-sync-touches-the-database.md) | Only the sync thread touches the database, and every write takes the lock first |
| [0003](0003-closing-the-window-hides-it.md) | Closing the main window hides it |
| [0004](0004-catch-up-after-every-reconnect.md) | Every reconnect asks the server again, even when the socket resumed |
| [0005](0005-shortcuts-are-bound-twice.md) | Every window shortcut is bound twice, in several spellings |
| [0006](0006-web-runs-on-one-thread.md) | The browser app does everything on the page's one thread |
| [0007](0007-web-build-profile.md) | The browser build is neither the smallest nor the fastest profile |
| [0008](0008-checks-after-merge.md) | A pull request does not run every test, and master can turn red |
| [0009](0009-one-test-program-per-crate.md) | One test program per crate, and optimized libraries in debug builds |
| [0010](0010-phone-app-is-flutter-over-rust.md) | The phone app is Flutter, and Dart decides nothing |
| [0011](0011-time-limits-on-highlighting.md) | Code coloring gives up after a time limit |
| [0012](0012-no-device-id-at-sign-in.md) | Signing in sends no device id |
| [0013](0013-search-index-outside-the-schema.md) | The search index is not a migration, and only narrows a search |

## Adding one

When you find or make a choice that the next reader would undo, copy the shape
of a page here: what it is, why it looks wrong, why it is right, what keeps it so,
and when to look again. Keep it under a page. Say how each fact was found out. A
decision that no longer holds is marked superseded, with a link, not deleted.
