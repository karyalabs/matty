## Profile card and editor (profile.rs, profile_editor.rs)

profile-local-time = { $time } local time
# The profile card's local time when their clock differs from yours.
profile-local-time-apart = { $time } local time ({ $apart })
profile-time-ahead = { $hours } hr ahead
profile-time-behind = { $hours } hr behind
profile-last-online-minutes = Last online { $minutes } min ago
profile-last-online-hours = Last online { $hours } hr ago
profile-last-online-yesterday = Last online yesterday
profile-last-online-date = Last online { $date }
profile-email-send = Email { $email }
profile-message = Message
profile-mention = Mention
profile-message-yourself = Send yourself a message
# On your own card when you have no custom status.
profile-set-status = Set a status
# The profile card's accessible name.
profile-card-label = { $name }'s profile
profile-view = View profile
# Picks a channel for the person on the card to join.
profile-add-to-channel = Add to channel
profile-role-system-admin = System Admin
profile-role-team-admin = Team Admin
profile-role-channel-admin = Channel Admin
profile-position = Position
profile-time-zone = Time zone
profile-edit-title = Edit profile
profile-edit-hint = People see these on your messages and profile card.
profile-first-name = First name
profile-last-name = Last name
profile-nickname = Nickname
profile-position-hint = Your job title, such as Product designer.
profile-username = Username
profile-username-hint = Others mention you with @ and this name.
profile-username-length = Use 3 to 22 characters.
profile-username-start = Start with a lowercase letter.
profile-username-characters = Use lowercase letters, digits, '.', '-' or '_'.
profile-email = Email
profile-email-hint = Where notifications and password resets go.
# The email of someone who signs in through GitLab, LDAP or another service.
profile-email-sso = You sign in through { $service }, so your email can't be changed here. Email notifications go to this address.
profile-email-confirm = Confirm the change with your current password.
profile-email-invalid = Enter an email address, such as ada@example.com.
profile-current-password = Current password
profile-picture = Your picture
profile-picture-prompt = Choose picture
profile-picture-upload = Upload picture…
profile-picture-hint = JPEG, PNG, GIF or BMP.
profile-picture-type = Choose a JPEG, PNG, GIF or BMP image.
profile-picture-unreadable = Couldn't read that file.
# Under a profile field an AD/LDAP, SAML or OAuth sign-in keeps in sync.
profile-handled-externally = Your sign-in service manages this. Change it there.
# The same, where the server's admin keeps the field.
profile-managed-by-admin = Your server's administrator manages this. Ask them to change it.
# A custom profile attribute's select with nothing chosen.
profile-attribute-none = None
profile-attribute-managed = Your admin manages this.
profile-save-failed = Couldn't save your profile: { $error }
# The card a webhook post's name opens, naming who made the integration.
webhook-made-by = This post was created by an integration from @{ $username }
profile-vip = Notify me about all their messages
profile-mention-lists = In my mention lists
profile-mention-list = On mention list { $name }
profile-quiet = Quiet their posts in channels
profile-dnd-allow = Notify me during Do not disturb
profile-online-watch = Notify me when they're online
profile-hide = Hide their messages
online-watch-title = { $name } is online
online-watch-body = You asked to hear when they're back.
# A private note the user keeps about someone, on their profile card.
profile-note-add = Add a note
profile-note-edit = Edit note
profile-note-mark = Your note: { $note }
note-title = Note about { $name }
self-note-title = Note to self
self-note-description = Posts to your own direct message, where you can find it later.
self-note-placeholder = Jot something down
self-note-send = Save note
self-note-send-anyway = Save anyway
self-note-secret = This looks like a password or key. It would be stored on the server. Save it anyway?
self-note-too-long = A note can be at most { $max } characters.
self-note-offline = You're offline. Your note stays here until you're back.
self-note-saved = Saved to your notes
self-note-open = Open
# Searching for a person's messages (#1528).
profile-find-messages = Find their messages
note-title-channel = Note on { $name }
note-title-alias = Rename { $name } for you
note-description-alias = Only you see this name, in your sidebar and the quick switcher. Leave it empty to use the real name again.
note-label-alias = Your name for it
note-description = Only you can see this. It follows you to your other devices.
note-label = Private note
note-placeholder = Where you met, what they work on…
note-placeholder-channel = Who to ask, where the runbook is…
note-title-saved = Note on { $name }'s message
note-placeholder-saved = Why you kept it, what to do next…
profile-copy-username = Copy username
profile-copy-email = Copy email address
profile-copied = Copied
profile-talked = Last message together: { $when }
