## Quick switcher (switcher.rs, switcher/places.rs)

switcher-placeholder = Jump to a channel, person or team, or type words to search for…
switcher-add-to-placeholder = Add { $name } to a channel…
switcher-forward-placeholder = Forward to a channel or person…
switcher-move-placeholder = Move the thread to a channel or person…
switcher-move-mine-placeholder = Move your message to… (anyone it mentions hears again)
switcher-group-pinned-searches = Pinned searches
switcher-group-recent-searches = Recent searches
switcher-group-recent-threads = Recent threads
switcher-group-closed = Recently closed
switcher-move-draft-placeholder = Move the draft to a channel or person…
switcher-also-send-placeholder = Also send to a channel or person…
switcher-open-link = Open link
switcher-group-link = Link
switcher-search-messages = Search messages for “{ $query }”
switcher-group-messages = Messages
# Under the list while nothing is typed: opens message search.
switcher-search = Search messages
switcher-create-channel = Create channel “{ $name }”
switcher-group-create = New channel
switcher-group-matches = Channels and people
# People on the server without a conversation with the user yet.
switcher-group-people = Other people
# Public channels the user is not in: Enter joins and opens them.
switcher-group-joinable = Channels you can join
# Under "Other people" while the server is asked.
switcher-looking = Looking for people…
switcher-looking-channels = Looking for channels…
# Why someone is listed whose names shown don't have what was typed.
switcher-nickname = Nickname: { $name }
switcher-group-unread = Unread
switcher-group-recent = Recent
switcher-group-servers = Other servers
switcher-group-teams = Teams
switcher-no-server-match = No channels on other servers match
switcher-search-servers = Search all servers for “{ $query }”
# Words that find a row when typed, lowercase.
switcher-keyword-team = team
# A direct message whose person was deactivated, as the row's description.
switcher-deactivated = Deactivated
# The key hints under the switcher's list (#2170).
switcher-hint-open = Open
switcher-hint-split = Split
switcher-hint-window = Window
# Typed as is: a name, a colon, then a message.
switcher-hint-send-keys = name: message
switcher-hint-send = Quick send

## Command palette (Cmd/Ctrl+Shift+P)
palette-placeholder = Run a command…
palette-recent = Recent
palette-search-detail = New search of all messages
palette-focus-search-detail = Back to the open search
palette-find-detail = Find text in this channel
# A submenu's command in the palette, such as "Mute channel: For 1 hour".
palette-submenu = { $menu }: { $item }
# The menu's name before each presence, such as "Status: Away".
palette-status = Status
palette-row-up = Move up in the sidebar
palette-row-down = Move down in the sidebar
palette-settings-page = Settings: { $page }
palette-mark-read = Mark channel read
# The heading over the open channel's commands.
palette-group-channel = This channel
palette-group-matty = Matty
palette-recent-notifications = Recent notifications
palette-wrote-today = What I wrote today
palette-copy-open-items = Copy my open items
open-items-title = Open items, { $date }
open-items-waiting = Waiting for a reply
open-items-saved = Saved, to do by
open-items-saved-message = Saved message
open-items-scheduled = Scheduled
open-items-drafts = Drafts in
open-items-reminders = Reminders
open-items-none = Nothing open.
open-items-copied = { $count ->
    [one] 1 open item copied
   *[other] { $count } open items copied
}
palette-wrote-yesterday = What I wrote yesterday
palette-wrote-this-week = What I wrote this week
palette-wrote-last-week = What I wrote last week
recent-notifications-placeholder = Find a notification…
recent-notifications-actions = Actions
recent-notifications-mark-read = { $count ->
    [one] Mark this channel as read
   *[other] Mark these { $count } channels as read
}
recent-notifications-clear = Clear the list
palette-waiting = { $count ->
    [one] 1 message waiting for a reply
   *[other] { $count } messages waiting for a reply
}
palette-plate-drafts = { $count ->
    [one] 1 draft not sent
   *[other] { $count } drafts not sent
}
palette-plate-scheduled = { $count ->
    [one] 1 scheduled message
   *[other] { $count } scheduled messages
}
palette-plate-snoozed = { $count ->
    [one] 1 snoozed thread
   *[other] { $count } snoozed threads
}
# The heading over the open composer's commands: a table, a priority.
palette-group-composer = Your message
palette-burn-on = Turn on burn-on-read
palette-burn-off = Turn off burn-on-read
palette-group-conversation = This conversation
palette-group-message = Selected message
# "ada: running late" in the switcher sends it there without going there.
switcher-group-send = Send
switcher-send-to = Send to { $name }: { $text }
switcher-send-stay = Enter sends it and you stay here
switcher-sent = Sent to { $name }
switcher-sent-open = Open
switcher-send-offline = Couldn't send: you're offline.
switcher-send-too-long = Couldn't send: the message is longer than this server allows.
