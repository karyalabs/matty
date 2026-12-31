## Threads view (threads.rs)

threads-title = Threads
threads-resize = Resize thread list
threads-filter = Show
threads-filter-all = All
threads-unread-count = { $count ->
    [one] 1 unread thread
   *[other] { $count } unread threads
}
threads-mention-count = { $count ->
    [one] 1 unread mention in Threads
   *[other] { $count } unread mentions in Threads
}
threads-filter-unread = Unread
threads-filter-unread-count = Unread { $count }
threads-filter-mine = Mine
threads-filter-mine-label = Threads I started
threads-filter-mentions = Mentions
threads-filter-mentions-label = Threads that mention me
threads-filter-no-bots-label = Leave out threads bots started, unless they mention me
threads-mark-all-read = Mark all as read
threads-mark-here-read = Mark threads in { $channel } as read
threads-options = Thread options
# For screen readers: which thread.
threads-options-label = Thread options, { $author } in { $channel }
threads-open-in-channel = Open in channel
threads-open-in-window = Open in new window
threads-copy-link = Copy link
threads-mark-read = Mark as read
threads-mark-unread = Mark as unread
threads-save = Save
threads-unsave = Remove from saved
threads-unfollow = Unfollow thread
threads-unfollowed = { $count ->
    [one] Unfollowed thread
   *[other] Unfollowed { $count } threads
}
threads-quiet-count = { $count ->
    [one] 1 thread quiet for { $days } days
   *[other] { $count } threads quiet for { $days } days
}
threads-unfollow-quiet = Unfollow them
threads-unfollowed-undo = Undo
threads-more-failed = Couldn't load more threads.
threads-retry = Retry
threads-loading = Loading threads
threads-loading-text = Loading threads…
threads-loading-more = Loading more threads
threads-loading-more-text = Loading more threads…
threads-in-channel = in { $channel }
threads-replies = { $count ->
    [one] 1 reply
   *[other] { $count } replies
}
threads-new-replies = { $count ->
    [one] 1 new reply
   *[other] { $count } new replies
}
# A thread row's accessible name.
threads-row-label = { $mentions ->
    [0] { $author }, { $replies }, in { $channel }
    [one] { $author }, { $replies }, 1 mention, in { $channel }
   *[other] { $author }, { $replies }, { $mentions } mentions, in { $channel }
}
threads-empty-unread = No unread threads
threads-empty-unread-hint = You are caught up. New replies will show here.
threads-empty-mine = No threads you started
threads-empty-mine-hint = When someone replies to a message of yours, the thread shows here.
threads-empty-mentions = No threads mention you
threads-empty-mentions-hint = Threads where someone mentions you show here.
threads-empty = No followed threads
threads-empty-hint = Reply in a thread, or choose Follow on one, and it shows up here.
threads-pick = Pick a thread to read it
threads-pick-hint = Nothing is marked read until you open it.
threads-catch-up = Catch up on your threads
threads-catch-up-hint = { $count ->
    [one] You have 1 thread with unread replies.
   *[other] You have { $count } threads with unread replies.
}
threads-show-unread = Show unread threads
threads-open-first-unread = Open first unread
# Before the newest reply's first line on an unread thread's row.
threads-latest-by = { $name }:
threads-end = That's the end of the list
threads-search = Search messages
threads-search-title = Looking for another conversation?
threads-search-hint = Find replies and conversations outside your followed threads.
# When a thread's newest reply came, as the list says it.
threads-ago-now = now
threads-ago-minutes = { $count ->
    [one] 1 minute ago
   *[other] { $count } minutes ago
}
threads-ago-hours = { $count ->
    [one] 1 hour ago
   *[other] { $count } hours ago
}
threads-ago-days = { $count ->
    [one] yesterday
   *[other] { $count } days ago
}
threads-ago-weeks = { $count ->
    [one] last week
   *[other] { $count } weeks ago
}
threads-ago-months = { $count ->
    [one] last month
   *[other] { $count } months ago
}
threads-ago-years = { $count ->
    [one] last year
   *[other] { $count } years ago
}
# Filtering the list by text (#1510).
threads-filter-placeholder = Filter threads
threads-filter-clear = Clear filter
threads-channel-only = Only threads in { $channel }
threads-channel-all = Show all
threads-no-match = No threads match
threads-no-match-hint = Try different words or clear your filters to see all threads.
threads-clear-filters = Clear filters
threads-filter-loaded = { $count ->
    [one] Only the thread loaded so far is filtered.
   *[other] Only the { $count } threads loaded so far are filtered.
}
threads-filter-load-more = Load more threads
threads-snooze = Snooze
threads-unsnooze = Unsnooze
threads-snoozed-until = { $day ->
    [today] Snoozed until today at { $time }
    [tomorrow] Snoozed until tomorrow at { $time }
   *[other] Snoozed until { $date } at { $time }
}
threads-snoozed-count = { $count ->
    [one] 1 snoozed thread
   *[other] { $count } snoozed threads
}
threads-snoozed-show = Show
threads-snoozed-hide = Hide
threads-pin = Pin to top
threads-unpin = Unpin
list-filters = Filters
list-filters-active = Filters ({ $count })
