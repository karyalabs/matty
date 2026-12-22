## Channel sidebar (sidebar.rs)

sidebar-favorites = Favorites
sidebar-channels = Channels
sidebar-direct-messages = Direct messages
# The user's own direct message, and their row in New message.
sidebar-direct-you = { $name } (you)
sidebar-new-message = New message
sidebar-browse-channels = Browse channels
sidebar-create-channel = Create channel
sidebar-create-category = Create new category
sidebar-mark-read = Mark as read
sidebar-mark-unread = Mark as unread
sidebar-mark-category-read = Mark category as read
sidebar-mute-category = Mute category
sidebar-copy-channel-list = Copy channel list
sidebar-search-category = Search in this category
sidebar-unmute-category = Unmute category
sidebar-favorite-remove = Remove from favorites
sidebar-favorite-add = Add to favorites
sidebar-unmute-conversation = Unmute conversation
sidebar-unmute-channel = Unmute channel
sidebar-mute-conversation = Mute conversation
sidebar-mute-channel = Mute channel
sidebar-open-split = Open in split view
sidebar-open-window = Open in new window
sidebar-copy-link = Copy link
sidebar-rename-for-me = Rename for me…
sidebar-copy-id = Copy channel ID
sidebar-add-members = Add members
sidebar-close-conversation = Close conversation
sidebar-leave-channel = Leave channel
sidebar-move-up = Move up
sidebar-move-down = Move down
sidebar-new-category = New category…
sidebar-move-to = Move to
# The menu of channels picked with Ctrl or Cmd and a click.
sidebar-picked = { $count } selected
sidebar-rename-category = Rename category
sidebar-category-up = Move category up
sidebar-collapse-all = Collapse all categories
sidebar-expand-all = Expand all categories
sidebar-category-down = Move category down
sidebar-delete-category = Delete category
sidebar-sort = Sort
sidebar-sort-alpha = Alphabetically
sidebar-sort-recent = Recent activity
sidebar-sort-manual = Manually
sidebar-team-menu = Team menu
sidebar-new = New
sidebar-new-label = New…
# Close on the sidebar when it slides in as a narrow window's drawer.
sidebar-close-drawer = Close sidebar
sidebar-unreads-filter = Unreads filter
sidebar-show-all = Show all channels
sidebar-show-unreads = Show unreads only
sidebar-row-options = Options for { $name }
sidebar-threads = Threads
sidebar-drafts = Drafts
sidebar-caught-up = You're all caught up
sidebar-caught-up-hint = Nothing unread. Turn the filter off to see every channel.
sidebar-channel-options = Channel options
sidebar-categories = Categories
# The jump row: a field look-alike that opens the quick switcher.
sidebar-jump = Search or jump…
sidebar-jump-tip = Jump to a channel or person, or search messages
sidebar-jump-label = Jump to a channel or person, or search messages, { $keys }
# The rows above the tree.
sidebar-unreads = Unreads
sidebar-important = Mentions and messages
sidebar-muted-mentions = Mentions in muted channels
taskbar-unread-messages = Unread messages
sidebar-mentions = Mentions
sidebar-saved = Saved
# Section headers: the count a collapsed section shows, and its buttons.
sidebar-section-unread = · { $count } unread
sidebar-section-options = { $name } options
sidebar-section-add = { $action } in { $name }
sidebar-show-unread-only = Show unread only
# The same button while its dot shows: a mention or a direct message is unread.
sidebar-show-unread-waiting = Show unread only. A mention or direct message is waiting.
# The chip that says the unreads filter is on.
sidebar-unread-only = Unread only
sidebar-filter-off = Unread only filter is on. Turn it off
# The pills that point at unread rows out of view.
sidebar-unread-above = { $count } unread above
sidebar-unread-below = { $count } unread below
# The footer.
sidebar-dnd = Do not disturb
sidebar-help = Help
sidebar-settings = Settings
# The peek card on an unread row (spec sidebar-and-full-height-window §2.5).
# The tooltip on a channel's red mention count: a mention is in an urgent message.
sidebar-urgent-mention = You have an urgent mention
sidebar-peek-mentions = { $count ->
    [one] 1 mention
   *[other] { $count } mentions
}
sidebar-peek-unread = unread
sidebar-peek-read = Mark read
sidebar-peek-open = Open
# Someone else removed you from a channel.
removed-title = Removed from { $channel }
removed-detail = { $remover } removed you from { $channel }.
removed-someone = Someone
# Before the Mark all read shortcut clears the team (#1357). $shortcut is the key, such as Shift+Esc.
mark-all-read-title = Mark all messages as read?
mark-all-read-detail = { $shortcut } marks every message in this team's channels, direct messages and threads as read. Are you sure?
mark-all-read-quiet = Don't ask me again
mark-all-read-confirm = Mark all read
sidebar-close-read = Close read conversations ({ $count })
close-read-title = Close { $count ->
    [one] 1 read conversation
   *[other] { $count } read conversations
}?
close-read-detail = They leave the sidebar. Each comes back when someone writes, or from New message.
close-read-confirm = Close
sidebar-tag = Color tag
sidebar-tag-none = No color
sidebar-hide-row = Hide until I'm mentioned
sidebar-hide-row-until-new = Hide until something new
sidebar-show-row = Show in sidebar
sidebar-tag-tip = Tagged { $color }
sidebar-tag-red = Red
sidebar-tag-orange = Orange
sidebar-tag-yellow = Yellow
sidebar-tag-green = Green
sidebar-tag-blue = Blue
sidebar-tag-purple = Purple
# Last activity at a row's end: as short as possible.
sidebar-ago-now = now
sidebar-ago-minutes = { $count }m
sidebar-ago-hours = { $count }h
