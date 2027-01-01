## The main window: the connection banner, notices, split view and logs.

# Buttons of a notice in the corner.
notice-dismiss = Dismiss

banner-reconnecting = Connection lost. Reconnecting…
banner-reconnecting-again = Connection lost. Reconnecting (attempt { $attempt })…
banner-offline = You're offline. Matty shows what it has and sends when you're back.
banner-demo-browser = This is a demo workspace with sample data. Nothing you do here leaves your browser.
banner-demo-device = This is a demo workspace with sample data. Nothing you do here leaves this device.
banner-connect = Connect your server
banner-retry = Retry now
# The button on the server's own announcement.
banner-announcement-close = Close announcement

# What a screen reader calls the two when they slide over a narrow window.
window-sidebar = Sidebar
window-right-pane = Right pane

window-resize-sidebar = Resize sidebar
window-resize-right-pane = Resize right pane
window-resize-split = Resize split view

# What a screen reader calls each half of a split view: "Left pane, general, focused".
split-left = Left pane
split-right = Right pane
split-pane = { $side }, { $name }
split-pane-focused = { $side }, { $name }, focused
split-side-focused = { $side }, focused

link-copy-offline = Couldn't copy the link. Try again once you're connected.
link-open-offline = Couldn't open the message. Try again once you're connected.
link-signed-out-server = That link is on a saved server you are signed out of. Sign in to it, then open the link again.
reminder-offline = Couldn't set the reminder. Try again once you're connected.

# A toast after adding a person to a channel from their profile.
person-added = Added { $person } to #{ $channel }
person-added-unnamed = Added { $person } to the channel

sso-timed-out = Sign-in timed out: the browser did not finish within three minutes.

# Settings, how much the log says.
log-level-error = Errors only
log-level-warn = Warnings
log-level-info = Normal
log-level-debug = Detailed
log-level-trace = Everything

# The author of a post when the server hasn't said who, and of the server's own lines.
author-unknown = Someone
author-system = System

# Linux: shown by the desktop and in the terminal when Matty's window can't open.
window-not-opened = Matty couldn't open its window
window-not-opened-detail = This usually means that the computer has no working Vulkan graphics driver. On Ubuntu, Debian and Fedora, install the package mesa-vulkan-drivers, then start Matty again.
