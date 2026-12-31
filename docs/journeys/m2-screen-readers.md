# M2 screen reader journeys (#217)

These are the checks a person runs by hand with each platform's screen
reader on the surfaces M2 added: pop-out windows, split view, the dialogs
and panes, the bookmarks bar, message priority and acknowledgements, and
custom statuses. The M1 VoiceOver journey (`m1-alpha.md` §4) still covers
the sidebar, the message list and the composer.

## What CI already checks

`crates/matty-app/tests/suite/accessible_surfaces.rs` opens each surface below
over the preview fixtures and fails if any interactive element in any open
window has no accessible name. It also reads the tree each window sends to the
platform, and fails on a control there without a name or a way to press it,
and on a dialog without a title. `screen_reader.rs` next to it checks what a
picked message, a dialog and a new message read as, and `tab_walk.rs` goes
around the window, its dialogs and its panes by Tab and through its menus and
lists by the arrow keys. A name is what a screen reader should say,
so the **Expect** column quotes those names. CI can't tell what a screen
reader actually announces, or whether focus lands in the right place. That
is what these runs record.

## How to run

- **Build:** the signed build for macOS and Windows, or the AppImage on
  Linux. Use a release build, not a dev build.
- **Screen readers:**
  - VoiceOver on macOS 13 or later.
  - NVDA (the current release) and Narrator on Windows 11.
  - Orca on GNOME under Wayland and X11.
- **Server:** use the current Mattermost release seeded with
  `scripts/dev-server`, signed in as `tester`. For the acknowledgement
  steps, a second account in the webapp sends an urgent post that
  requests acknowledgement.
- **Evidence:** record each step's announcement word for word, plus a screen
  recording attached to the run's issue and linked here (CI rejects new images
  and videos under `docs/`).
  A step with no announcement is a Fail ("silent gap").
- **Failures:** file an issue and link it in Notes. If the cause is in GPUI
  or gpuicn, file it there too, and add it to the upstream blockers list
  below.
- **Copying:** for each platform, copy the table into a new section under
  Runs, headed with the platform, its version and the build.

Columns: **Step**, **Do**, **Expect**, **Heard**, **Date**, **Tester**,
**Result**, **Notes**.

## Twelve minutes with made-up data

Run this first, once per screen reader. It needs no server and no second
person, and the data is the same each time, so the words are exact. Quit
Matty, then start it with the preview data:

- macOS: `MATTY_PREVIEW=1 /Applications/Matty.app/Contents/MacOS/matty`
- Windows (PowerShell): `$env:MATTY_PREVIEW=1; & "$env:LOCALAPPDATA\Programs\Matty\matty.exe"`,
  or wherever the installer put it
- Linux: `MATTY_PREVIEW=1 matty`

Turn the screen reader on before Matty starts: VoiceOver with Cmd-F5,
Narrator with Ctrl-Win-Enter, NVDA with Ctrl-Alt-N, Orca with Alt-Super-S.
Use the keyboard only. The screen reader adds the kind of control ("button",
"menu item") and may leave out punctuation; the names must match. Cmd is Ctrl
outside macOS. Times follow the clock's setting.

A step passes when the words are said **once**, without another key. Write
down "nothing", "twice", or what was said instead.

| Step | Do | Expect to hear | Heard | Result |
|---|---|---|---|---|
| R.1 | Wait for the window, then press Cmd-Shift-L | "Message", a text field, "Write to general" | | |
| R.2 | Type `hello` | Each letter or the word, as the reader is set | | |
| R.3 | Select all, press Backspace, then Shift-Tab | "Messages in general", then the newest message: "Lena Fischer, 8:33 AM, Sidebar mockups for the review, light and dark, and my notes., 4 files: sidebar-mockup.png, …" | | |
| R.4 | Up, Up | "Sam Okafor, 8:31 AM, On it. Code blocks render like this now: …", then "Priya Nair, 8:06 AM, Here is the doc Jonas asked for: DESIGN.md" | | |
| R.5 | Shift-F10, then Down, Down | A menu and "Reply in thread", then "Add reaction…", then "Forward…" | | |
| R.6 | Escape, Escape | The message again, then "Message" | | |
| R.7 | Cmd-K, then Down, Down | "Quick switcher", a dialog; "Search commands", a text field; the first channel; then the next two, one per key | | |
| R.8 | Type `hel` | The letters, then "help-desk" | | |
| R.9 | Escape twice, then type `@` and press Down | "Priya Nair", then "Sam Okafor" | | |
| R.10 | Escape, clear the box, Cmd-Shift-E, then Down | "Search emoji", ":grinning:", then ":upside_down_face:" | | |
| R.11 | Escape, then Cmd-Comma, then Tab | "Settings", a dialog, and with Orca the texts on the page; then "Close" | | |
| R.12 | Escape, Shift-Tab until a sidebar row is read, then Down and Up | Each row's name with "unread" or its mentions, such as "town-square, unread" | | |
| R.13 | Quit Matty, start it again with `activity` in place of `1` in the command above, and wait 20 seconds without a key | "Jonas Weber: Found it, thanks!" and "Priya Nair: Merging the sidebar PR now; …", each once; they may come in one breath | | |

Heard with Orca 46 under X11 on 31 December 2026, from a development build,
by reading what Orca sent to the speech service: all but R.2 as
above. VoiceOver, NVDA and Narrator have not been run.

## Steps

| Step | Do | Expect | Heard | Date | Tester | Result | Notes |
|---|---|---|---|---|---|---|---|
| S.1 | Move to the bookmarks bar in #general | Each bookmark reads its name and kind ("Team handbook, link", "Matty spec.pdf, file"), then "Add a bookmark" and "Bookmark actions" | | | | | |
| S.2 | Open "Bookmark actions" | A menu is announced, and each item reads its name, starting with "Add a link…" and "Add a file…" | | | | | |
| S.3 | Move to an urgent post that requests acknowledgement | The post reads its priority ("Urgent") with its text. The bar reads "Acknowledge", and then who already acknowledged | | | | | |
| S.4 | Press "Acknowledge", then press it again | Each press is announced: "Acknowledged" first, then "Remove acknowledgement" while it can still be undone | | | | | |
| S.5 | In the composer, open "Message priority" | A menu opens with the levels, plus "Request acknowledgement" and "Send persistent notifications" as toggles that read their state | | | | | |
| S.6 | Pick Urgent and request acknowledgement | The composer reads "Urgent · Acknowledgement requested", and its remove button reads "Remove Urgent · Acknowledgement requested" | | | | | |
| S.6a | Press "Show formatting" in the composer, then move through the row | Each button reads its name ("Strikethrough", "Link", "Heading", "Quote", "Bulleted list", "Numbered list"), and the toggle now reads "Hide formatting" | | | | | |
| S.6b | Type a message, then press "Preview" (Cmd/Ctrl-Alt-P) | Turning the preview on is announced, and the preview's text can be read | | | | | |
| S.7 | Open a post's "More actions" | A menu is announced, and each item reads its name ("Copy link", "Pin to channel") | | | | | |
| S.8 | Open in split view (Cmd-\\ on macOS, Ctrl-\\ elsewhere) | Each pane reads its side, channel and focus ("Right pane, general, focused"), and so do "Swap panes", "Close pane" and "Resize split view" | | | | | |
| S.9 | Press F6 between the panes | Focus moves, and the newly focused pane is announced | | | | | |
| S.10 | Pop the channel out into a new window (Cmd-Shift-O on macOS, Ctrl-Shift-O elsewhere) | The new window is announced with its channel name, and the composer reads "Message" | | | | | |
| S.11 | Close the pop-out | Focus returns to the main window and is announced | | | | | |
| S.12 | Open each of these, then press Escape: the quick switcher, Browse channels, Create channel, Direct messages, Settings, Keyboard shortcuts | On opening, the dialog's title is read and focus is in its first field ("Search commands", "Search channels", "Name (required)", "Search people"). On Escape, focus returns where it was | | | | | |
| S.13 | Open Search, Channel info, Recent mentions and Saved messages | The right pane's title is read, followed by "Expand" and "Close". Each result's "Jump" reads in turn | | | | | |
| S.14 | Set a custom status from the account menu | The dialog reads "Emoji", the status field, the Recent and Suggestions entries and the "Clear after" choice. Picking "Done" announces the change | | | | | |
| S.15 | Open a direct message with someone who has a status | The header reads their status and local time ("In a design review, 14:05 local time") | | | | | |

## Upstream blockers

Add each GPUI or gpuicn issue that leaves a step silent or wrong, with its
link and the steps it affects.

What GPUI lacked and Matty now patches (`patches/gpui/40` and `41`), so an
upgrade must keep it: plain text in the accessibility tree, names from
headings, alerts and statuses that are announced, the highlighted item of a
menu, the highlighted suggestion under a text field, and, on Linux, a new id for
what goes away and comes back.

Still open:

- gpuicn's composer calls every box "Message", the reply box too; only the
  placeholder tells them apart (R.1).
- gpuicn draws a person's initials as text, which is read before the name when
  going through a message piece by piece.

## Runs

Add one section per platform run below this line.
