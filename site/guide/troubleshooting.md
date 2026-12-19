---
title: Troubleshooting and reporting problems
pageTitle: Troubleshoot Matty for Mattermost
description: Find Matty logs, check for updates and report a crash or connection problem with the details needed to investigate it.
order: 11
---
# Troubleshooting and reporting problems

## Report a problem

Click your name at the bottom of the sidebar and choose **Help › Report a problem with Matty**. On Windows, Linux and the web it is also in the server menu at the top of the sidebar, and on macOS in the menu bar's **Help** menu. Your browser opens a new issue on Matty's public tracker on GitHub, already filled in with:

- your Matty version and system (or browser),
- your server's Mattermost version and edition, but not its address,
- the last lines of Matty's log, with tokens, message text, file names, addresses, emails, @-names and channel, team and people's names removed.

Describe what happened, read what was filled in, delete anything you'd rather not share, and submit. You need a GitHub account. The tracker is public, so describe private things ("a channel with 2,000 members") rather than naming them.

Some servers also have their own **Report a problem** link in the Help menu, set by your admin, for problems with the server itself.

## Version and build

**About Matty** shows your Matty version, its build date and commit, the update channel, your system, and each server you're signed in to with its Mattermost version and edition. **Copy details** copies it all for a bug report. On Windows, Linux and the web it is in the server menu at the top of the sidebar; on macOS, in the menu bar's **Matty** menu; everywhere, in your name's **Help** menu and the command palette.

## When Matty crashes

If Matty quits unexpectedly, it saves a crash report on your computer: the error, where in Matty it happened, and the last log lines, with your messages and names taken out. The next time you open Matty, it asks once whether to report it. **Report…** opens the filled-in issue for you to check and submit; **Not now** leaves it. Matty never sends a crash report by itself.

## Logs

Matty writes a log for each day and keeps the last seven. **Settings › Advanced › Logs › Open folder** shows them, and so does **Open logs folder** in the server menu at the top of the sidebar (on macOS, **Help › Open logs folder** in the menu bar):

- macOS: `~/Library/Logs/Matty`
- Linux: `~/.local/state/matty/logs`
- Windows: `%LOCALAPPDATA%\Matty\logs`

Tokens, message text and file names are removed from logs as they're written, but they can still name your server and channels. Read one before attaching it to a public issue.

## Things to try

- **Notifications don't arrive**: use **Settings › Notifications › Send a test notification**. Check your system lets Matty show notifications, that Do not disturb is off in Matty and your system, and that the channel isn't muted. On Linux and Windows, turn on **Keep running when closed**.
- **Images don't load**: check **Settings › Messages › Load remote images**, then **Settings › Advanced › Storage › Clear cached images and files**.
- **Something looks wrong**: **Settings › Advanced › Reset appearance to defaults**.
- **Still stuck**: **Reset all local settings** puts Matty's settings on this computer back to how they started. Your Mattermost account's settings and your messages are not touched.

## Updates

On macOS, Matty checks for updates every few hours and offers to restart when one is ready; **Settings › General › Updates** picks the stable or beta channel and checks now. On Windows and Linux, install the newer version from the [download page](/matty/#download) or your package manager. The web version is always current.
