## What a channel says by itself (system_lines.rs): who came and went, and
## what changed.
##
## { $names } is the list below, or one person. { $who } says who that is:
## "you" for the reader alone, "one" for one other person, "two", or "many".
## { $count } is how many people they are. { $by } is who added them.

system-you = You
# A person Matty has not loaded yet.
system-someone = Someone
system-names-two = { $first } and { $second }
system-names-three = { $first }, { $second } and { $third }
system-names-more = { $first }, { $second } and { $count } others

system-join-channel = { $names } joined the channel.
system-guest-join-channel = { $names } joined the channel as a guest.
system-leave-channel = { $names } left the channel.
system-join-team = { $names } joined the team.
system-leave-team = { $names } left the team.
system-add-to-channel = { $who ->
    [you] { $names } were added to the channel by { $by }.
    [many] { $names } were added to the channel by { $by }.
   *[other] { $names } added to the channel by { $by }.
}
system-add-guest-to-channel = { $who ->
    [you] { $names } were added to the channel as a guest by { $by }.
    [many] { $names } were added to the channel as a guest by { $by }.
   *[other] { $names } added to the channel as a guest by { $by }.
}
system-add-to-team = { $who ->
    [you] { $names } were added to the team by { $by }.
    [many] { $names } were added to the team by { $by }.
   *[other] { $names } added to the team by { $by }.
}
system-remove-from-channel = { $who ->
    [one] { $names } was removed from the channel.
   *[other] { $names } were removed from the channel.
}
system-remove-from-team = { $who ->
    [one] { $names } was removed from the team.
   *[other] { $names } were removed from the team.
}

# { $old } and { $new } are what people wrote there.
system-header-set = { $by } updated the channel header to: { $new }
system-header-change = { $by } updated the channel header from: { $old } to: { $new }
system-header-remove = { $by } removed the channel header (was: { $old })
system-purpose-set = { $by } updated the channel purpose to: { $new }
system-purpose-change = { $by } updated the channel purpose from: { $old } to: { $new }
system-purpose-remove = { $by } removed the channel purpose (was: { $old })
system-name-set = { $by } updated the channel display name to: { $new }
system-name-change = { $by } updated the channel display name from: { $old } to: { $new }
system-name-remove = { $by } removed the channel display name (was: { $old })

system-archive = { $by } archived the channel
system-unarchive = { $by } unarchived the channel

# The text of a notification for a message that has files and no words.
notice-sent-files = { $count ->
    [one] Sent a file
   *[other] Sent { $count } files
}

# A plugin of the server, such as a virus scanner, refused a file.
# { $reason } is its own words.
notice-upload-blocked = Upload blocked: { $reason }
notice-file-blocked = The server blocked this file: { $reason }
