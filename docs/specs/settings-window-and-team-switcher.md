# Settings window and team switcher: implementation spec

Approved by Arya on 2026-11-08 (thread "Redesign Matty's settings screen"). Mockups:
https://claude.ai/artifact/EHhFFEKvpn5X5NpgqoguTy (sources in project files
`matty/settings-redesign/round-1/project/`). Decisions taken on the cards: Settings is
**its own window** (since replaced by a dialog over the main window, section 1.1);
the team rail is **removed**, not kept as an option.

This document is the contract. Anything not covered here follows `docs/DESIGN.md` and
the existing code's conventions.

## 1. Settings window

### 1.1 Where it lives

- **Everywhere (desktop and web):** a modal panel over the main window, as Mattermost's
  settings are: a gpuicn dialog (`dialog_popup` surface: bordered and raised, on the
  dialog scrim), 1040×760 logical px at most and smaller in a smaller window, keeping a
  24px margin. A "Settings" title and a close button run across its top. One instance:
  opening again shows the asked-for section in it. Closes with Cmd/Ctrl+W, Esc (after
  closing the section menu or clearing a search, and when no popover or dialog is open
  inside it), its close button and a click on the scrim. Signing out of the last server
  closes it. It used to be a second window on the desktop, borderless over the main
  window in the same colors, which lost focus to the main window's toasts.
- **Opens from:** Cmd/Ctrl+, (`OpenPreferences`, rename to `OpenSettings`), the app
  menu "Settings…" (macOS puts it under the app menu; Linux and Windows under Edit, keep
  where `menu.rs` has it), the account menu item (rename "Preferences…" to
  "Settings…"), the `/settings` slash command, and `OpenSettings` may carry a `Section`
  so callers can deep-link (the team menu's "Manage servers…" opens Servers).
- Every change applies immediately to the main window, as today. There is no Save or
  Cancel anywhere.
- The word is **Settings** everywhere (window title, menu, account menu, strings
  file). "Preferences" goes.

### 1.2 Layout

```
┌───────────────────────────────────────────────────────────────┐
│ Settings                                                    ✕ │ title row
├────────────────┬──────────────────────────────────────────────┤
│ [🔍 Search ]   │  Appearance                        (TITLE 20)│
│ ▣ General      │  One muted sentence under the title (META)   │
│ ▣ Appearance ◀ │                                               │
│ ▣ Messages     │  Theme                                        │ group label
│ ▣ Notifications│  ┌──────────────────────────────────────────┐│ card
│ ▣ Servers      │  │ Light or dark        [System|Light|Dark] ││ row 48
│ ▣ Keyboard     │  │ description in META                      ││
│ ▣ Advanced     │  └──────────────────────────────────────────┘│
│                │                                               │
│ Signed in as…  │  Style                 ☁ Denim comes from…    │ label + synced tag
│ Matty 0.1.0    │  [card][card][card][card]                     │
└────────────────┴──────────────────────────────────────────────┘
   212                        flex, scrolls
```

- **Section list:** 212px, surface `secondary`/`sidebar`-muted (light `#f5f6f8` under
  Denim, i.e. `theme.colors.muted`), hairline on its right. Search field at the top
  (gpuicn `Input` with a search icon, 30px, placeholder "Search settings"). Rows are
  gpuicn `SidebarItem` 30px with a 16px Lucide icon in `muted-foreground`; the selected
  row is `primary` at 10% with `primary` text and icon (not `sidebar-accent`). Icons:
  General `SlidersHorizontal`, Appearance `Palette`, Messages `MessageSquare`,
  Notifications `Bell`, Servers `Server`, Keyboard `Keyboard`, Advanced `Wrench`.
  Footer in META: "Signed in as **Arya** on karya.team" and "Matty 0.1.0-beta.9" (the
  version string, update channel in parentheses when Beta).
- **Page:** padding 28px 32px, title `TITLE` at 20px/600 (add a `style::PAGE_TITLE`
  constant; do not reuse the 17px `TITLE`), one META sentence, then groups 24px apart.
  Content scrolls in a `ScrollArea`; the section list does not.
- **Group:** label row (13px/600 `foreground`, no uppercase) with an optional tag at the
  right: `☁ Synced with your Mattermost account` or a plain META note such as "This
  computer only"; then one card.
- **Card:** gpuicn `ItemGroup`: 1px `border`, radius `lg` (8px), rows
  separated by hairlines.
- **Row:** gpuicn `Item`: title `UI` 13.5px `foreground`, description META 12px
  `muted-foreground` (one line, may be omitted), control at the right, vertically
  centred, min-height 48px, padding 10px 16px. Rows never wrap the control under the
  title. A row that needs a wide control (keywords, the accent swatches) uses the
  `Item` "stacked" variant: title and description on top, the control under them, full
  width.
- **Controls, by rule:**
  - on/off: `Switch`.
  - three or more choices, or labels longer than one word: `Select` (28px, bordered,
    chevron, 160–220px wide).
  - two to four choices of one short word each: joined `ToggleGroup` sized to its
    content (28px), never full width.
  - an action: `Button` outline `Sm` with a verb label ("Change…", "Check now",
    "Open folder").
  - a colour or tone: 22px round swatches, the chosen one ringed in `primary`.
- **Hints that depend on the choice** (e.g. the send key explanation) become the row's
  description and change with the value; no extra line under the control.
- **Keyboard:** Tab moves search → section list → page controls; Up/Down in the
  section list switch pages immediately (as today's test
  `the_keyboard_walks_the_section_list` expects); Cmd/Ctrl+F focuses search.
- Light and dark follow the app theme (the window uses `UiTheme` like every other).
  Works under every style source (Mattermost theme, Graphite, Porcelain, custom):
  the section list surface is `muted`, cards are `card`/`background` with `border`.

### 1.3 Sections and rows (the IA)

Tags: **synced** = a server preference (`set_synced` / notify props), **local** =
`Settings` file only. Rows marked NEW have no UI today.

**General**
- Startup and window (local): "Open at login" switch; "Keep running when closed"
  switch (Linux and Windows only, as today).
- Files (local): "Download folder" with the path as description (truncated, full path in
  tooltip), "Change…" button.
- Software update (local): "Matty 0.1.0-beta.9" with "Last checked 10 minutes ago" /
  "Up to date" / "Update ready: 0.1.0-beta.10" as the description and a "Check now"
  button (`CheckForUpdates`; show the result inline in the description, not a dialog
  unless the updater already uses one); "Update channel" Select Stable/Beta with the
  existing hint as description. Moved here from Advanced.
- Language (local, NEW, only once a second locale ships; otherwise omit the group):
  "App language" Select System/English/….

**Appearance** (look only)
- Theme (local): "Light or dark" joined ToggleGroup System/Light/Dark with icons; the
  description says "Your Mattermost theme decides this itself" when the Mattermost
  source is in use and the group is disabled, as today.
- Style (local, tag: "☁ <name> comes from your Mattermost account" when the server
  theme is in use): a **gallery grid** of cards, 4 per row at 880px (`repeat(auto-fill,
  minmax(140px, 1fr))` equivalent: 3 at the minimum width). Order: the Mattermost theme
  of each team (name of the theme, "Your Mattermost theme" / "Mattermost theme for
  <team>"), Graphite ("Matty preset"), Porcelain ("Matty preset"), then saved styles
  ("Saved by you"). A card is the existing mini-window preview (`style_editor::card`)
  at 64px tall, name 13px/500, subtitle META; selected has a 2px `primary` ring and a
  `primary` check badge at the top right. Below the grid, one row of outline buttons:
  "New style from <current>" (forks the current style into a new saved style named
  "<current> copy", selects it, scrolls to Customise), "Paste style", "Open file…", and
  a "Share ▾" menu at the right with "Copy style" and "Save to file…". A saved style's
  card has a ⋯ menu (hover or focus): "Rename…", "Delete…". Presets and Mattermost
  themes cannot be renamed or deleted. The status line ("Saved as …", "Copied…") is a
  toast (gpuicn `toast`), not a line in the page.
- Customise <name> (local): "Accent" swatches + a custom swatch that opens the existing
  colour picker in a popover; "Greys" ToggleGroup Neutral/Cool/Warm/Tinted; "Corners"
  ToggleGroup Square/Soft/Round; "Interface font" Select (families + "Add font file…"
  at the end, as today's menus); "Code font" Select (monospace families); "Text size"
  ToggleGroup 90/100/115/130 %. **Fork semantics:** editing while a preset or a
  Mattermost theme is selected creates a saved style "<name> copy" from it on the first
  change and selects it (toast "Saved as "<name> copy""); editing a saved style edits it
  in place. `custom_style` stays the storage for the style in use; `saved_styles` the
  library. Fonts stay part of a style (#724).
- Motion (local): "Reduce motion" switch.
- The contrast warning for a Mattermost theme (`contrast_warning`) becomes a META line
  under the gallery with the destructive tag, as today, only when that theme is selected.

**Messages**
- Reading (synced): "Message display" Select Standard/Compact (moved from Appearance),
  "Clock" ToggleGroup 12-hour/24-hour, "Show names as" Select Nickname/Full name/
  Username with today's hints as descriptions, "Collapse link previews" switch,
  "Collapsed reply threads" switch (only when the server lets the user choose, as
  today).
- Writing (synced except where noted): "Send messages with" Select Enter / Cmd+Enter /
  Enter, except in code (description changes with the value); "Formatting bar" switch
  (local, NEW, `Settings.format_bar`); "Emoji skin tone" swatches (local, NEW,
  `Settings.skin_tone`, the six tones from `emoji.rs`, default first).
- Privacy (local): "Load remote images" Select Always/Ask first with today's hints.

**Notifications** (as today, relaid)
- Status (synced): "Do not disturb" switch, description from `dnd::preferences_detail`.
- Desktop (synced): "Notify me about" Select All activity/Mentions/Nothing; "Replies in
  my threads" switch; "Sound" row with the sound Select (disabled when off) and the
  switch.
- Mentions (synced): "My first name, "Arya"" switch; "Channel-wide mentions" switch
  (description "@channel, @all and @here"); "Keywords" stacked row: tags inline with
  the add field in one wrapping line (gpuicn `Tag` + `Input`, Enter adds, Backspace on
  an empty field removes the last).
- Highlights (synced): only when `highlight_keys`, same stacked row.
- Offline: the page shows the existing "Notification settings show once Matty is
  connected" sentence in the Desktop group's card, the Status group still works.

**Servers** (NEW section; takes over the rail's jobs)
- Saved servers (local): one `Item` per saved server: 24px round icon with initials (or
  the server's icon once we fetch one), name, host and "Signed in as @arya" as the
  description, unread dot / mention count at the right (from the rail's data), then a
  "Switch to" button on non-current servers and a ⋯ menu: "Sign out…", "Remove…"
  (the existing confirm dialogs from `rail.rs` and `account.rs`). Rows are a gpuicn
  `Sortable` list: drag to reorder; the order sets Cmd/Ctrl+1–9 and the team menu's
  "Other servers" order. "Add server…" outline button under the card (`AddServer`).
- Teams on <server> (server-backed): one `Item` per team the user belongs to: 24px
  square icon/initials, name, "Leave team…" in a ⋯ menu where the server allows it;
  "Join another team…" button under the card (`RailEvent::Join`'s target). Join opens
  the Join a team dialog over the main window: the server's open teams (`GET teams`,
  minus the user's own) with search and Join, then an invite-link field that takes a
  `…/signup_user_complete/?id=` link for this server (matty#745).
- With one server and one team the section still exists (it is where Add server and
  Join team live).

**Keyboard**
- Shortcuts: the table from `main_window::shortcut_sheet` grouped as `Kbd` rows inside
  `ItemGroup`s: Navigation, Messages, Teams and servers, Window. Read-only. The
  `ShowShortcuts` action and the title bar "?" open Settings on this page; the
  shortcuts dialog is deleted.
- Teams and servers: Cmd+Alt+1–9 teams, Cmd+1–9 servers (as today), plus the new
  Cmd+Alt+Up/Down for previous/next team.

**Advanced**
- Logs (local): "Log detail" Select; "Logs" with "Open folder" button.
- Storage (local): "Cache size limit" Select 250 MB / 500 MB / 1 GB / 2 GB (NEW,
  `Settings.cache_size_mb`, with the current usage in the description if cheap to
  compute, else omit); "Clear cached images and files" button with a confirm dialog
  (NEW; clears the image cache and attachment downloads, not the message store).
- Reset (local): "Reset appearance to defaults" button (clears `custom_style`,
  `ui_font`, `code_font`, `text_scale`, `theme_source` → Mattermost, keeps saved
  styles); "Reset all local settings…" button with a confirm dialog (writes
  `Settings::default()` keeping `account`, `servers`, `recent_servers`, `saved_styles`,
  window geometry).
- No Sign out here: it lives in the account menu and in Servers.

### 1.4 Search

- Typing in the search field filters across all sections. Each section with
  matches shows one labeled card containing its matching rows, in section
  order. Matching is case-insensitive substring on the row title,
  description and the section name, over the English strings (`t!` values) so it works
  under the pseudo-locale too. The section list dims (keeps rendering) while a query
  is set; Esc clears the query and returns to the last section. No results: the
  `style::empty_state` with "No settings match "x"".
- Every row therefore needs a stable id and a title: give `Item` an `id` and keep the
  row definitions as data (a `Row { section, id, title, description, render }` table) so
  search and the pages render from one source.

## 2. Team switcher

Replaced by `sidebar-places-and-switching.md` §6 (servers) and §7 (team tabs).
