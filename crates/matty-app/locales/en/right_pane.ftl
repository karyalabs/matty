## The right pane (right_pane.rs): threads, search, channel info and
## the saved, pinned, mentions and unreads listings.

pane-thread = Thread
pane-channel-info = Channel info
pane-files = Files
# The stand-in for a thread root the server no longer has.
pane-root-gone = Part of this thread has been deleted due to a data retention policy. You can no longer reply to this thread.
# The stand-in for a thread root someone deleted while the thread was open.
pane-root-deleted = This message was deleted, with its replies. You can no longer reply to this thread.
# In place of the reply box under either stand-in.
pane-root-gone-closed = You can no longer reply to this thread.
pane-pinned = Pinned messages
pane-saved = Saved messages
pane-mentions = Recent mentions
pane-unreads = Unreads
pane-search = Search
pane-profile = Profile

pane-open-in-window = Open in new window
pane-expand = Expand
pane-collapse = Collapse
pane-message-actions = Message actions
pane-jump = Jump
# What a screen reader calls the Jump and Done buttons beside a message or a file.
pane-jump-to-message = Jump to { $author }'s message
pane-jump-to-file = Jump to { $name }
pane-loading = Loading…
# Saved messages, mentions, pins or files that did not come. $reason is a sentence, such as "The server had a problem. Try again in a minute."
pane-load-failed = Couldn't load this list
pane-load-failed-detail = { $reason } Everything in it is safe on the server.

## The thread

pane-reply-placeholder = Reply to this thread…
# What a screen reader calls the reply box; the channel's is "Message".
pane-reply-box = Reply to thread
pane-reply = Reply
# Sends the reply into the thread and the same text to its channel (#2029).
pane-reply-to-channel = Reply and send to the channel
pane-drop = Files go into your reply.
pane-replies = { $count ->
        [one] { $count } reply
       *[other] { $count } replies
    }
pane-following = Following
pane-thread-mute = Mute replies (mentions still notify)
pane-thread-unmute = Unmute replies
pane-waiting-on = Waiting on { $names }
pane-ask-again = Ask again
pane-ask-again-label = Ask { $names } again
pane-links-thread = Links in this thread
pane-waiting-show = Show who this thread waits on
pane-links-placeholder = Find a link in this thread
pane-links-placeholder-older = Find a link in the loaded replies (earlier ones are not loaded)
pane-waiting-dismiss-label = Stop showing that this thread waits on { $names }
pane-follow = Follow
pane-older-offline = Older replies load when you're back online.
pane-older-failed = Couldn't load older replies.
# The thread's first message is here and its replies did not come.
pane-replies-failed = Couldn't load all the replies.
pane-older-loading = Loading older replies
pane-older-loading-text = Loading older replies…
pane-no-thread = No thread open
pane-no-thread-detail = Hover a message and choose Reply in thread, or select it and press R, to follow it here.
pane-thread-failed = Couldn't load this thread
pane-thread-failed-detail = The server didn't answer as expected. The thread is safe there.
pane-discard-place = the channel

## A message's menu and hover toolbar

pane-local-times = Local time
pane-local-time = { $time } · { $count ->
    [one] 1 person
   *[other] { $count } people
}
pane-work-hours = All at work { $start }–{ $end } your time
pane-work-hours-none = No hour finds everyone at work
pane-local-times-partial = Time zones known for { $known } of { $count } members.
pane-copy-link = Copy link
# A submenu: Copy thread, Links in this thread and the like.
pane-this-thread = This thread

## Search

pane-search-placeholder = Search messages
pane-back = Back
pane-back-search = Back to search results
pane-back-saved = Back to saved messages
pane-back-pinned = Back to pinned messages
pane-back-mentions = Back to recent mentions
pane-back-files = Back to channel files
pane-search-empty = Find a message
pane-search-empty-detail = Search for words or an “exact phrase”. Narrow it with from:@person, in:#channel, or on:, before: and after: a date. Put - in front of any of these to leave it out.
pane-search-from = From
pane-search-in = In channel
pane-search-reset = Clear search
pane-searching = Searching for “{ $query }”…
pane-search-count = { $count ->
        [one] { $count } result for “{ $query }”
       *[other] { $count } results for “{ $query }”
    }
pane-search-nothing = Nothing matched
pane-search-nothing-detail = Try fewer words or remove a filter.
# The server did not answer, or there is none to ask.
pane-search-this-computer = Only messages on this computer. The server may have more.
pane-search-nothing-here = Nothing on this computer matched
pane-search-nothing-here-detail = The server couldn't be searched. It may have more messages.
pane-search-all-channels = All { $count }
pane-search-in-channel = { $channel } { $count }
pane-search-leave-out = Leave { $channel } out
pane-search-hide-muted = { $count ->
    [one] Hide 1 result from muted channels
   *[other] Hide { $count } results from muted channels
}
pane-search-with-files = With files
pane-search-with-links = With links
pane-search-oldest = Oldest first
pane-search-no-bots = No bots
pane-search-per-thread = One per thread
pane-search-oldest-loaded = Oldest loaded first; more may be older
pane-search-with-hidden = { $count ->
    [one] 1 loaded result hidden
   *[other] { $count } loaded results hidden
}
pane-search-all-muted = Only muted channels matched
pane-search-all-muted-detail = Untick the box above to see those results.
pane-search-results = Search results
pane-search-messages-tab = Messages ({ $count }{ $more })
pane-search-files-tab = Files ({ $count })
pane-search-suggestion = Search { $query }
pane-search-more = Show more results
pane-search-mine = My messages
pane-search-scope = Search in
pane-search-this-team = This team
pane-search-copy = Copy results
pane-search-copy-detail = Copy the { $count } results shown as a list of links
pane-search-copy-line = { $author } in { $channel }: { $text }
pane-search-save = Save as a file…
pane-search-save-detail = Save the { $count } results shown as a Markdown file
pane-search-file-title = Search: { $query }
pane-search-file-summary = Saved { $date }. { $shown ->
    [one] 1 result
   *[other] { $shown } results
} shown of { $found } found; more may be on the server.
pane-search-file-heading = { $author } in { $channel }, { $when }
pane-search-file-link = Open the message
pane-search-this-week = This week
pane-search-this-month = This month
pane-search-date = Search { $date } only
pane-search-all-teams = All teams
pane-search-loading-more = Loading more…
pane-recent-searches = Recent searches
pane-recent-clear = Clear
pane-pinned-searches = Pinned searches
pane-search-pin = Pin this search
pane-search-unpin = Unpin
# Naming a pinned search (#1884).
pane-search-name = Name this search
pane-search-name-label = Name for this search
pane-search-name-placeholder = A name, such as Failed deploys
pane-recent-again = Search again for { $query }
pane-today = Today
pane-yesterday = Yesterday
pane-weekday-monday = Monday
pane-weekday-tuesday = Tuesday
pane-weekday-wednesday = Wednesday
pane-weekday-thursday = Thursday
pane-weekday-friday = Friday
pane-weekday-saturday = Saturday
pane-weekday-sunday = Sunday

## Files, pinned, saved, mentions and unreads

pane-files-empty = No files yet
pane-files-empty-detail = Files shared in this channel show up here.
pane-file-kind = File type
pane-file-kind-none = No files match.
pane-files-from = From { $name }
pane-files-from-clear = Show files from anyone, not only { $name }
pane-files-only-from = Only files from { $name }
pane-file-kind-all = All file types
pane-file-kind-documents = Documents
pane-file-kind-spreadsheets = Spreadsheets
pane-file-kind-presentations = Presentations
pane-file-kind-code = Code
pane-file-kind-images = Images
pane-file-kind-audio = Audio
pane-file-kind-video = Video
pane-pinned-empty = Nothing pinned yet
pane-pinned-empty-detail = Pin a message from its More menu to keep it here for everyone.
pane-saved-empty = Nothing saved yet
pane-saved-empty-detail = Save a message from its hover toolbar to find it here later.
pane-saved-to-do = To do ({ $count })
pane-saved-done = Done ({ $count })
pane-saved-mark-done = Done
pane-saved-mark-done-label = Done with { $author }'s message
pane-saved-undo-done = Undo
pane-saved-due = Do by
pane-saved-due-on = Do by { $date }
pane-saved-due-today = Today
pane-saved-due-tomorrow = Tomorrow
pane-saved-due-monday = Next Monday
pane-saved-due-week = In a week
pane-saved-due-clear = No date
pane-saved-note-add = Note
pane-saved-note-edit = Edit note
pane-saved-clear-done = Clear done
pane-saved-copy-checklist = Copy as checklist
pane-saved-to-do-empty = All done
pane-saved-to-do-empty-detail = Every saved message is marked done. They wait on the Done tab until you clear them.
pane-saved-done-empty = Nothing done yet
pane-saved-done-empty-detail = Mark a saved message done to move it here without unsaving it.
pane-mentions-empty = No mentions yet
pane-mentions-empty-detail = Messages that mention you or your keywords show up here.
pane-mentions-filtered-empty = No matching mentions
pane-mentions-filtered-empty-detail = Try another date or mention type.
pane-mentions-date = Date
pane-mentions-date-any = Any time
pane-mentions-date-today = Today
pane-mentions-date-week = Last 7 days
pane-mentions-type = Mention type
pane-mentions-type-all = All mentions
pane-mentions-type-direct = Directly mentioning you
pane-mentions-type-group = Group mentions
pane-mentions-type-keyword = Keywords
pane-unreads-empty = You're all caught up
pane-unreads-mentions = Mentions
pane-unreads-empty-detail = Unread messages from every channel in the team show up here.

## Channel info

pane-favorite = Favorite
pane-favorited = Favorited
pane-mute = Mute
pane-muted = Muted
pane-pinned-count = { $count } pinned
pane-files-count = { $count ->
    [one] 1 file
   *[other] { $count } files
}
pane-channel-id = ID: { $id }
pane-channel-handle = Channel handle: { $handle }
pane-archived = This channel is archived.
pane-add-purpose = Add a channel purpose
pane-add-header = Add a channel header
pane-rename-channel = Rename channel
pane-edit-purpose = Edit channel purpose
pane-edit-header = Edit channel header
pane-leave = Leave
pane-notifications = Notifications
pane-leave-channel = Leave channel
pane-members = Members · { $count }
# The count did not come from the server.
pane-members-uncounted = Members
pane-members-failed = Couldn't load all the members. { $reason }
pane-copy-members = Copy the member list
pane-copy-list = Copy list
pane-copied = Copied
pane-member-local-time = { $time }
pane-copy-emails = Copy e-mails
pane-copy-emails-detail = Copy the members' e-mail addresses, comma-separated, for an invite
pane-emails-copied-some = Copied, { $missing ->
    [one] 1 hidden
   *[other] { $missing } hidden
}
pane-unsaved = Removed from saved
pane-unpinned = Unpinned
pane-add-members = Add members
pane-add = Add
pane-all-members = Show all { $count } members
pane-search-members = Search members
pane-guests-only-removable = Everyone on the team is in this channel, so you can only remove guests.
pane-channel-admins = Channel admins
pane-members-online = Online · { $count }
pane-members-offline = Offline · { $count }
pane-make-admin = Make channel admin
pane-remove-admin = Remove channel admin
pane-remove-member = Remove from channel
pane-admin = Admin
pane-member = Member
pane-manage = Manage
pane-leave-this-channel = this channel
# Your private note on a channel (#1526).
pane-note-add = Add a private note
pane-mine-title = Only for me
pane-mine-reset = Reset
pane-mine-reset-title = Reset your choices here?
pane-mine-reset-detail = { $count } choices for this channel go back to normal. Your private note stays.
pane-mine-account = Follows your account
pane-mine-computer = On this computer
pane-mine-alias = Your name for it: { $name }
pane-mine-tag = Color tag: { $color }
pane-mine-hidden = Hidden from the sidebar until you're mentioned
pane-mine-hidden-until-new = Hidden from the sidebar until something new
pane-mine-guard = Asks before you send here
pane-mine-keep-unread = Stays unread when you open it
pane-mine-spaced = Notifies at most once every { $minutes } minutes
pane-mine-keywords = Your keywords don't notify here
pane-mine-integrations = Bot and integration posts hidden
pane-mine-activity = Join and leave messages hidden
pane-mine-changes = Header and purpose changes hidden
pane-mine-previews = Link previews start collapsed
pane-mine-note = Your note shows above the message box
pane-mine-opens-newest = Opens at the newest message
pane-mine-opens-left-off = Opens where you left off
pane-mine-display-standard = Shows messages in Standard
pane-mine-display-compact = Shows messages in Compact
pane-mine-own-keywords = Your keywords for this channel: { $words }
pane-mine-header-watch = Header changes notify you
pane-mine-join-watch = Someone joining notifies you
pane-mine-replies = { $count ->
    [one] 1 saved reply pinned here
   *[other] { $count } saved replies pinned here
}
pane-note-edit = Edit note
pane-thread-only-show = Show only their replies
pane-thread-only = Only { $name }'s replies ({ $count })
pane-thread-only-partial = older replies not loaded
pane-thread-only-clear = Show every reply
pane-note-composer-show = Show above the message box
pane-note-composer-hide = Hide from the message box

## Edit history (#963)

pane-edit-history = Edit history
pane-current-version = Current version
pane-earlier-version = Earlier version
pane-restore = Restore
# Comparing an earlier version with the next (#1524).
pane-show-changes = Show changes
pane-hide-changes = Hide changes
pane-changes-too-long = This version is too long to compare.
# Filtering Saved and Pinned messages (#1511).
pane-filter-placeholder = Type to filter
pane-filter-clear = Clear filter
pane-filter-empty = No messages match
pane-filter-empty-detail = Try other words, or clear the filter.
pane-copy-thread = Copy thread
pane-save-thread = Save thread as a file…
pane-save-thread-done = Saved { $file }.
pane-save-thread-partial = { $count ->
    [one] Saved { $file }, without 1 earlier reply that was not loaded.
   *[other] Saved { $file }, without { $count } earlier replies that were not loaded.
}
pane-save-thread-failed = Could not save the thread. Try another folder.
pane-mention-thread = Mention everyone in this thread
pane-save-mention-list = Save these people as a mention list…
pane-save-mention-list-short = Mention list
pane-thread-emails = Copy e-mail addresses of people here
pane-copy-thread-unloaded = { $count ->
    [one] (1 earlier reply not loaded)
   *[other] ({ $count } earlier replies not loaded)
}
pane-mentions-recent = Recent
pane-mentions-done = Handled ({ $count })
pane-mentions-later-tab = Later ({ $count })
pane-mentions-later = Later
pane-mentions-later-label = Answer { $author }'s mention later
pane-mentions-wake = Bring back
pane-mentions-wake-label = Bring { $author }'s mention back now
pane-mentions-handle-all = Mark all handled
# The mentions the filters show, marked handled.
pane-mentions-handle-shown = { $count ->
    [one] Handle 1 shown
   *[other] Handle { $count } shown
}
pane-mentions-handled-all = { $count ->
    [one] 1 mention marked handled
   *[other] { $count } mentions marked handled
}
pane-mentions-mark-done = Mark handled
# The tooltips of Mark handled and, on the Handled tab, Undo.
pane-mentions-mark-done-tip = Move to Handled
pane-mentions-undo-done-tip = Move back to Recent
# The button after the filter, whose menu marks all of them.
pane-mentions-more = More options
pane-mentions-mark-done-label = Mark { $author }'s mention as handled
pane-mentions-undo-done-label = Move { $author }'s mention back to Recent
pane-mentions-recent-empty = No recent mentions left here
pane-mentions-recent-empty-detail = The others are under Handled or Later.
pane-thread-files = Files in this thread
pane-thread-files-download = Download all
pane-thread-files-count = { $count ->
    [one] 1 file in this thread
   *[other] { $count } files in this thread
}
pane-back-thread = Back to thread
pane-saved-only = Only { $channel }
pane-saved-only-clear = Show saved messages from every channel, not only { $channel }
pane-continue-in-channel = Continue in the channel

## Before a reply to a long-quiet thread (#1810)

pane-quiet-title = Reply to a quiet thread?
pane-quiet-days = Nobody has replied here for { $count } days. Your reply notifies everyone following the thread.
pane-quiet-months = Nobody has replied here for { $count } months. Your reply notifies everyone following the thread.
pane-quiet-send = Reply anyway

## Search between two dates (#1872)
search-between = Between…
search-between-title = Search between two dates
search-between-first = Pick the first day.
search-between-last = From { $from }. Now pick the last day.
search-between-back = Change the first day
