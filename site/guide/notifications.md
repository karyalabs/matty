---
title: Notifications and status
pageTitle: Mattermost notifications and status in Matty
description: Choose which Mattermost messages trigger desktop alerts, set a custom status and let your team know when you are away.
order: 6
---
# Notifications and status

## Desktop notifications

Matty shows your system's notifications for direct messages, mentions and, if you choose, every message. Click one to go to the message. Set what notifies you in **Settings › Notifications**:

- **Notify me about**: all messages, mentions and direct messages, or nothing. Optionally, replies in threads you follow.
- **Reply notifications**: threads you start or reply to, only threads you start, or only mentions.
- **Sound**, a dot on the app icon for unread messages, and, on macOS and Windows, bouncing the Dock icon or flashing the taskbar while Matty is in the background.
- **Mentions**: your first name and other **keywords** count as mentions, and **Highlights** colours chosen words without notifying you. Channel-wide mentions (`@channel`, `@here`, `@all`) can be ignored per channel.
- **Mobile push** and **email** notifications for Mattermost's other apps, with how often emails arrive.
- **Send a test notification** checks that notifications reach you.

These settings are your Mattermost account's, so they apply in Mattermost's other apps too. Each channel's own notification preferences, in its menu, override them for that channel: mute it, change desktop and mobile notifications, or ignore `@channel` there.

On the web, allow notifications when your browser asks, or from **Settings › Notifications**.

On macOS, closing the window keeps Matty running so notifications keep arriving. On Linux and Windows, turn on **Settings › General › Keep running when closed**.

## Status

Click your name at the bottom of the sidebar to set **Online**, **Away**, **Do not disturb** or **Offline**. Matty sets you Away when you've been idle, and back to Online when you return, as Mattermost does.

To tell you're idle, Matty reads how long it has been since the last keyboard or mouse input anywhere on the computer: only a number of seconds, never what was typed or where. It uses that only to set Away or Online on your server, the same signal the official desktop app uses. On X11, Matty asks the X server. On GNOME Wayland, the Flatpak needs permission to talk to `org.gnome.Mutter.IdleMonitor`. On KDE Plasma, Sway, Hyprland and other desktops that support it, Matty uses the compositor's idle notifications (`ext-idle-notify-v1`), which only say when you've had no input for a minute and when you're back. Those come over the display connection, so the Flatpak needs no extra permission for them. Where none of these is available, Matty only sees input in its own window, so your server's own timeout sets you Away even while you're busy in other apps.

**Do not disturb** silences desktop and mobile notifications for 30 minutes, an hour, two hours, until tomorrow, a time you choose, or until you turn it off. Your status goes back afterwards.

## Custom status

**Set a status** adds an emoji and a few words beside your name, such as "In a meeting" or "Working from home", cleared after a time you choose.

## Out of office

**Settings › Notifications › Automatic replies** answers direct messages with your message while you're away. Turn it off from the account menu when you're back.
