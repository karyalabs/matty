## Channel settings: rename, header, purpose and notifications (channel_settings.rs)

channel-edit-name-title = Rename channel
channel-edit-header-title = Edit header
channel-edit-purpose-title = Edit purpose
channel-edit-name-description = Everyone in the channel sees the new name.
channel-edit-url-label = URL
channel-edit-url-hint = You can use lowercase letters, numbers, dashes and underscores.
channel-edit-url-locked = Town Square's address can't change.
channel-edit-url-length = Use 2 to 64 characters.
channel-edit-url-characters = Use only lowercase letters, numbers, dashes and underscores.
channel-edit-url-ends = Start and end with a letter or number.
channel-edit-url-underscores = Two underscores in a row aren't allowed.
channel-edit-header-description = Shown next to the channel name, for a topic or useful links.
channel-edit-purpose-description = Shown in Browse channels and when the channel is empty.
channel-edit-name-label = Name
channel-edit-header-label = Header
channel-edit-purpose-label = Purpose
channel-edit-name-placeholder = Channel name
channel-edit-header-placeholder = What is going on this week
channel-edit-purpose-placeholder = What this channel is for
# The sidebar category people find a channel in once they join it.
channel-default-category-title = Default category
channel-default-category-description = People who join find the channel in this category of their sidebar. It is made for them if they don't have it. Leave it empty for the usual place.
channel-default-category-label = Category
channel-default-category-placeholder = e.g. Projects
channel-default-category-yours = Your categories
# Characters typed and the limit, under the field.
channel-edit-count = { $len } / { $max }
channel-edit-preview = Preview
channel-edit-too-long = At most { $max } characters.
channel-edit-enter-hint = Enter to save
# Turning a group message into a private channel (Mattermost's "Convert to
# Private Channel"); it cannot be undone.
channel-convert-group-title = Convert to private channel
channel-convert-group-description = Everyone here and the whole history move to a new private channel. It can't be turned back into a group message.
channel-convert-group-team = Team
channel-convert-group-one-team = It moves to { $team }, the only team everyone here is in.
channel-convert-group-no-team = No team has everyone here in it, so this conversation can't become a channel.
channel-convert-group-finding-teams = Finding the teams everyone here is in…
channel-convert-group-label = Channel name
channel-convert-group-placeholder = Name the channel
channel-convert-group-save = Convert
channel-convert-group-enter-hint = Enter to convert

channel-notifications-title = Notifications
channel-notifications-description = For #{ $channel } only. The defaults are in Settings.
channel-notifications-mute = Mute channel
channel-notifications-mute-detail = No notifications, and it fades in the sidebar.
channel-notifications-desktop = Notify me about
channel-notifications-mobile = Notify my phone about
channel-notifications-mobile-same = Same on my phone
channel-notifications-mobile-same-detail = Phone notifications here follow your choices above.
# Instead of the two above, while the channel uses the defaults and the
# phone's, { $level }, is not the computer's.
channel-notifications-mobile-default = Use my default on my phone
channel-notifications-mobile-default-detail = Your phone's default: { $level }.
channel-notifications-ignore-everyone = Ignore @channel, @here and @all
channel-notifications-ignore-everyone-detail = Mentions of everyone do not count as mentions here.
channel-notifications-ignore-keywords = Ignore my keywords here
channel-notifications-ignore-keywords-detail = Your keywords still highlight messages here but don't notify you. Your name and @-mentions still do.
channel-notifications-spaced = Notify at most once in a while
channel-notifications-spaced-detail = After a notification from this channel, the next { $minutes } minutes stay quiet on this device. Mentions and VIPs still notify at once.
channel-notifications-through-dnd = Notify me during Do not disturb
channel-notifications-through-dnd-detail = What notifies from this channel still does while Do not disturb is on, on the desktop. A muted channel stays quiet.
channel-notifications-words = Words that notify me here
channel-notifications-words-detail = Separated by commas. They count as a mention in this channel only, on this computer: no mobile push, and not in Recent mentions.
channel-notifications-words-hint = failed, outage
channel-notifications-mentions-only = Mark unread for mentions only
channel-notifications-mentions-only-detail = New messages do not bold the channel unless they mention you.
channel-notifications-auto-follow = Follow all new threads
channel-notifications-auto-follow-detail = New threads here show in Threads.
channel-notifications-reset = Reset to default
# A channel's notification level.
notify-level-default = Use my default
# With what the account notifies about, such as "Mentions and direct messages".
notify-level-default-is = Use my default ({ $level })
notify-level-all = All new messages
notify-level-mentions = Mentions and direct messages
notify-level-none = Nothing
channel-notifications-muted = This channel is muted
channel-notifications-muted-detail = Its other notification settings are off until you unmute it.
channel-notifications-threads = Replies in threads I follow
channel-notifications-threads-detail = Notify me about every reply in threads I follow, not only mentions.
channel-notifications-sound = Sound
channel-notifications-sound-detail = Play a sound with desktop notifications from this channel.
channel-notifications-sound-name = Sound for this channel

## The channel banner (Enterprise Advanced), from the channel menu.
channel-banner-title = Channel banner
channel-banner-description = A line of text across the top of the channel, under its header, for everyone in it.
channel-banner-enable = Show a banner
channel-banner-text-label = Banner text
channel-banner-text-placeholder = Channel banner text
channel-banner-text-required = Add the banner's text, or turn the banner off.
channel-banner-color-label = Banner color
channel-banner-swatch-gray = Gray
channel-banner-swatch-red = Red
channel-banner-swatch-orange = Orange
channel-banner-swatch-yellow = Yellow
channel-banner-swatch-green = Green
channel-banner-swatch-blue = Blue
