# Classic sidebar in a full-height window: implementation spec

Picked by Arya on 2026-11-10 (thread "Redesign Matty's sidebar"): the **Classic** layout with
**Full height** chrome from the prototype.

- Prototype (the visual contract): https://claude.ai/artifact/7oj4cJM4ZRJWoJgkJvjyPc, source
  in project files `matty/sidebar-redesign/round-2/matty-sidebar-lab.html`. Open the file in
  a browser, set Layout = Classic, Chrome = Full height, and flip Teams, Activity, Sidebar
  and Theme. Sizes below are logical px at text scale 1; where this text and the prototype
  differ, this text wins.
- Not in scope (other presets in the prototype): the "For you" feed, the destination tiles,
  the quiet-channels fold, the Recent layout, a layout setting. Do not build them.
- Everything else follows `docs/DESIGN.md` and the code's conventions. UI comes from gpuicn;
  extend gpuicn (PR, release, pin bump) when a piece is missing, never a local substitute.
  Commit this file as `docs/specs/sidebar-and-full-height-window.md` with the first PR and
  update `docs/DESIGN.md` §1 "Native chrome" and §4 in the last one.

## 1. Window: no title bar

The 34px title bar (`main_window.rs::title_bar`) goes on every platform. The sidebar runs
the full height of the window; the channel header and right pane header become the top edge
of their panes.

| What the title bar held | Where it goes |
| --- | --- |
| Toggle sidebar, Back, Forward | Fixed at the top left, in that order (§3) |
| Search pill (quick switcher) | Sidebar jump field (§2.2) |
| All unreads (Inbox), Recent mentions, Saved | Sidebar rows (§2.3) |
| Help | Sidebar footer (§2.6) |
| Avatar and account menu | Sidebar footer (§2.6) |

- **Window controls.** On macOS only the row beside the native traffic lights
  reserves space for them. When a banner occupies that row, the toggle uses
  its usual left margin whether the sidebar is pinned or hidden. Windows and
  client-decorated Linux: minimise, maximise and close sit at the right end of the top-right
  header (the right pane's header when it is open, else the channel header), drawn with the
  same gpuicn title-bar control buttons as today. Web: nothing.
- **Dragging.** Empty space in the navigation row, the channel header
  and the right pane header drags the window; double-click zooms or maximises as the title
  bar does today. Buttons and the channel title's menu stay clickable.
- **Connection banner** stays a 32px strip across the whole window, now at the very top.
- **Views with their own header** (Threads, Drafts, Browse, etc.) get the same left group
  (toggle, back, forward) and the same window controls rule. Put the group and the controls
  behind one helper so every header gets them.
- **Sign in, Settings window, pop-outs** are unchanged (they keep whatever chrome they have).
- All headers are 46px tall now (was 48; `metrics::HEADER_HEIGHT`), so the three panes line
  up.

## 2. Sidebar

Width as today (default 260, 200 to 400), surface `sidebar`, hairline on its right. Top to
bottom: header, jump row, fixed rows, scrolling tree, footer. Only the tree scrolls.

### 2.1 Header (46px, padding 0 8px)

Replaced by the server switcher and team tabs in `sidebar-places-and-switching.md` §6 and §7.

### 2.2 Jump row (padding 0 10px 8px)

- A 30px bordered field look-alike (`background` surface, `border`, radius 7, search icon
  14px, placeholder "Jump to or search", trailing `Kbd` hint "Ctrl K" / "⌘K") that fills the
  row, then a 30px bordered icon button with `SquarePen` that opens today's New menu
  (`sidebar-new`).
- **Step 1 (this spec):** the field is a button. Clicking it or pressing Cmd/Ctrl+K opens
  the existing quick switcher exactly as the title bar pill does today; Cmd/Ctrl+F and the
  Search action keep their current behaviour. The switcher popup anchors to the window as
  today.
- Filtering the sidebar in place as you type is a follow-up issue, not part of this work.

### 2.3 Fixed rows

Replaced by `sidebar-places-and-switching.md` §2 and §3.

### 2.4 Tree

Same model, order, drag-to-reorder, context menus, collapse rule (a collapsed section still
shows its unread rows and the open channel) and row anatomy as today. Changes:

- **Section headers** are sentence case, 12px Medium, `sidebar-muted-foreground`, 24px tall
  ("Favorites", "Channels", "Direct messages", custom names as the user typed them). Drop
  the uppercase `LABEL` style here and in the loading skeleton.
- **Collapsed header** shows "· N unread" after the name (11.5px Regular) whenever the
  collapsed section holds unread unmuted rows.
- **Header hover or focus** reveals two 22px ghost buttons at the right: `Plus` and
  `Ellipsis`. Plus: Channels and custom sections open Browse channels (the New menu's
  browse item); Direct messages opens New message; Favorites has no Plus. Ellipsis opens
  the section menu that right-click opens today, with one new checkbox item at the top,
  "Show unread only", bound to the existing `UnreadsFilter` action (it filters the whole
  sidebar, as today).
- **Filter state is visible:** while the unreads filter is on, a 24px row sits above the
  first section: a `secondary` chip "Unread only" with an `X` that turns it off. The
  filter's shortcut and View menu item are unchanged.
- **Unread rows below the fold:** when at least one unread row (bold, unmuted) is entirely
  below the visible part of the tree, a pill floats 2px above the tree's bottom edge,
  centred: `ArrowDown` 12px and "2 unread below", 24px tall, `primary` on
  `primary-foreground`, 11.5px Medium. Clicking scrolls the first such row into view (no
  smooth scroll under reduced motion). Mirror it at the top ("2 unread above") with
  `ArrowUp`. Compute it from row state and the scroll offset; do not measure text. It is a
  button with an accessible name.
- Rows keep 28px, 8px padding, 6px radius, 16px icons, bold plus dot for unread, `primary`
  pills for mentions, 60% for muted, the draft pencil, status emoji and typing as today.
- Bottom padding of the scroll area is 30px so the pill never hides the last row.

### 2.5 Peek (separate, last PR; may slip to a follow-up if it grows)

Resting the pointer for 380ms on an unread row that is not the open channel, or pressing
Space on it when focused, opens a gpuicn `PreviewCard` to the right of the row (10px gap,
300px wide): header with the channel icon and name and "2 mentions" or "unread" in META;
the newest three posts as compact rows (20px avatar, author Medium, time META, plain text
only, no Markdown, images or reactions, each body clamped to three lines); a footer with
"Mark read" (outline `Sm`) and "Open" (primary `Sm`). Posts come from the store when
present, else one fetch of the latest page; show the card only once the posts are there
(no spinner). Leaving the row and the card closes it after 220ms; Esc closes it; it never
opens while a menu or drag is active.

### 2.6 Footer (48px, hairline on top, padding 0 8px 0 12px)

- Left, filling: the account button, which opens today's account menu upward: 26px avatar
  with the presence dot, the display name in `ui_strong`, and under it one META line: the
  custom status text when set ("In review until 15:00"), else the presence word ("Online",
  "Away", "Do not disturb", "Offline"). Truncates; never wraps.
- Right: Settings only (`sidebar-places-and-switching.md` §5).

## 3. Channel header and hiding the sidebar

- Align Toggle sidebar to the left and the Back and Forward pair to the right
  of the sidebar. The 28px history buttons have a 2px gap. Leave the space
  between the toggle and history draggable. When pinned, the sidebar hosts the row above the workspace name.
  When hidden, the first pane header hosts the same group at the same coordinates.
  A floating sidebar starts below that group.
- **Hidden sidebar** (`sidebar_visible == false`): the toggle carries the total mention
  count for everything the sidebar would show (all teams, servers, DMs) as a pill, or a dot
  for unreads only, so nothing is missed while hidden.
- **Edge peek:** while hidden, moving the pointer within 14px of the window's left edge, or
  hovering the toggle, slides the sidebar in over the content as an overlay (140ms ease-out,
  instant under reduced motion; shadow `lg`; it does not resize the panes). It stays while
  the pointer is over it, the toggle, or one of its menus or the peek card, and slides out
  200ms after the pointer leaves. Clicking a row navigates and leaves it open until the
  pointer leaves. Clicking the toggle while peeking pins it (same as showing the sidebar).
- The peeked sidebar hangs **under the pane headers**, from the header's bottom edge to
  the window's, and draws no traffic-light strip. A full-height overlay covered the toggle
  that had just been hovered, so the click that pins it landed on the sidebar and nothing
  in the window could bring the sidebar back. The header, and with it the toggle, Back and
  Forward, stays clickable throughout a peek.
- Cmd/Ctrl+Shift+D toggles the sidebar from anywhere. Cmd/Ctrl+B does too, except in a
  text field, where it is Bold.
- The narrow-window drawer (`sidebar_drawer_open`) keeps its current behaviour; edge peek
  applies only when the window is wide enough for the docked sidebar.
- Touch input has no hover: tapping the toggle shows the sidebar as today.
