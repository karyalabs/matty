## Offline refusals and empty panes (offline.rs)

offline-title = You're offline
# The server answers but the account did not load; Matty tries again by itself.
offline-load-failed = Can't load your channels. Trying again…
# The computer's password store (keyring, wallet) that holds the session is locked or doesn't answer.
offline-locked = Matty connects once your password store is unlocked. Until then it shows what it has.
# A proxy in front of the server refused the authentication secret, usually because it was changed.
offline-needs-secret = This server needs a new authentication secret. Your server's administrator has it.
offline-enter-secret = Enter secret
# A refused action's toast: what did not happen, then when it can work again.
offline-notice = { $refused } Try again when you're back online.
# In a dialog that says itself what went wrong, such as Security.
offline-dialog = You're offline. Try again when you're back online.
# The same when the server refused it: what did not happen, then why.
refused-notice = { $refused } { $reason }
# $names is a list of people, such as "Ada and Sam"; everyone else was added.
refused-add-members = Couldn't add { $names }. { $reason }
# On the notice for an edit the server refused, or a message the full disk has no room for: copies what the user wrote.
refused-copy-text = Copy my text
refused-dismiss = Dismiss

offline-add-reaction = Couldn't add the reaction.
offline-remove-reaction = Couldn't remove the reaction.
offline-edit = Couldn't save your edit.
offline-store-message = Couldn't save your message on this computer.
offline-remove-link-preview = Couldn't remove the link preview.
offline-delete = Couldn't delete the message.
offline-save-message = Couldn't save the message.
offline-unsave-message = Couldn't remove the message from Saved.
offline-pin-message = Couldn't pin the message.
offline-unpin-message = Couldn't unpin the message.
offline-mark-unread = Couldn't mark the message unread.
offline-set-reminder = Couldn't set the reminder.
offline-acknowledge = Couldn't acknowledge the message.
offline-remove-acknowledgement = Couldn't remove your acknowledgement.
offline-schedule-message = Couldn't schedule the message.
offline-change-scheduled-message = Couldn't change the scheduled message.
offline-send-scheduled-now = Couldn't send now. The original schedule is unchanged.
offline-delete-scheduled-message = Couldn't delete the scheduled message.
offline-run-action = Couldn't send your choice to the integration.
offline-run-command = Couldn't run the command.
offline-follow-thread = Couldn't follow the thread.
offline-unfollow-thread = Couldn't unfollow the thread.
offline-open-direct-message = Couldn't open the conversation.
offline-join-channel = Couldn't join the channel.
offline-leave-channel = Couldn't leave the channel.
offline-join-team = Couldn't join the team.
offline-create-team = Couldn't create the team.
offline-create-group = Couldn't create the group.
offline-change-group = Couldn't change the group.
offline-convert-group-message = Couldn't convert the group message.
offline-test-notification = Couldn't send the test notification.
offline-leave-team = Couldn't leave the team.
offline-archive-channel = Couldn't archive the channel.
offline-unarchive-channel = Couldn't unarchive the channel.
offline-team-settings = Couldn't change the team's settings.
offline-team-members = Couldn't change the team's members.
offline-create-channel = Couldn't create the channel.
offline-change-channel = Couldn't change the channel.
offline-change-channel-privacy = Couldn't make the channel private.
offline-change-notifications = Couldn't change the channel's notifications.
offline-add-members = Couldn't add the members.
offline-remove-member = Couldn't remove the member.
offline-set-status = Couldn't change your status.
offline-save-your-profile = Couldn't save your profile.
offline-change-your-picture = Couldn't change your picture.
offline-remove-your-picture = Couldn't remove your picture.
offline-move-thread = Couldn't move the thread.
offline-report-message = Couldn't report the message.
offline-reveal-message = Couldn't show the message.
offline-jump-to-date = Couldn't go to that date.
offline-channel-admin = Couldn't change the member's role.
offline-add-to-team = Couldn't add people to the team.
offline-invite-by-email = Couldn't send the invites.
offline-mark-threads-read = Couldn't mark the threads as read.
offline-change-sidebar = Couldn't change your sidebar.
offline-notification-settings = Couldn't save your notification settings.
offline-sign-out-session = Couldn't sign out that session.
offline-deauthorize-app = Couldn't remove that app's access.
offline-add-emoji = Couldn't add the emoji.
offline-delete-emoji = Couldn't delete the emoji.
offline-add-bookmark = Couldn't add the bookmark.
offline-change-bookmark = Couldn't change the bookmark.
offline-delete-bookmark = Couldn't delete the bookmark.
offline-answer-terms = Couldn't send your answer to the terms.

# The right pane while offline, by what it lists.
offline-empty-search = Search runs on the server. Try again when you're back online.
offline-empty-mentions = None of the messages on this computer mention you. More load when you're back online.
offline-empty-unreads = Unread messages load from the server when you're back online.
offline-empty-saved = None of your saved messages are on this computer yet. They load when you're back online.
offline-empty-files = A channel's files load from the server when you're back online.
offline-empty-pinned = None of this channel's pinned messages are on this computer yet. They load when you're back online.
offline-empty-thread = Matty hasn't saved this thread on this computer yet. Its replies load when you're back online.

## Messages waiting to send, in the connection banner (main_window/outbox.rs, #2158)

outbox-count = { $count ->
    [one] 1 message waiting to send
   *[other] { $count } messages waiting to send
}
outbox-count-failed = { $count ->
    [one] 1 message not sent
   *[other] { $count } messages not sent
}
outbox-title = Messages waiting to send
outbox-title-failed = Messages not sent
outbox-waiting = Waiting to send
outbox-uploading = { $count ->
    [one] Waiting to upload 1 file
   *[other] Waiting to upload { $count } files
}
outbox-files = { $count ->
    [one] 1 file
   *[other] { $count } files
}
outbox-unknown-place = A conversation
outbox-jump = Jump to message
outbox-edit = Take back to edit
outbox-discard = Discard
outbox-discarded = Message discarded
outbox-undo = Undo
