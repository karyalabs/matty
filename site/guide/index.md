---
title: Getting started
pageTitle: Get started with Matty, a native Mattermost client
description: Install Matty, sign in to your Mattermost server, and find your channels, messages and threads on desktop or the web.
order: 1
---
# Getting started with Matty

Matty is a fast, native app for Mattermost. It works with the Mattermost server your team already uses: your channels, messages and settings are the same ones you see in Mattermost's own apps. This guide walks through everything Matty does, one page per area.

Shortcuts in this guide are written for Linux and Windows. On a Mac, press Cmd where it says Ctrl, and Option where it says Alt, unless the page says otherwise. Every shortcut is listed in the app too: press [[Ctrl+/]], or open **Settings › Keyboard**.

## Install

- **macOS**: download the `.dmg` from the [download page](/matty/#download), open it and drag Matty to Applications. It updates itself.
- **Windows**: run `winget install KaryaLabs.Matty` in a terminal, or download and run the `.msi` installer. The installer isn't signed yet, so if Windows SmartScreen stops it, choose **More info › Run anyway**. Once installed, Matty updates itself.
- **Linux**: install the `.deb` or `.rpm`, run the AppImage, or use the package for your distribution (AUR `matty-bin`, or `nix run github:karyalabs/matty`). Update through your package manager, or download the newer file.
- **Web**: open [karyalabs.dev/matty/app](/matty/app/) in a recent browser. Nothing to install, though your server's admin has to allow Matty's web address once. See [Matty on the web](/matty/guide/web/) for what differs.

## Sign in

1. Type your server's address, the one you use for Mattermost in a browser (for example `chat.example.com`), and press Enter.
2. Sign in the way your server offers: email or username and password, AD/LDAP, or a single sign-on button (GitLab, Google, Office 365, OpenID Connect or SAML, whichever your admin turned on). You can also sign in with a personal access token. Single sign-on opens your browser and hands you back to Matty when you're done.
3. If your server asks for a multi-factor code, type it from your authenticator app.

Matty keeps you signed in. Your sign-in token stays on your computer, in the system keychain on macOS and the system's credential store elsewhere. Matty sends nothing to anyone but your Mattermost server, and GitHub when it checks for updates.

You can sign in to more than one server: see [Teams and servers](/matty/guide/teams-and-servers/).

## A first look

- **The sidebar** on the left lists your channels and direct messages, grouped into categories. Above them are **Search or jump…**, Threads and, while you have unsent messages, Drafts. At the top are your team tabs and, with more than one server, the server switcher.
- **The channel** in the middle shows the conversation. Write at the bottom and press Enter to send.
- **The right pane** opens beside the channel for threads, search, mentions, saved and pinned messages, files and channel info. [[Ctrl+.]] opens and closes it.
- **Your account** is at the bottom of the sidebar: set your status, a custom status, do not disturb, edit your profile, open Settings, and find Help.

## Five things to try first

1. Press [[Ctrl+K]] and type part of a channel or person's name to jump there. This is the fastest way around Matty.
2. Hover a message and click the reply arrow to answer in a thread. Threads in the sidebar lists every thread you follow.
3. Press [[Ctrl+Shift+F]] to search, with filters like `from:ada` or `in:town-square`.
4. Open **Settings › Appearance** and pick a theme, or build your own.
5. Press [[Ctrl+/]] to see every shortcut.

## Find your way around this guide

- [Channels and messages](/matty/guide/messages/): writing, formatting, emoji and GIFs, files, editing, reactions, drafts and scheduled messages.
- [Threads](/matty/guide/threads/): replying, following and the Threads view.
- [Moving around](/matty/guide/navigation/): the sidebar, categories, the quick switcher, history, split view and windows.
- [Search, mentions and saved messages](/matty/guide/search/).
- [Notifications and status](/matty/guide/notifications/).
- [Teams and servers](/matty/guide/teams-and-servers/): teams, several servers, browsing and creating channels, direct and group messages.
- [Making Matty yours](/matty/guide/appearance/): themes, text, fonts and layout.
- [Keyboard shortcuts](/matty/guide/keyboard/).
- [Matty on the web](/matty/guide/web/) and [offline](/matty/guide/web/#offline).
- [Troubleshooting and reporting problems](/matty/guide/troubleshooting/).
