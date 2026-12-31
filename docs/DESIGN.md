# Matty design direction

How Matty looks and feels, and the tokens behind it. A theme is a few
choices (an accent, a background tint, a sidebar fill, a contrast level and
a corner radius); `crates/matty-app/src/style/palette.rs` works every color
token out from them at runtime, by the contrast rules in §2, so built-in
themes and a person's own take the same path (#698, #855). The type scale
lives in `crates/matty-app/src/style.rs`. Everything below is applied
through gpuicn's `UiTheme`; Matty never restyles a gpuicn component, it
only sets tokens and composes.

## 1. Feel

Matty should feel like a quiet native app, not a web page in a frame:

- **Calm surfaces, one accent.** Near-white or near-black canvases, a
  slightly tinted sidebar, hairline borders, and a single accent for links,
  mentions and primary actions. In Graphite, the default, that accent is
  ink, so nothing is saturated except presence dots and errors. Selection
  is a soft neutral fill, never the accent.
- **Text carries the hierarchy.** Size, weight and color, not boxes and
  shadows, separate unread from read, author from body, meta from content.
  IBM Plex Sans has one bold step (SemiBold), kept for titles, names and
  unread rows.
- **Room to make it yours.** Graphite and Porcelain are built-in presets on
  the same derived tokens, so more presets, a custom accent and the user's
  own font can follow without touching views.
- **Dense but breathable.** 4px grid, 28px sidebar rows, 46px headers, 20px
  content gutters. Slack-like density, Zed-like restraint.
- **Native chrome.** Signed in, the main window has no title bar (spec
  `docs/specs/sidebar-and-full-height-window.md`): the sidebar runs the full
  height and the pane headers are the top edge, like Linear and Notion. The
  first pane header leads with Toggle sidebar, Back and Forward; on Windows
  and client-decorated Linux the last one ends in the window controls; on
  macOS the traffic lights sit over a 28px strip at the top of the sidebar.
  Headers and the sidebar header drag the window. Sign in and pop-outs
  keep a title bar; Settings is a modal panel over the main window, not a
  window of its own (see Settings below). Windows follow the OS theme by default.
- **Motion is confirmation, not decoration.** 120 to 180ms eases on hover,
  disclosure and pane collapse; nothing moves on its own. Reduced motion
  turns it all off.

## 2. Color

Tokens are shadcn names so gpuicn components pick them up unchanged. No
color is typed in by hand. A theme is a few choices, and
`palette::tokens` works every token out from them by rule (#855). A
built-in theme and one a person makes take the same path, so the rules
below hold for both.

**What a theme chooses**

| Choice | Values | What it sets |
| --- | --- | --- |
| Accent | any color (hue, chroma, lightness) | Buttons, links, badges, the focus ring |
| Background | Neutral, Cool, Warm, Tinted | The tint of every grey |
| Sidebar | Soft, Tinted, Dark, Accent | The sidebar's fill. Dark and Accent stay dark beside a light page |
| Contrast | Standard, High | How strong text and outlines are |
| Corners | Square, Soft, Round | The base radius |

**The rules**

1. *Surfaces step in lightness, and each step can be seen.* Light: sidebar
   96.6%, page 99.3%, cards and popovers 99.9%. Dark: sidebar 18.5%, page
   21.5%, cards and popovers 25%. Dark is designed and not inverted: a
   surface gets lighter as it comes forward, and the page is a dark grey,
   not black, so text at 91.5% lightness does not glare.
2. *Text is solved, not picked.* Each text color starts at a target and
   moves in lightness until it reaches its contrast on every surface it is
   drawn on: 7:1 for body text and 4.5:1 for quiet text (timestamps,
   placeholders, read channels), on the page, cards, the hovered row and a
   mention row. High contrast raises quiet text to 7:1.
3. *The sidebar has its own text.* Sidebar text is solved against the
   sidebar and its selected row, so a navy sidebar beside a white page gets
   light text, light presence dots and its own hover fill. Controls on the
   sidebar use gpuicn's `Sidebar` button and toggle variants, never the
   page's ghost button.
4. *The accent is a fill; a link is the accent as text.* `primary` must be
   seen on the page (3:1) and carry its label (4.5:1); the label is white,
   or ink when the accent is pale. `link` is the same hue moved until it
   reads at 4.5:1 as text. An ink accent (Graphite) gets a blue link, so a
   link never looks like plain text. Nothing draws text in `primary`.
5. *Selection is neutral.* A selected row is a step of grey, never the
   accent. The accent is kept for what asks for action: the send button,
   mention counts, links, the focus ring. That is what keeps a screen full
   of rows calm.
6. *Hover and selected differ.* On the sidebar, hover is one step from the
   fill and selected is two (`sidebar-accent` and `Palette::sidebar_selected`).
7. *Meaning has fixed hues.* Red, green, amber and blue for error, success,
   warning and information do not follow the accent. Each is solved to
   4.5:1 as text on the page and on its own 8% banner tint. A mention of
   you is amber with dark text in every theme, so it is never confused
   with a link or a button.
8. *Things that are not text reach 3:1*: presence dots (solved apart for
   the page and for the sidebar), the focus ring, badges, and in High
   contrast the outline of fields and switches. A muted channel's name and
   icon are dimmed, well below a read channel but to no less than 3:1; it
   used to be 60% opacity, which fell to about 2.5:1.
9. *A color a person picks is kept when it can be.* When an accent cannot
   carry a label or be seen on the page it moves in lightness only, and
   Settings says so.

The tests in `palette.rs` run every built-in theme, in light and dark and at
both contrast levels, through the same checks. They also run twelve hues,
from near-grey to vivid and from very dark to pale, with every sidebar
choice, contrast level and background tint: 2,304 themes.

**Built-in themes**

| Theme | Accent | Background | Sidebar |
| --- | --- | --- | --- |
| Graphite (default) | Ink, with blue links | Neutral | Soft |
| Porcelain | Lapis | Cool | Soft |
| Harbor | Blue | Cool | Accent (navy) |
| Linen | Clay | Warm | Soft |
| Tide | Teal | Sea-tinted | Tinted |
| Dusk | Violet | Violet-tinted | Tinted |
| Ember | Orange | Neutral | Dark |

`crates/matty-app/assets/theme-*.css` holds each one in shadcn format, so
it opens in tweakcn. A test writes them from `Preset::colors`
(`MATTY_WRITE_THEMES=1 cargo test -p matty-app palette`) and fails when a
file is out of date.

Graphite's tokens, as an example of what the rules give:

| Token | Light | Dark | Used for |
| --- | --- | --- | --- |
| `background` / `foreground` | `#fcfdfd` / `#1d1e20` | `#19191b` / `#e2e3e4` | Channel view and its text |
| `card`, `popover` | `#feffff` | `#212223` | Cards, menus, dialogs |
| `sidebar` / `sidebar-foreground` | `#f3f4f5` / `#1d1e20` | `#121314` / `#e2e3e4` | Sidebar, title bar |
| `sidebar-accent` | `#e7e8ea` | `#1c1d1f` | Hovered sidebar row |
| `muted` / `muted-foreground` | `#eeeff1` / `#66686b` | `#2f3032` / `#a0a1a3` | Quiet fills; timestamps, placeholders |
| `accent` | `#eaebed` | `#343537` | Hover on buttons and menu items |
| `border` / `input` | `#dcdddf` / `#bcbec0` | `#2f3032` / `#494a4c` | Hairlines / field and switch outlines |
| `primary` / `primary-foreground` | `#1f2226` / `#fafafa` | `#e1e5ea` / `#0d0d0d` | Buttons, send, mention counts |
| `link` | `#345fb2` | `#91b7fe` | Links, people and channel mentions |
| `destructive` | `#cc2827` | `#ff6459` | Errors, delete, the "New messages" line |
| `success` / `warning` / `info` | `#007f38` / `#966400` / `#116bb5` | `#5ac576` / `#eeb154` / `#60b0ff` | Status text and icons |
| `mention-highlight` / its foreground | `#f6b933` / `#221909` | `#4f4126` / `#ffd077` | A mention of you: solid amber in light; in dark, amber at a quarter over the page with gold text, which does not glare |

Amber means a mention of you and nothing else. A search hit in a message is a
pale wash of `info` (22%) under the body text.

Hairline borders are decorative and have no minimum. In Standard contrast a
field's outline is about 1.8:1 on the page (it was 1.4:1); the field is
also told apart by its placeholder and its focus ring. High contrast takes
the outline to 3:1.

Semantic colors Matty adds on top (`style::Palette`), each worked out by
the same rules:

| Name | Used for |
| --- | --- |
| `online`, `away`, `dnd` | Presence dots on the page |
| `sidebar_online`, `sidebar_away`, `sidebar_dnd` | The same dots on the sidebar |
| `sidebar_faint` | A muted channel's name and icon |
| `sidebar_field` | The fill behind Jump to and the compose button on the sidebar |
| `sidebar_selected` | The selected sidebar row |

### Mattermost themes

Settings → Appearance → Theme can show the account's Mattermost theme
instead (#214): the `theme` preference for the team on screen, else the
one for every team, else Denim. `mattermost_theme.rs` maps its JSON onto
the tokens above on Matty's theme for its mode (light when
`centerChannelBg` is light), so radius, type and chart colors stay Matty's:

| Mattermost | Matty |
| --- | --- |
| `centerChannelBg` / `centerChannelColor` | `background`, `card`, `popover` / their foregrounds; `muted` and `accent` are the text at 8%, `border` and `input` at 16%, `muted-foreground` at 72% |
| `buttonBg` / `buttonColor` | `primary` / `primary-foreground`, `ring` |
| `errorTextColor` | `destructive` |
| `linkColor` | `link`, `info` |
| `sidebarBg` / `sidebarUnreadText` | `sidebar` / `sidebar-foreground` |
| `sidebarText` | `sidebar_muted` at 72%, `sidebar-border` at 16% |
| `sidebarTextHoverBg` / `sidebarTextActiveColor` | `sidebar-accent` / its foreground |
| `sidebarTextActiveBorder` | `sidebar-primary`, `sidebar-ring` |
| `onlineIndicator`, `awayIndicator`, `dndIndicator` | `online`, `away`, `dnd` |
| `mentionBg` / `mentionColor` | `mention` / `mention_foreground` |

`sidebarHeaderBg`, `sidebarHeaderTextColor`, `newMessageSeparator`,
`mentionHighlightBg`, `mentionHighlightLink` and `codeTheme` have no
gpuicn token yet and are read but not shown. For a custom theme,
Settings warns with a destructive tag when a mapped pair falls below
4.5:1 for text or 3:1 for other UI. The five built-ins fail a few pairs
too (Denim's presence dots on white), but the user cannot change them, so
they never warn.

The last theme shown is cached in the settings file
(`mattermost_theme`), so Matty starts in it rather than flashing its own
colors until sync connects; signing out drops it.

Quiet text is the theme's text at 72%, moved further when that falls
below 4.5:1 on the page or the sidebar. The indicators were chosen as
dots, so as status text (`success`, `warning`) they are moved to 4.5:1 too.
A dark sidebar in a light Mattermost theme imports as the Accent or Dark
sidebar choice when the theme is turned into a Matty theme.

### Links

Every link goes through one door, `links::route`: a page of the signed-in
server opens in Matty, and anything else leaves for a browser through
`browser::open`, the only call of its kind in the app. A card in a
message and a link in a profile field use the same door as a link in the
message body.

The pages that open in Matty, in every shape the web app writes them, with
a trailing slash, a query or a fragment ignored: `{server}/_redirect/pl/{post}`
(the address notification emails carry), `{server}/{team}/pl/{post}`,
`{server}/{team}/channels/{name}`, `{server}/{team}/messages/@{user}`,
`{server}/{team}/messages/{a__b}` and `{server}/{team}/channels/{a__b}`
(a group message by its people's usernames, sorted and joined with `__`;
a channel's name never has `__`), `{server}/{team}/threads`,
`{server}/{team}` (a team's home), and `{server}`, `{server}/` (the
server's own page: the team on screen, at home). The same pages over
`matty://` open too. A group-message link opens in the web app's order:
the group message loaded for the team, else the server's channel of that
name, else a new group message with those people, resolved among the
people loaded; a name Matty cannot find earns a notice, never the browser.

The server's other pages stay in the browser, and handed over by the
system in router mode they go on to the browser chosen there:
`/admin_console…`,
`/{team}/boards`, `/recaps`, `/drafts`, `/integrations`, `/emoji`,
`/plug/…`, `/login…`, `/signup…`, `/_redirect/integrations…`, `/help…`,
`/_popout`, and `mailto:`. `links::tests::every_web_app_shape` and
`everything_else_opens_in_the_browser` list each of them.

A bundle built with `MATTY_WEB_URLS=1` (`scripts/macos-bundle --web-urls`,
passed on by `scripts/dev-bundle` and `scripts/release-bundle`) registers
`http` and `https`, so the system can hand Matty a web address, at launch
or while running, and lists it as a default browser candidate. A build
without the flag is the plain client and changes nothing. Matty never asks
to be made the default; Settings → Links says which browser the system
uses now, and its button opens System Settings at Desktop & Dock, where
the default web browser is picked; the line next to it says to choose
Matty there. While
Matty is the default, a link to any other site goes to the browser chosen
under Settings → Links rather than to the system default, which would hand
it straight back; with no other browser it stays unopened, with a line in
the log, rather than looping. A page of a server Matty is not signed into
goes to that browser too.

A link from another app is sorted before the window moves. A page of
another site goes to the browser with the window as it was, closed or not;
a page of Matty's opens the window if it is closed and runs in it before
its first frame, so a closed window drops nothing and nothing is drawn
that the link is about to replace. A link that arrives before the server's
teams are known, as one does at a cold launch, waits
(`MainWindow::pending_link`, with whether a message carried it) and opens
right after the default channel. Every link leaves one line as it arrives,
`the system opened a link`, and one more, written once the window has
acted: `opening a link in Matty`, `opening a link in a
browser`, `opening a link in the default browser`, `a link waits for the
server's teams`, or `a link opened nothing` when Matty could not open it.

The sign-in hand-off, `/login/desktop` with its two tokens, is read over
`https` as well, so sign-in ends in Matty when Matty is the browser the
server sends it to. `--associated-host HOST` goes further for a team that
owns its server: it writes `packaging/macos/entitlements.plist` from the
`.in` template with the Universal Links entitlement and signs with it,
which needs a Developer ID (`MATTY_SIGN_IDENTITY`); the host serves
`packaging/macos/apple-app-site-association.json`, with `<TEAMID>` and
`<BUNDLE_ID>` replaced, at `/.well-known/`. The router mode above needs
none of that. Settings → Links is listed only in a build that takes web
links, and reads like the other pages (`Group`, `Row`, this computer only).

## 3. Type

IBM Plex Sans for UI and messages, IBM Plex Mono for code, both bundled
(Regular, Italic, Medium and SemiBold; Mono Regular and Medium). Plex is
humanist and stays readable at 12 to 14px, where most of a chat client's
text lives. The scale has wide steps so the channel name, a message and a
sidebar row read at different volumes. Sizes are in px at text scale 1;
everything multiplies by the user's text scale and zoom.

People can swap either face in Settings › Appearance › Customise (#706): any
installed family for the interface, any monospace family for code, or a
.ttf/.otf file they add (kept in the data folder's `fonts/` and loaded at
start). The scale and weights stay the same. A chosen family missing on this
machine falls back to Plex, and Settings says so.

| Role | Size / line | Weight | Where |
| --- | --- | --- | --- |
| `title` | 17 / 24 | SemiBold | Channel name in the header, dialog titles |
| `body` | 15 / 22 | Regular | Post text, composer |
| `ui` | 14 / 20 | Regular | Sidebar rows, buttons, menus |
| `ui_strong` | 14 / 20 | SemiBold | Unread rows, author names, labels |
| `meta` | 12 / 16 | Regular | Timestamps, counts, descriptions |
| `label` | 12 / 16 | Medium, uppercase | Sidebar categories, menu section labels |
| `code` | 13 / 20 | Mono | Inline code and blocks |

## 4. Layout

```
┌───────────────┬───────────────────────────────────┬──────────────┐
│ ● ● ●         │ ▯ ‹ ›  # design ☆   12 · 3 pinned │ Thread   ✕ □ │ 46  headers
│ ▣ Team ▾ ▣² ▣•│                                   │              │
│ [🔍 Jump  ⌘K][✎]├───────────────────────────────────┤              │
│ ▤ Unreads   5 │                                   │              │
│ ▤ Threads   1 │  posts                            │              │
│ ▤ Mentions    │                                   │              │
│ ▤ Drafts    2 │                                   │              │
│ ▤ Saved       │                                   │              │
│ ⌄ Channels +⋯ │                                   │              │
│  # channel  3 │                                   │              │
│   ↓ 2 unread  ├───────────────────────────────────┤              │
│ ◯ Arya  🔔 ? ⚙│ [ composer                     ➤ ] │              │
└───────────────┴───────────────────────────────────┴──────────────┘
    200–400              ≥ 384 (flex)                   320–640
```

- **No title bar** (spec `docs/specs/sidebar-and-full-height-window.md` §1).
  The pane that starts the top row (the channel, or Threads or Drafts when
  open) leads its header with 28px ghost buttons for Toggle sidebar, Back
  and Forward. The pane that ends it (the right pane when docked, else the
  split's second pane, else the channel) ends in the window controls where
  the platform does not draw its own. With the sidebar hidden, the toggle
  carries the mentions (a `primary` pill) or a dot for unreads across every
  team and server; resting on it, or within 14px of the window's left edge,
  slides the sidebar in over the content (140ms, shadow `lg`) until the
  pointer leaves it for 200ms. Clicking the toggle pins it.
- **Sidebar** (default 240px, 200 to 400) is the `sidebar` surface with a
  hairline on its right, top to bottom: header, jump row, fixed rows, tree,
  footer; only the tree scrolls.
  - **Header** (46px): the New button sits alongside the server button.
    The server button shows a 24px server
    tile (initials on `primary`), the server name in 14.5px SemiBold and a
    chevron, then at its right end the mentions on other servers as a
    `sidebar-primary` pill, or a dot when they only have unreads. Its menu
    lists the saved servers only (30px tile, name, host, a check on the
    current one, else its count or dot), then Add a server, Join a team
    (only when the server has one team) and Manage servers
    (`docs/specs/sidebar-places-and-switching.md` §6).
  - **Team tabs** (two or more teams): line tabs under the header, 13px,
    each with its own mention pill or unread dot; tabs that do not fit go
    under "More" (with the hidden teams' count), and a + joins another team
    when nothing overflows. The current team always has a tab. Team
    shortcuts (Cmd/Ctrl+Alt+1…9) are unchanged.
  - **Jump row**: a 30px field look-alike ("Search or jump…", ⌘K) that
    opens the quick switcher, and the unread filter toggle. There is no
    second search button: the empty switcher has "Search messages" under
    its list and a typed one "Search messages for …" in it. Typing a name
    also asks the server, 200 ms after the last key: people without a
    conversation are listed under "Other people", below the channels and
    people that match. The switcher's top is a third of the way down the
    window and stays there while the list grows and shrinks, so an answer
    never moves the highlighted row. With nothing else to list, "Looking
    for people…" holds the place for at most a second. The filter
    carries a 6px dot while it would show a mention or an unread direct
    message; pressed, it is `sidebar-accent`, a state and not a call to
    act.
  - **Places**: Threads always, and Drafts while there are drafts, drawn
    like channel rows. The sidebar is a list of places: exactly one row is
    selected. Recent mentions and Saved messages are panels: toggles at the
    end of the leading pane header, pressed while their listing is open
    (spec §1 to §4).
  - **Tree**: categories are collapsible sentence-case 12px Medium names;
    hovering a header shows + (Browse channels, or New message for direct
    messages) and ⋯ (the category menu, which starts with Show unread only).
    A collapsed category still shows its unread rows and the open channel,
    and says "· N unread". While the unreads filter is on, an "Unread only"
    chip with an ✕ sits above the tree. When unread rows are out of view, a
    24px `primary` pill floats at the tree's bottom ("↓ 2 unread below") or
    top and scrolls to the nearest one. Rows are 28px, 8px padding, 6px
    radius, icon 16px. Unread rows use `ui_strong` in
    `sidebar-foreground`; read rows use `muted-foreground`; muted channels
    use `sidebar_faint`; the selected row is `sidebar_selected`. Mention counts
    are `primary` pills. A channel with an unsent draft shows a
    `muted-foreground` pencil in its icon slot while another channel is
    open, as Mattermost does.
  - **Footer** (48px, hairline on top): the account button, filling the
    row up to Settings (26px avatar with the presence badge, the name in
    `ui_strong`, the custom status or presence in `meta`), which opens the
    account menu upward (presence and Do not disturb, status, profile,
    Settings, Help, sign out); then Settings.
- **Presence** is a badge over an avatar's bottom-right corner
  (`style::with_presence`): the presence color with a check (online), clock
  (away) or minus (Do not disturb) cut out of it, and a hollow ring for
  offline, so it reads without its color. It is 11px with its ring on a 20px
  sidebar avatar and 14px on a post's, and cut out of the fill behind it, the
  selected row's included. Bots have none.
- **Channel view** has a 46px header (name in `title`, star, info and
  Channel actions when space allows) over the post list and the composer. Posts use 20px
  horizontal gutters, 32px avatars, Medium author and `meta` time, grouped
  within five minutes of the same author, day dividers with a centered pill,
  and the "New messages" rule. The composer is a bordered card
  with 10px radius, 12px padding and a formatting bar below the text.
- **Right pane** (default 400px, 320 to 640) shares the header height and
  separates from the channel with a hairline.
- **Empty and loading states** center a 40px icon in a tinted circle, a
  `title` line and one `meta` sentence; never more, plus at most one
  outline button. A channel still loading shows four skeleton rows shaped
  like grouped posts, bottom-aligned where the posts will land, never a
  spinner. A channel with nothing posted shows its purpose and Add members,
  sitting low over the composer. The right pane with nothing open says how
  to get a thread there.
- **Connection banner** is a 32px strip across the top of the window, never a dialog: `muted` with a spinner while reconnecting,
  `destructive` at 10% with a Retry button once offline. The app stays
  usable under it.

- **Sign in** (PLAN §4.5) is one 400px card on the `sidebar` surface under
  the wordmark, never a wizard. Step one asks only for the server address
  and assumes `https`; leaving the field says what is wrong with an address
  that cannot work, and typing clears it. Below Continue, up to three
  servers checked before sit under a `RECENT SERVERS` label as outline
  rows (the server's name, its host in `meta` when it differs) that check
  that server again in one press. Step two shows the server as a muted chip with
  Change, then the password form, an OR rule, outline buttons for each SSO
  provider the server enables, and a personal access token behind a text
  link. Where the server offers both its own accounts and AD/LDAP, a joined
  toggle group above the fields picks one. An account with MFA gets a third
  view in the same card: six code cells that submit when full, Verify, and
  Back to the password form; a wrong code clears the cells. Errors are one `meta` sentence in `destructive` with an icon, placed
  above the button they concern; a request in flight puts a spinner in the
  primary button and never blocks the window.
- **Post actions** live in the hover toolbar: add reaction, reply in
  thread, save (the bookmark fills when saved) and a More menu. Add
  reaction opens the emoji picker beside the button. More opens the
  message's menu, the same one as a right-click. Reactions, saves and pins
  apply in the view at once and a chip that drops to zero disappears. Delete asks in an alert dialog whose
  button says Delete (PLAN §4.5); nothing destructive happens from a menu
  alone.
- **Composer feedback** (PLAN §4.3): Enter or the send button appends the
  post at once as a row by the current user at 60% opacity with "Sending…"
  for its time; the composer clears without waiting for the server. Send is
  disabled while the composer is empty or over the limit. A row the server
  refused keeps its text, says "Not sent." in `destructive` with an icon,
  offers Retry and Delete as text links and says why on the line below;
  nothing is lost and nothing pops up. A `meta` counter ("189 / 200") appears next to Send
  only in the last tenth of the server's `MaxPostSize` and turns
  `destructive` over it. The B, I and code buttons wrap the selection in
  Markdown and leave focus in the composer; Up in an empty composer edits
  the user's last post, Shift+Up replies to the newest one.
- **Queued rows** (#195): a post written while offline reads "Will send
  when back online" with a clock after it, at 60% like any pending row. A
  post the server does not have yet shows no reply, reaction or save
  actions; its menu holds Copy text, Copy as Markdown and, while it waits,
  Edit (in place, without "(edited)") and Discard…, which asks in the same
  alert dialog with a Discard button. A send already on its way offers
  neither until it comes back.
- **Thread pane replies** behave like the channel composer: Enter or the
  send button adds the reply as a "Sending…" row at 60% under the thread,
  the replies count follows, a failed reply offers Retry and Delete in
  place, and Send is disabled while empty. Follow/Following is a small
  outline or secondary button on the replies rule, never a toggle switch;
  it flips at once.
- **System messages** (joins, leaves, header and purpose changes) are one
  `ui` line in `muted-foreground` in the body column, worded like the web
  app, with no avatar, author, actions or reactions; the time shows in the
  gutter on hover, like a continuation. Joins and leaves in a row on one
  day combine: "Ada, Sam and 3 others joined the channel. Ola left the
  channel." A system row always ends a run of grouped posts. A post type
  Matty cannot draw yet (a plugin's `custom_*`) keeps its author header
  and shows an embed card, "This message type isn't supported yet.", with
  an outline Open in browser button that opens its permalink.
- **Reply footer** (Collapsed Reply Threads, PLAN §4.4): a post with a
  thread shows one line under its body: up to three small overlapping
  avatars of who replied, "3 replies" in `primary` and `ui_strong`, a
  `primary` dot when there are unread replies, "Last reply 08:13" in
  `meta`, and a ghost Follow/Following button. The whole line is a hover
  target that opens the thread; replies never appear inline in the
  channel.
- **Inline replies** (Collapsed Reply Threads off, #123): replies sit in
  the channel in time order. Above a reply whose row above is not in its
  thread, one `meta` line in `muted-foreground` reads "Commented on
  **Ada's** message: …" with the root's first words, truncated, and a reply
  icon; it turns `foreground` on hover and opens the thread. That reply
  starts a new run with its own header. Roots carry no footer in this mode.
- **Paging threads** (#122): the thread pane opens on the newest 50
  replies. A row between the "N replies" divider and the first reply loads
  the page before it when it scrolls into view: a spinner and "Loading
  older replies…", or "Couldn't load older replies." with a ghost Retry,
  in 12px `muted-foreground`, like the channel's history row. The divider
  counts every reply, loaded or not, and an older page goes in above
  without moving what the reader sees. The Threads list does the same at
  its end: "Loading more threads…" or "Couldn't load more threads." with
  Retry, asked for within 240px of the bottom.
- **Threads view** (PLAN §4.4) replaces the channel when the sidebar's
  Threads row is chosen: a list on the left, 360px wide until the user drags
  its edge (at least 280px, and the width is kept), and the selected thread
  on the right, drawn by the same view as the right pane. The header holds
  "Threads", a joined All / Unread toggle (Unread carries its count) and
  Mark all as read when anything is unread. Rows are avatar, author,
  "in #channel", time; a two-line plain-text snippet of the root in
  `muted-foreground`; then the participants' small avatars and "2 new
  replies" in `primary` or "3 replies" in `meta`, plus a `primary` dot at
  the right while unread. Selecting a row reads it. The empty list says how
  threads get there.
- **Pinned, Saved and Recent mentions** are right-pane listings, opened
  from the Channel actions menu, the sidebar's Saved and Mentions
  rows, or Cmd/Ctrl+Shift+B and M. Each post sits under a `meta`
  caption "#channel · Today" with a Jump link on the right, drawn as an
  ordinary message (author, time, body, reactions, no hover toolbar), and
  a hairline separates entries. Empty listings say how a post gets there.
  Recent mentions opens on all of them, without a count: it can't know what
  was answered elsewhere. Tabs, Recent, Handled (N) and Later (N), appear
  once something is handled or put off. Mark all handled is in the ⋯ menu
  beside the filter field.
- **Drafts view** replaces the channel when the sidebar's Drafts row is
  chosen: a header with the unsent count, then one `card` per draft at
  most 760px wide: where it goes ("#design" or "Reply in #general" with
  the matching icon) and when it was last edited, the text rendered as it
  will read, and a row with Draft options, Open and Send. Draft options
  groups copy, move, schedule and delete. Deleting or sending
  removes the card at once and the sidebar count follows.
- **Profile card** (PLAN G9; M2 in §3) opens from any avatar in the transcript, in
  a `popover_popup` anchored to it (`design-17`). It leads with the `Lg`
  avatar carrying the presence dot, the display name in `title`,
  `@username` in `meta`, then the position; below, the presence as a
  colored dot with the custom status ("Online · In a review until 3") and
  the local time with a clock glyph. Two half-width buttons close it:
  Message (primary) opens the direct message, Mention (outline) inserts
  `@username ` into the composer and focuses it. Nothing else lives on the
  card; everything about a person beyond this belongs in the right pane.
- **Search** (PLAN §3 M1 "Search, saved and pinned") starts from the quick
  switcher: "Search messages" under its list, or once something is typed a
  last row, "Search messages for …". Cmd+Shift+F, there too, opens the pane with an empty field (`design-21`). The right
  pane shows the query in an `input` with a syntax hint before searching.
  Filters shows the active count. Results show "N results for …" and the same
  listing as Saved and Mentions (channel and day caption, Jump). While the
  server answers it says "Searching for …"; no match shows an `Empty`
  with the hint again. Cmd+F returns to the field without losing the
  results.
- **Emoji picker** (PLAN §3 M1 reactions, gpuicn G7) is gpuicn's
  `EmojiPicker` in a popover on the composer's emoji button, borderless on
  a `popover`-colored surface (`design-20`). The catalog is the standard
  set under Mattermost shortcodes, nine category tabs, search from two
  characters, skin tones, and a Recent row from this session's picks. A
  pick inserts the glyph into the composer. The hover toolbar and the
  chips' add button keep the six quick reactions in a `menu`, with "More
  emoji…" at the end opening the same picker for that post.
- **Account menu** (PLAN §3 M1 presence; §4.5 sign out) hangs off the
  account button in the sidebar footer, whose avatar carries the presence
  dot, and opens upward. A `menu`
  with a `label` row ("Arya · @arya"), the four presences as radio items,
  "Set a status…" (or "Status: …" once set) opening a small dialog with one
  field and Clear, Cancel, Done, then Settings and "Sign out…". Signing
  out confirms in an `alert_dialog` with the destructive button named for
  the action, and returns to the sign-in card.
- **Composer autocomplete and typing** (PLAN §4.3; §3 M1 typing) use
  gpuicn's `Composer` triggers (`design-22`). `@` lists channel members by
  username prefix or display name (avatar, name, `@username`), `~` lists
  public and private channels with their Hash or Lock icon, and `:` lists
  emoji by shortcode from two characters with the glyph in front, eight
  rows at most. Picking inserts `@username `, `~channel ` or the glyph.
  Who is typing shows as one `meta` line between the post list and the
  composer ("Priya is typing…", "Sam and Lena are typing…", "Several
  people are typing…" beyond two), first names only, so the composer
  never jumps.
- **Composer attachments** (PLAN §4.3, §4.6 Files) sit in an
  `attachment_group` directly above the composer card (`design-23`):
  gpuicn `Attachment` thumbnails for images and cards with a type icon,
  the name and "PDF · 2.4 MB" for anything else. Files arrive from the
  Attach button, Cmd+U or File > Upload files (the platform file dialog),
  from dropping anywhere on the channel view or the thread pane, and from
  pasting an image, which becomes "Pasted image.png". While files are
  dragged over either, gpuicn's empty state covers it, dashed in `ring` on
  `accent`: "Drop to upload to #general" over "Files go into the message
  you are writing." (or "your reply"); the thread pane's drop goes to the
  reply. A file over the server's `MaxFileSize` or past the tenth never
  starts uploading: the tray says so in one `meta` line in `destructive`
  with an icon ("demo.mov is 240 MB. Files must be under 100 MB.").
  A chip shows "Uploading…
  60%" with a progress bar, then its meta line; a failed one turns
  `destructive`, says "Upload failed" and gets Retry. Each has a remove
  button. Clicking a chip opens the tray's files in the lightbox, with
  Rename file in its bar; a file Matty cannot draw, such as a movie, shows
  as a `card` with its type icon in `muted-foreground`. Right-clicking a
  chip renames the file. Send stays disabled while any file is uploading or
  failed, and
  a post may be files alone; the tray clears on send. Enter while files
  upload queues the send: the Send button spins, a muted line says
  "Sends when the uploads finish…", and the post goes when the last one
  is up; a failure drops the queued send and says so.
- **Files on posts and the lightbox** (PLAN §4.6 Files, gpuicn G8) put a
  post's files under its text as the same `Attachment` chips: image
  thumbnails in one row, then cards with the type icon, name and
  "PDF · 2.4 MB" (`design-24`). Clicking a card asks sync to open the
  file; clicking a thumbnail opens gpuicn's `lightbox` over the window
  with that post's images only, "1 of 2", the file name and "Author ·
  time" as the caption, zoom, arrows and ←/→, an Open (download) action
  before Close, and Escape returning focus. A PDF's card opens it over the
  window the same way (`pdf_viewer.rs`), with a Download button of its own
  on the card: the lightbox's bar and dark around Karya PDF's pages, which
  open at the window's width or 125%, whichever is less, with Find, zoom
  and a list of the pages and the outline. Its form fields can
  be filled in, and Save a copy asks where to put the result; closing asks
  first while something isn't saved. Print, or Cmd/Ctrl+P, asks for the
  printer in a box of Karya PDF's (not on Windows yet). One that can't show says why and offers Download. The
  thread pane and the Saved,
  Pinned, Mentions and Search listings show the same chips and lightbox.
- **Editing in place** (PLAN §4.3 edit): Edit in a post's menu, or Up in
  an empty composer for the last own post, swaps the post body for an
  edit box laid out as the composer: one bordered box with the text (caret
  at the end), the formatting bar and its Aa (Cmd/Ctrl+Alt+T, the same
  setting as the composer's), attach and emoji, and Ghost Cancel and
  Default Save at its right end. The post's files and the `meta` hint
  "Enter to save · Escape to cancel" sit under it, as Mattermost puts its
  helper text under its edit box. The row scrolls into view
  (`design-25`). Enter or Save
  keeps the text and adds "(edited)" at once; Escape, Cancel, an unchanged
  or emptied body closes the editor with nothing sent. Shift+Up in an
  empty composer still opens the newest post's thread. Focus returns to
  the main composer either way.
- **Channel info** (PLAN §3 M1 navigation: leave a channel, mute) opens
  from the header's info button or its members count (`design-26`). The
  pane starts with the channel name, purpose and header, then one row of
  Sm chips: Favorite/Favorited and Mute/Muted as Outline that turn
  Secondary when on, "N pinned" opening the Pinned listing, and Leave as a
  `destructive` Ghost button on its own line (not for DMs and groups).
  Leave confirms in an `alert_dialog` naming the channel. "MEMBERS · 42"
  lists the loaded profiles as 36px rows with a Sm avatar carrying the
  presence dot, the name and `@handle`; a row opens the same profile card
  as avatars in the transcript, and "Show all 42 members" asks sync for
  the rest. The header star and the pane's Favorite chip stay in step.
- **Live transcript** (PLAN §3 M1 reading: jump to unread, jump to
  latest; §4.5 unread correctness): a channel opens at its "New messages"
  line when it has one, so nothing unread scrolls past, and the list's
  own pill reads "Jump to latest" from there (`design-27`). Posts the
  server sends are appended through `ChannelView::append_posts`, which
  keeps the scroll position: at the end they simply appear, and while the
  reader is scrolled up the pill turns `primary` and counts them ("2 new
  messages"), clearing once the list is back at the end. `update_post`
  and `remove_post` apply server edits and deletes in place. In preview
  two posts land in #general twelve seconds after it opens.
- **Browse channels** (PLAN §3 M1 "Finding people and channels"): the
  sidebar's pencil is a gpuicn `Menu` with "New message", "Browse
  channels" and "Create channel" (`design-28`). Browse is a dialog: title,
  "11 public channels in Matty", a search field that filters on name and
  purpose as you type, then one row per channel with `#`, the name, the
  member count in `meta` and the purpose on a second line. Channels the
  user is already in show an `Outline` "View" that opens them; the rest
  show a `Default` "Join", which closes the dialog, adds the row to the
  Channels category and opens the channel at its empty state. Rows are
  clickable too.
- **New message and Create channel** (PLAN §3 M1): "New message" is a
  dialog with a people search over the team's profiles; each row has the
  presence avatar, name, `@handle` and position, and picking one opens
  the existing conversation or starts a new one under Direct messages
  (`design-29`). "Create channel" is a short form: a required Name whose
  description shows the address it will get ("~design-reviews", by
  Mattermost's handle rules), an optional Purpose, and a Public/Private
  radio group with one line each on what it means; Create stays disabled
  until the handle is two characters long, and the new channel opens at
  its empty state with the purpose as its line. Sync owns both on the
  server (PLAN §4.3).
- **Settings** (#731, spec `docs/specs/settings-window-and-team-switcher.md`
  §1) replaced the Preferences drawer: a modal panel over the main window,
  as in Mattermost (bordered, on a scrim, up to 1040×760 and smaller in a
  smaller window), with a search field and seven sections (General,
  Appearance, Messages, Notifications, Servers, Keyboard, Advanced) on the
  left and the open section's rows on the right, built from gpuicn `Item`
  and `ItemGroup`. Cmd/Ctrl+, opens it; Cmd/Ctrl+W, Escape, its close
  button and a click beside it close it. Groups have sentence case labels
  and one "Synced" or "This computer only" tag; a row kept elsewhere than
  its card says ends its description with "Only on this computer." or
  "Synced with your account.". Rows
  few people change fold behind the card's last row, "More options"
  (gpuicn `Collapsible`), which says "2 changed" when some differ from
  their defaults. The search shows folded rows, and a result's heading
  goes to the row with its fold open. A setting the
  Mattermost account keeps is synced: message display (`display_settings/
  message_display`, `clean` or `compact`), clock (`use_military_time`),
  names (`name_format`: nickname, full name or username, falling back as
  the web app does), the send key (`advanced_settings/send_on_ctrl_enter`
  and `code_block_ctrl_enter`), collapsed reply threads and every
  notification setting. Those are mirrored into the settings file so they
  apply before sync connects; a preference the account never set leaves
  the local choice alone. The clock applies to every time Matty prints:
  post headers, gutter times, "Last reply", the Threads list
  (`design-18`). A new install starts with what Mattermost shows an account
  that never chose, a 12-hour clock and 40 direct messages, and writes dates
  as the computer's region does. Someone with a settings file from before
  keeps 24-hour, 20 and the month first (`Settings::before_1_1`).
  "Send messages with" picks Enter (default; Shift+Enter for a new line),
  Ctrl+Enter (Cmd+Enter on macOS; Enter then starts a new line) or "Enter,
  but not in code": inside a code block opened with ``` and not yet
  closed, Enter starts a new line and the modifier sends. The modifier
  combination always sends, whichever is chosen, in the channel composer
  and in thread replies (`design-30`).
  Every change applies as it is made; there is no Save button.
- **Channel menu** (PLAN §3 M1 channel management): the channel name in
  the header is a gpuicn `Menu` trigger with a chevron, in three groups:
  Channel info, Add to favorites, Mute channel ▸, Notifications…, Copy
  link | Find in here ▸, Move to ▸, View and alerts ▸ | Add members…,
  Leave channel…. What changes the channel itself is in Channel info, for
  those who may: a pencil beside the name, purpose and header, Manage at
  the members, and at the end Channel banner…, New channel like this…,
  Convert to private channel… and Archive channel…. The command palette
  lists all of them. Conversations with people keep Edit header… and Close
  in the menu. The three edits share
  one dialog (`channel_settings.rs`): a title and one line on where the
  text shows, a `Field` prefilled with the current value, a live
  "67 / 1024" count that turns into the field error past Mattermost's
  limit, Enter saves. Leave uses the same alert dialog as the info pane
  and lands on the first remaining public channel.
- **Notifications** per channel (PLAN §3 M1): Notifications…
  in the channel menu opens a dialog with four controls: "Notify me
  about" (Use my default, with what that is in brackets, All new messages,
  Mentions and direct messages, Nothing), Mute channel, Replies in threads
  I follow, and Sound. The rest, such as the phone's own level, ignoring
  @channel mentions and marking unread for mentions only, is behind "More
  options", which opens by itself when something there differs from the
  default (`design-32`). Changes apply on Save as one
  `ChannelEvent::SetNotifications`, since Mattermost stores them on the
  membership in one call; the Mute switch and the info pane's Mute chip
  stay in step through `ChannelModel.muted`.
- **Add members** (PLAN §3 M1): from the channel menu or the empty
  state's button, a dialog with a people search and one checkbox row per
  person (avatar, name, `@handle`); the whole row toggles, and the primary
  button counts the choice ("Add 2 people") and stays disabled at zero
  (`design-33`). Adding bumps the header's member count at once and emits
  `ChannelEvent::AddMembers` for sync.
- **Who reacted**: hovering a reaction chip shows gpuicn's tooltip with
  the names, "You, Sam Okafor and 2 others reacted with 👍", built from
  `PostReaction::summary` (`design-30`). "You" comes first, three names at
  most, and while sync still has only the count the text falls back to
  "3 others reacted".
- **Post markers** (PLAN §4.2): a pinned or saved post says so after its
  time, "Pinned" with the pin icon and "Saved" with the bookmark, in
  Mattermost's order and before "(edited)" (`design-34`). The markers use
  the meta style in the muted color so the author stays the loudest word,
  and the same `post_markers` helper serves the channel and the thread
  pane. The icon is its own header child because the header aligns on
  baselines; a nested row sat two pixels low.
- **Dialog shortcuts** (PLAN §4.4): Cmd/Ctrl+Shift+K opens New message,
  as in Mattermost, and two Matty additions open the other sidebar-menu
  dialogs: Cmd/Ctrl+Shift+J for Browse channels and Cmd/Ctrl+Shift+N for
  Create channel (`design-35`). The shortcut sheet lists them from the
  same table, so the sheet and the bindings cannot drift apart.
- **Channel row options** (PLAN §3 M1): hovering a sidebar row swaps its
  count or dot for a "…" button, gpuicn's `sidebar_menu_action`, and the
  button or a right-click opens one shared menu for that row: Mark as read
  (while unread), Add to or Remove from favorites, Mute or Unmute, then
  Leave channel or Close conversation (`design-37`). Favoriting moves the
  row between Favorites and its home category at once, and the header
  star follows; muting dims the row as before. The button stops its click
  so the row beneath does not open the channel.

- **Toasts** (PLAN §4.5): gpuicn's `ToastState` is mounted once at the
  window root, bottom-left, three deep. A finished download shows the file
  name over "Saved to ~/Downloads" for six seconds; a failure shows one
  sentence for eight (`design-38`). The first has a "Show in folder" button,
  the second "Retry" when there is something to retry. In preview,
  clicking a file card shows the download toast.
- **Restart to update** (PLAN §10, #180) is the same toast, persistent:
  "Update ready" over "Matty 0.2.0 has downloaded. Restart to finish
  updating.", a primary "Restart to update" and an outline "Later". It
  never appears while a composer has unsent text and focus; it waits until
  every composer has been free for three seconds. "Later" holds it until
  the next six-hourly check. `MATTY_PREVIEW=update` shows it.
- **Jump to a post** (PLAN §4.2): "Jump" in Saved, Pinned, mentions and
  search results opens the channel, scrolls the post into view and tints
  it with gpuicn's permalink highlight, amber with a gutter bar, for four
  seconds (`design-39`). The tint wins over the mention tint because the
  reader asked for that row. A jump to a post that is not loaded yet waits
  for the channel or page that carries it (`ChannelView::jump_to`).

- **Keyboard message selection** (PLAN §4.2): Shift+Tab from the composer
  selects the newest post and gpuicn's `MessageHighlight::Selected` marks
  it, keeping its action bar visible; Up and Down move the selection and
  Escape returns focus to the composer (`design-40`). Single keys act on
  the selected post: R replies, E edits and Delete removes your own, + opens
  the emoji picker, P pins, S saves, U marks unread from there. Keys with a
  modifier stay with the keymap, and nothing fires while no post is
  selected, so ordinary typing is never stolen.
- **Message menu** (PLAN §4.2): one gpuicn `Menu`, built in
  `post_menu.rs`, for the channel, the thread pane, split view's second pane
  and pop-outs. A right-click selects the message and opens it at the
  pointer (`design-41`); Shift+F10 and the hover toolbar's More open the
  same one. Its own rows stay few and in this order: Reply in thread, Add
  reaction, Forward, Save, Mark as unread, Remind me; Copy text, Copy link;
  Edit, More, Delete. A new row goes into More, where Pin comes first. What
  one place leaves out is in `EXCEPTIONS` there, and a test holds the menus
  to it. The menu returns focus to the transcript when it closes, so the
  selection keys keep working, and Escape then hands focus back to the
  composer.
- **Thread pane selection** (PLAN §4.3): the thread transcript takes the
  same keyboard selection as the channel. Shift+Tab from the reply composer
  selects the newest reply, Up and Down move over the root and replies and
  skip the replies divider, and Escape returns to the composer. A
  right-click selects the row and opens the message menu.
- **Older messages** (PLAN §4.2): the transcript's first row belongs to the
  channel's history. When it scrolls into view the channel asks sync for an
  older page (`ChannelEvent::NearTop`, once per page) and shows a spinner
  with "Loading older messages…"; the page arrives through
  `ChannelView::prepend_posts`, which keeps the reader's place because
  gpuicn's list anchors the scroll on the row that was at the top. At the
  oldest post the row reads "This is the start of #channel."; a failed page
  says so and offers Retry (`design-43`). Preview starts at the beginning.
- **Message display** (PLAN §4.2): Settings gains "Message display",
  Standard or Compact, stored as `display` in settings. Compact is gpuicn's
  `MessageDensity::Compact` from 0.9.0: one line per post, the time always
  in the gutter, the name starting the body line, tighter rows. It applies
  to the channel transcript, the thread pane and the listings at once, and
  the lists remeasure when it changes (`design-44`).
- **Text selection across messages** (PLAN §4.2): the sidebar,
  channel and right pane sit inside one gpuicn `selection_root`, so a drag
  selects text from one message into the next, including code blocks, and
  Cmd/Ctrl+C copies it as plain text in reading order; a focused text field
  keeps its own copy (`design-45`). "Copy as Markdown" on a single post is
  the context menu's job.
- **Copy a message** (PLAN §4.2): the context menu and the "…" menu offer
  "Copy text", the post rendered as plain text (links become their labels,
  lists keep their markers, code stays as typed), and "Copy as Markdown",
  the Mattermost source verbatim, for pasting into another editor. Both
  live in the thread pane too, and they sit before Pin and Save because
  copying is the common case (`design-46`).
- **Newer messages after a jump** (PLAN §4.2): a jump to a post the
  loaded channel does not hold asks sync for the posts around it, and the
  transcript then stops short of the newest post. Its bottom row mirrors
  the top one: showing it asks for the next newer page with "Loading newer
  messages…", a failed page offers Retry, and the row is empty once the
  transcript runs to the end, so the usual view is unchanged
  (`design-47`).
- **Composer formatting shortcuts** (PLAN §4.3): Cmd/Ctrl+B, +I and
  +Alt+K are Mattermost's bold, italic and link; Cmd/Ctrl+Shift+X and
  +Shift+C are Slack's strikethrough and inline code. Each wraps the
  selection in Markdown, the way the toolbar buttons do, and a link leaves
  "url" selected so typing replaces it. They work in the channel, thread
  and edit composers and are listed in the shortcut sheet; Cmd/Ctrl+K alone
  stays the quick switcher (`design-48`).
- **Workspace layout** (PLAN §4.1). The shared Rust view allocates logical
  pixels once per render in `main_window/layout.rs`. At default text size
  allow 384 px per conversation, a 48 px cushion for a single channel
  beside navigation and 8 px per divider. Larger text raises the minimum.
  The active conversation gets the entire width when even one column
  cannot fit. Saved widths and split ratios survive a resize.
- **Navigation and panels**. The sidebar can shrink to 200 px before it
  moves into a left drawer. Saved, Mentions, searches and replies dock
  when at least 320 px remain. Otherwise they overlay the conversation
  and fill narrow phone screens. Dismiss with Close, Escape or the
  backdrop. In a folded split, use Focus other pane or F6 to switch.
- **Compact conversation**. Below 640 scaled pixels per conversation, or
  when hidden sidebar navigation would need another row, reserve one line
  for the sidebar toggle, channel name, guest warning, folded split switch
  and More. Select the name for channel settings and favorites. More lists
  members, pins, files, bookmarks, apps and available navigation actions.
  Keep only the reply count, faces and follow action in narrow thread footers.
- **Sign-in**. Server details, credentials and providers share one centered,
  scrollable column. Narrow windows drop the outer card.
- **Settings**. Group search results by section. In narrow windows, open
  the section list from the header and use Escape to return to the page.
- **Writing**. Composers follow Mattermost's layout at every width: the
  formatting bar under the text, then Aa, the paperclip, emoji, scheduling
  and Send at its right end. Bold, italic, strikethrough and Text style,
  link, code and quote, then the bulleted and numbered lists, then
  priority. More formatting options (…) is a menu with the rest at every
  width, each row with an icon, its name in the command palette and its
  key: code block, checklist, table and date (and in a table, what edits
  it), then burn-on-read (checked while on) and saved replies, then
  Preview and help. It is built when it opens. A choice gives focus back
  to the text and acts on what is selected there. A priority or burn-on-read that is on is a chip at the top of
  the box, and the command palette has all of them while the bar is
  hidden. A 1px `input`-colored divider separates each pair of groups
  shown. A bar that runs short folds more of itself into the top of that
  menu, in the bar's order,
  keeping bold, italic and priority longest. The
  fold is measured, dividers included, in the frame that draws it, so
  opening a thread never shows the old layout first. Aa or
  Cmd/Ctrl+Alt+T hides the bar (kept as `hide_formatting`). The text then
  shares its row with the buttons, growing up a line at a time with the
  buttons at its foot, until a line (wrapped or not) would reach them;
  then it takes a row of its own. Unlike Mattermost, a new line alone does
  not move the buttons. Both changes slide for 180 ms: the box's height
  moves from one layout to the other with the text at its top, then
  stops. Focus brightens the box's grey border a step (45% of the text
  color over the box, not the blue ring) and keeps it while focus is
  anywhere inside the box. The placeholder says "Write to <channel>" (or
  the person) and "Reply to this thread…", in the quietest step of the
  text color that still reads at 4.5:1.
  Help, last in More formatting options, opens the messaging help, whose pages
  scroll in a ScrollArea with its scrollbar. Close Preview directly in its
  header.
- **Pop-out windows** (#222): "Open in new window" on a sidebar row, a
  post's menu ("Open thread in new window"), the thread pane's header, or
  Cmd/Ctrl+Shift+O opens the channel or thread alone in its own window:
  a 34px title bar naming it in `muted-foreground`, then the same channel
  view or thread pane as the main window, with its own composer. It
  shares the main window's sync, closes with Cmd/Ctrl+W, and opens again
  where it was at the next launch. A thread moved out of the right pane
  closes the pane.
- **Split view** (#222): "Open in split view" on a sidebar row, or
  Cmd/Ctrl+\\, opens a second channel beside the open one in the main
  window, split by the same Resizable handle as the sidebar and right pane
  (labelled "Resize split view"). Each pane is a full channel view with its
  own header, composer and unread line. The focused pane carries a 2px
  `ring` line along its top and is named like "Left pane, general,
  focused" to screen readers; F6 or a click moves focus. Sidebar clicks open in the
  focused pane, the sidebar marks its channel, and only it counts as read.
  Each header gains Swap panes (`ArrowLeftRight`) and Close pane (`X`)
  while split; Cmd/Ctrl+Alt+\\ and Cmd/Ctrl+Alt+W do the same for the
  focused pane. Threads from either pane open in the right pane. The second
  channel and the divider's share are saved per server and come back at
  launch.
- **Tooltips on icon-only buttons** (PLAN §5 visual direction, §8): every
  icon-only button shows a tooltip naming it, with the shortcut after two
  spaces when the keymap has one: the channel header's favorite,
  members, pinned and info, the composer toolbar ("Bold  ⌘B"), send
  ("Send  ↵", or ⌘↵ when the setting says so), the right pane's expand,
  close, attach, emoji and reply, the sidebar's pencil, and the message
  hover actions. The label is the aria label, so pointer and screen reader
  users hear the same name (`design-51`). The tooltip drops while a menu or
  popover opened from its control is open (`style::tipped_when`).
- **Motion** (DESIGN §1, PLAN §5 and §8): the connection banner slides open
  and closed over 200ms and a sidebar category's chevron turns from right to
  down over 150ms, both through gpuicn's `transition_value`, so the theme's
  timing and the OS reduced-motion setting govern them. Settings → Appearance
  gains "Reduce motion", which sets the theme's `motion.reduced` and snaps
  every gpuicn transition (drawers, switches, the sidebar) as well. Nothing
  in the message list moves (`design-54`).
- **Accessible names** (PLAN §8): every control has a name a screen reader
  can say. gpuicn's `Button::child` adds content without naming the button,
  so text buttons use `label` and icon or mixed buttons `aria_label`; a
  clickable row (a browse or New message result, a Threads row, the reply
  footer under a post) takes `Role::Button` and a name that says what it
  does ("Join #design", "Message Priya Nair", "Open thread, 3 replies").
  `scripts/check-accessible-names.py` lists any Button that slipped
  (`design-55`). Nothing changes on screen.
- **Focus**: the channel list is one tab stop, with Up/Down between rows.

## 5. Components

- Every control is a gpuicn component with default styling; Matty passes
  tokens and `Styled` geometry only. If a look is impossible without
  restyling, it becomes a gpuicn issue, not a local override.
- Icons are Lucide at 16px in chrome, 20px in empty states, 14px inside
  chips, badges and menu rows, 12px for chevrons and kind glyphs beside
  text (`metrics::ICON`, `ICON_LARGE`, `ICON_SMALL`, `ICON_TINY`). Stroke
  color follows the text color around it. Every size and width a view
  uses is a `metrics` constant in `style.rs`, never a literal.
- Tooltips on every icon-only button, with the shortcut when there is one.
- Empty states are built by `style::empty_state` (gpuicn `Empty` with its
  icon media sized to the 40px circle) or `style::centered_empty`; a view
  never assembles one by hand.

## 6. Screens that set the bar

The reference screenshots live in `docs/screenshots/`; the `design-*`
files are the reference for each pull request in this series. New
screenshots are attached to their pull request, not added here (AGENTS.md). A change that moves away
from them needs a reason in its pull request.

To look at the design before sync exists, run the app with
`MATTY_PREVIEW=1`: the views render the fixtures in
`crates/matty-app/src/preview.rs` instead of their loading and empty
states. The `design-*` screenshots are taken this way.
