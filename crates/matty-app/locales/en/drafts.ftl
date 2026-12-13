## Drafts view (drafts.rs)

drafts-title = Drafts
drafts-tabs = Drafts and scheduled messages
drafts-tab-count = Drafts ({ $count })
drafts-scheduled = Scheduled
drafts-scheduled-count = Scheduled ({ $count })
drafts-unsent = { $count ->
    [one] 1 unsent message
   *[other] { $count } unsent messages
}
# Card headings, as Mattermost's Drafts writes them.
drafts-in = In: { $channel }
drafts-thread-in = Thread in: { $channel }
drafts-to = To: { $channel }
drafts-thread-to = Thread to: { $channel }
drafts-delete = Delete
drafts-open = Open
drafts-send = Send
drafts-schedule = Schedule
drafts-move = Move…
drafts-copy = Copy
# A draft set aside from its composer (#1886).
drafts-set-aside-when = Set aside { $when }
drafts-aside-done = Draft set aside. It waits in Drafts.
drafts-copied = Draft copied
drafts-moved = Draft moved to { $channel }
drafts-move-files = A draft with files stays where it is: files belong to their channel.
drafts-empty = No drafts
drafts-empty-hint = Anything you type and leave unsent waits here.
drafts-filter-placeholder = Filter drafts
drafts-filter-count = { $shown } of { $total }
drafts-filter-clear = Clear draft filter
drafts-filter-empty = No drafts match
drafts-filter-empty-detail = Try other words, or clear the filter.
drafts-cancel = Cancel
drafts-delete-title = Delete draft
drafts-delete-text = Are you sure you want to delete this draft to { $name }?
drafts-delete-confirm = Yes, delete
drafts-delete-all = Delete all
drafts-deleted = { $count ->
    [one] Draft deleted
   *[other] { $count } drafts deleted
}
# A draft the server dropped because of another device, as after the user
# sent a message there.
drafts-deleted-elsewhere = Draft deleted on another device
drafts-deleted-undo = Undo
drafts-delete-all-title = Delete all drafts
drafts-delete-all-text = { $count ->
    [one] Delete your draft? You can undo this for a few seconds.
   *[other] Delete all { $count } drafts? You can undo this for a few seconds.
}
drafts-delete-all-confirm = Yes, delete all
drafts-delete-old = Delete old ({ $count })
drafts-delete-old-title = Delete old drafts
drafts-delete-old-text = { $count ->
    [one] Delete the draft you haven't touched in { $days } days? Drafts with files are kept. You can undo this for a few seconds.
   *[other] Delete the { $count } drafts you haven't touched in { $days } days? Drafts with files are kept. You can undo this for a few seconds.
}
drafts-delete-old-confirm = { $count ->
    [one] Yes, delete it
   *[other] Yes, delete them
}
drafts-send-title = Send message now
drafts-send-text = Are you sure you want to send this message to { $name }?
drafts-send-confirm = Yes, send now
drafts-sort = Order
drafts-sort-newest = Newest first
drafts-sort-oldest = Oldest first
drafts-sort-channel = By channel
draft-options = Draft options
drafts-options = Manage drafts
drafts-menu = Draft actions
