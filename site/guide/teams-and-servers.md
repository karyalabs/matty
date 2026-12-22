---
title: Teams and servers
pageTitle: Use multiple Mattermost servers in Matty
description: Connect Matty to multiple Mattermost servers, switch between teams, join channels and manage direct and group conversations.
order: 7
---
# Teams and servers

## Teams

Your teams are tabs at the top of the sidebar; with many teams, the rest are under **More**. A dot or a count on a tab means unread messages or mentions there. A team's menu invites people (by email, as guests limited to the channels you pick, or with a copied invite link), lists and manages members, opens **Team settings** (for team admins) or leaves the team. **Join another team** lists the teams you can join, takes an invite link, or starts a new team when your server allows it.

## Several servers

Matty can stay signed in to several Mattermost servers at once, all live. Add one from the account menu (**Add a server…**) or **Settings › Servers**. Switch with the server switcher at the top of the sidebar, [[Ctrl+Tab]], or the quick switcher, which also finds channels on other servers. **Settings › Servers** renames, reorders, signs out of or removes a server.

Signing out removes Matty's copy of that server's messages, files and drafts from your computer.

## Channels

- **Browse channels** ([[Ctrl+Shift+J]]) lists the team's public channels, plus archived and private ones you can see, to view or join.
- **Create channel** ([[Ctrl+Shift+N]]) makes a public or private channel with a name and purpose.
- A channel's menu, from its name at the top, has its info, favorites, muting, notifications, its link, ways to find things in it, adding members and leaving it. **Channel info** is where you change the channel itself: its name, purpose and header with the pencils, its members with **Manage**. Depending on your permissions it can also make the channel private or public, set a **channel banner** (a coloured line of text under the header for everyone), and **archive** it: nobody can post in an archived channel, but its messages stay and it can be unarchived. A group message can be turned into a private channel from there too.
- **Notifications…** in a channel's menu can mute it, change desktop and mobile notifications and the sound just for it, ignore `@channel` there, and follow every new thread in it.
- **Bookmarks** under the header keep links and files for everyone in the channel. Use the **+** at the end of the bar to add one.

## Direct and group messages

**New message** in the sidebar ([[Ctrl+Shift+K]]) starts a conversation. Pick one person, or tick up to seven for a group message. In a group message, **Add members** reopens the picker with everyone already ticked. Your own name in the list opens a conversation with yourself, handy for notes and drafts.

## People and user groups

Click someone's name or picture for their profile card: local time, status, position, and buttons to message or mention them. **User groups**, in the account menu, lists your server's groups so you can mention a whole group at once, and, where you may, creates, edits and archives them.

## Your profile and account

From the account menu:

- **Edit profile**: name, nickname, position, username, email and picture.
- **Security**: password, multi-factor authentication, personal access tokens and the devices signed in to your account, as your server allows.
- **Custom emoji**: add and remove your server's custom emoji.

## Integrations

Team admins find incoming and outgoing webhooks and slash commands in the team menu's **Integrations**. Messages from integrations, with their buttons, menus and forms, work in Matty as they do in Mattermost.
