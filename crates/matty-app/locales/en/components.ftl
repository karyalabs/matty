# Words that gpuicn's components draw or say on their own. English takes them
# from gpuicn, so this file changes nothing in it: it is the source for a
# translation, kept the same by a test (i18n.rs).

ui-close = Close
ui-close-notification = Close notification
ui-loading = Loading
ui-read-only = Read only
ui-required = { $name } (required)
ui-one-time-code = One-time code
ui-invalid-value = Invalid value
ui-unavailable = Unavailable
ui-no-results = No results found.
ui-no-items = No items
ui-list-instructions = Use arrow keys to navigate and Enter to activate.
ui-multi-select-instructions = Multi-select list. Use arrows to navigate, Shift for a range, Command or Control to toggle.
ui-selection = Selection
ui-select-placeholder = Select…
ui-invalid-selection = { $name } (invalid value)
ui-navigation = Navigation
ui-toggle-sidebar = Toggle sidebar
ui-current-destination = current destination
ui-expanded = expanded
ui-collapsed = collapsed
ui-cut = Cut
ui-copy = Copy
ui-paste = Paste
ui-select-all = Select All
ui-decrease-value = Decrease value
ui-increase-value = Increase value
ui-minimize = Minimize
ui-maximize = Maximize
ui-restore = Restore
ui-uploading = Uploading… { $percent }%
ui-upload-failed = Upload failed
ui-remove = Remove { $name }
ui-retry-upload = Retry uploading { $name }
ui-previous-month = Previous month
ui-next-month = Next month
ui-weekday = { $weekday }
ui-weekday-short = { $weekday }
ui-month = { $month }
ui-month-year = { $month } { $year }
ui-long-date = { $weekday }, { $month } { $day }, { $year }
ui-short-date = { $month } { $day }, { $year }
ui-today = today
ui-pick-date = Pick a date
ui-pick-date-time = Pick a date and time
ui-time-field = Time, { $time }
ui-hour = Hour
ui-am = AM
ui-pm = PM
ui-day-period = AM or PM
ui-minute = Minute
ui-done = Done
ui-carousel = Carousel
ui-previous-slide = Previous slide
ui-next-slide = Next slide
ui-search-commands = Search commands
ui-commands = Commands
ui-command-palette = Command palette
ui-message = Message
ui-people = People
ui-channels = Channels
ui-emoji = Emoji
ui-suggestions = Suggestions
ui-load-image = Load image
ui-load-image-from = Load image from { $name }
ui-expand-preview = Show image preview
ui-collapse-preview = Hide image preview
ui-remove-preview = Remove preview
ui-attachment = Attachment
ui-jump = Jump
ui-jump-to-message-from = Jump to the message from { $name }
ui-originally-posted-in = Originally posted in { $name }
ui-show-more = Show more
ui-show-less = Show less
ui-copy-code = Copy code
ui-copied = Copied
ui-quoted-message-from = Quoted message from { $name }
ui-emoji-search = Search emoji
ui-emoji-search-results = Search results
ui-emoji-frequently-used = Frequently used
ui-emoji-recently-used = Recently used
ui-emoji-custom = Custom
ui-emoji-categories = Emoji categories
ui-emoji-none = No emoji found.
ui-emoji-skin-tone = Skin tone
ui-gif-search = Search GIFs
ui-gifs = GIFs
ui-gif-none = No GIFs found.
ui-emoji-skin-tone-name = { $tone ->
   *[0] Default skin tone
    [1] Light skin tone
    [2] Medium-light skin tone
    [3] Medium skin tone
    [4] Medium-dark skin tone
    [5] Dark skin tone
}
ui-previous-image = Previous image
ui-next-image = Next image
ui-image = Image
ui-zoom-out = Zoom out
ui-zoom-in = Zoom in
ui-image-viewer = Image viewer: { $name }
ui-position = { $index } of { $count }
ui-zoom = Zoom { $percent }%
ui-zoom-actual-size = Zoom { $percent }%, show at actual size
ui-zoom-fit-width = Zoom { $percent }%, fit to width
ui-actual-size = Actual size
ui-fit-width = Fit to width
ui-zoom-fit-window = Zoom { $percent }%, fit to window
ui-fit-window = Fit to window
ui-message-failed = Message failed to send.
ui-retry = Retry
ui-delete = Delete
ui-add-reaction = Add reaction
ui-jump-to-latest = Jump to latest
ui-new-messages = { $count ->
    [one] 1 new message
   *[other] { $count } new messages
}
ui-status-online = online
ui-status-away = away
ui-status-dnd = do not disturb
ui-status-offline = offline
ui-names = { $count ->
    [0] { "" }
    [one] { $last }
   *[other] { $rest } and { $last }
}
ui-clear-selection = Clear selection
ui-show-options = Show options
ui-color-hue = Hue
ui-color-chroma = Chroma
ui-color-lightness = Lightness
ui-sort-instructions = Press Alt+Shift+{ $previous } or Alt+Shift+{ $next } to move the focused row.
ui-sort-group = { $name }, move with Alt+Shift+{ $previous } or { $next }
ui-moved = { $group ->
    [none] { $name } moved to position { $position } of { $count }
   *[other] { $name } moved to position { $position } of { $count } in { $group }
}
