---
title: Matty on the web and offline
pageTitle: Use Matty on the web and read Mattermost offline
description: Learn how to use Matty in a browser, what the desktop app keeps offline and what happens when your connection returns.
order: 10
---
# Matty on the web and offline

## Matty on the web

[karyalabs.dev/matty/app](/matty/app/) runs Matty in a browser tab, with nothing to install. Your server's admin has to allow Matty's web address once (the [setup notes](https://github.com/karyalabs/matty/blob/master/docs/web.md) say how); until then, the sign-in card says it can't reach the server from this page. It is the same app as the desktop one, with a few differences:

- It is always the latest release. Reload the page to pick up a new one.
- Your browser must allow Matty's notifications: allow them when asked, or from **Settings › Notifications**.
- Keys the browser keeps for itself ([[Ctrl+W]], [[Ctrl+Shift+N]], [[Ctrl+1]] to [[Ctrl+9]], [[Ctrl+Tab]]) stay the browser's. Use the menus or the quick switcher instead.
- There are no log files, no spell check, no tray icon and no "open at login". To report a problem, use **Help › Report a problem with Matty** in the account menu.
- Only your settings and sign-in are kept in the browser's storage for this site; messages load fresh on each visit. Clearing the site's data signs you out.

Admins can also host Matty's web app themselves, next to their Mattermost server, with Docker or as plain files. People then open it at the server's own address, with nothing to allow first. See [Host Matty yourself](https://github.com/karyalabs/matty/blob/master/docs/self-hosting.md).

To try Matty without an account, the [demo](https://demo.karyalabs.dev/matty/) opens a sample workspace full of made-up teams, channels and people.

## Offline

The desktop app keeps a copy of your recent messages on your computer, so it opens instantly and you can read while offline. On the web, Matty keeps what it has loaded until you close the tab. When the connection drops, a notice says so and Matty reconnects on its own.

While offline you can still:

- read channels and threads Matty has already loaded,
- write messages: they show "Will send when back online" and go out when you reconnect,
- attach files, which upload when you're back.

Search, loading older messages, and changes such as reactions, edits and pins need the server, and Matty tells you when one couldn't be made.

To open your last account's copy without connecting at all, start Matty with `matty --offline`.

**Settings › Advanced › Storage** sets how much space the copy of images and files may take, and clears it.
