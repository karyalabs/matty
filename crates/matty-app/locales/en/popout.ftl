## Pop-out windows (popout.rs) and the notices they share with the main
## window

popout-you = You
# The main window's title: the channel, Threads or Drafts.
window-title = { $place } - Matty
# The title with mentions waiting anywhere, as the web app's tab shows them.
window-title-mentions = ({ $count }) { $title }
# The title with unread messages but no mentions.
window-title-unread = * { $title }
popout-thread = Thread
popout-thread-in = Thread in { $place }
popout-saved = Saved messages
popout-mentions = Recent mentions
popout-pinned = Pinned messages
popout-files = Channel files
popout-files-in = Files in { $place }
popout-pinned-in = Pinned messages in { $place }
popout-search = Search results for “{ $query }”

notice-link-copied = Link copied
notice-links-copied = Links copied
notice-search-saved = Saved { $count ->
    [one] 1 result
   *[other] { $count } results
} as { $file }.
notice-search-save-failed = Could not save the results. Try another folder.
notice-checklist-copied = Checklist copied
notice-id-copied = Channel ID copied
notice-saved-due = { $count ->
    [one] 1 saved message is due today
   *[other] { $count } saved messages are due today
}
notice-saved-due-show = Show
notice-search-category-cut = { $count ->
    [one] Searching the first 20 channels; 1 more is left out.
   *[other] Searching the first 20 channels; { $count } more are left out.
}
notice-channel-list-copied = { $count ->
    [one] 1 channel copied as a list
   *[other] { $count } channels copied as a list
}
notice-no-own-message = You haven't posted in this channel
notice-no-own-message-loaded = None of your messages are loaded here yet. Scroll up to load older ones.
notice-no-new-messages = No new messages line in this channel
notice-no-own-reply = You haven't posted in this thread
notice-no-new-replies = No new messages line in this thread
notice-read-to-here-load = Newer messages aren't loaded yet. Scroll down to them first.
notice-quote-copied = Quote copied
notice-quote-too-long = Too long to quote in one message. Pick fewer messages.
notice-saved-picked = { $count ->
    [0] Already saved
    [one] Saved 1 message
   *[other] Saved { $count } messages
}
notice-mention-loaded = Mentioned the people in the loaded replies. Older replies may have more.
notice-mention-list-loaded = The list has the people in the loaded replies. Older replies may have more.
notice-mention-nobody = No one else to mention in this thread.
notice-thread-emails = { $count ->
    [one] Copied 1 e-mail address.
   *[other] Copied { $count } e-mail addresses.
}
notice-thread-emails-some = { $count ->
    [one] Copied 1 e-mail address; { $hidden } hidden by the server.
   *[other] Copied { $count } e-mail addresses; { $hidden } hidden by the server.
}
notice-thread-emails-loaded = { $count ->
    [one] Copied 1 e-mail address from the loaded replies.
   *[other] Copied { $count } e-mail addresses from the loaded replies.
}
notice-thread-emails-none = No e-mail addresses to copy in this thread.
notice-mention-cut = Mentioned the first 20 people. Add others by hand.
notice-mention-list-cut = The list keeps the first 50 people.
notice-version-restored = Message restored
notice-undo = Undo
notice-conversation-closed = Conversation closed
notice-channel-left = Left { $name }
notice-waiting-put-away = Waiting on line hidden for this thread
notice-link-failed = Couldn't copy the link. Try again once you're connected.
notice-integration-refused = The integration couldn't take that: { $error }
# An integration dialog's empty date field, its empty date and time field, and its empty
# multiple-choice field.
dialog-date-placeholder = Select a date
dialog-datetime-placeholder = Select a date and time
dialog-multiselect-placeholder = Choose one or more
# Under an optional single-choice field in an integration dialog, once something is picked.
dialog-radio-clear = Clear selection
# In an integration dialog, in place of a field of a kind this Matty is too old for.
dialog-unknown-part = Matty can't show this part of the form.
# A screen reader's name for a button in a message's text that waits for the server.
text-button-sending = { $name } (sending)
notice-reminder-30-minutes = Reminder set for 30 minutes from now
notice-reminder-1-hour = Reminder set for 1 hour from now
notice-reminder-2-hours = Reminder set for 2 hours from now
notice-reminder-tomorrow = Reminder set for tomorrow at 9:00
notice-reminder-at = { $day ->
    [today] Reminder set for today at { $time }
    [tomorrow] Reminder set for tomorrow at { $time }
   *[other] Reminder set for { $date } at { $time }
}
# The notice after scheduling a message.
notice-scheduled-at = { $day ->
    [today] Message scheduled for today at { $time }
    [tomorrow] Message scheduled for tomorrow at { $time }
   *[other] Message scheduled for { $date } at { $time }
}
# The notification when Do not disturb or quiet hours end (#1509).
paused-summary-title = While notifications were paused
away-summary-title = While you were away
paused-summary-mentions = { $count ->
    [one] 1 mention
   *[other] { $count } mentions
}
paused-summary-direct = { $count ->
    [one] 1 direct message
   *[other] { $count } direct messages
}
paused-summary-other = { $count ->
    [one] 1 other message
   *[other] { $count } other messages
}
paused-summary-two = { $first } and { $second }
paused-summary-three = { $first }, { $second } and { $third }
paused-summary-in = { $what } in { $count } channels
# A pop-out's title when more than one server is signed in to: the
# channel or listing, then the server's name.
popout-on-server = { $title } · { $server }
# A pop-out of a server other than the one the main window shows asked for
# something only the main window can do.
popout-other-server = Show { $server } in the main window first, then try again.
# Text could not be held, scheduled on this computer or set aside.
notice-text-not-kept = Couldn't keep your message for later. It's back in the message box.
# So many messages wait on this computer already that one more has no room.
notice-too-many-held = { $max } messages are already waiting to be sent. Yours is back in the message box.

# A screen reader's name for a part of an integration's message that opens and
# closes, when its heading has no words.
blocks-fold = More
