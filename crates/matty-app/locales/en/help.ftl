## Messaging help (messaging_help.rs), as the official client's help pages.
## Each page is Markdown. Placeables such as { $bold } are the shortcut keys.

help-title = Messaging help
help-label = Messaging help
help-description = How to write, format and attach in Matty.
help-pages = Help pages
help-page-messaging = Messaging
help-page-formatting = Formatting
help-page-mentions = Mentions
help-page-files = Files
help-page-commands = Commands
help-page-matty = Only in Matty
help-close = Close

help-messaging =
    ## Sending messages

    Type in the box at the bottom of a channel and press Enter to send. Shift+Enter starts a new line. Settings › Messages can make Enter start a new line and { $send } send instead.

    ## Replying in threads

    Hover a message and press the reply arrow, or select it and press R, to answer in its thread. Replies stay out of the channel when collapsed threads are on, and Threads lists the ones you follow.

    ## Editing and taking back

    Press { $edit } in an empty box to edit your last message, or pick Edit from a message's menu. Delete removes a message for everyone.

    ## Drafts and scheduling

    What you type is kept as a draft when you leave the channel; Drafts lists them all. The clock beside Send schedules a message for later.

help-formatting =
    Matty uses Markdown, as Mattermost does. Turn on the formatting row with { $bar } for buttons that write it for you.

    | You type | You get |
    | --- | --- |
    | `**bold**` ({ $bold }) | **bold** |
    | `_italic_` ({ $italic }) | _italic_ |
    | `~~strikethrough~~` | ~~strikethrough~~ |
    | `` `code` `` | `code` |
    | `[a link](https://example.com)` | [a link](https://example.com) |
    | `> a quote` | a quote, set apart |
    | `- item` | a bulleted list |
    | `1. item` | a numbered list |
    | `### Heading` | a heading, from `#` to `######` |
    | `:smile:` | 😄 |

    ## Code blocks

    Put three backticks on the lines before and after the code. Name a language after the first ones, such as ```` ```rust ````, to color it.

    ## Tables

    Separate columns with `|` and put `| --- |` under the header row.

    ## Preview

    { $preview } shows the message as it will look before you send it.

help-mentions =
    ## Mentioning people

    Type `@` and the start of a name, then pick the person from the list. They get a notification, and the mention is highlighted for them.

    ## Mentioning everyone

    `@channel` and `@all` notify everyone in the channel, `@here` only those online. Large channels may ask before sending one.

    ## Groups

    On servers with user groups, `@` followed by a group's name notifies everyone in it.

    ## Your own mentions

    Recent mentions, the `@` button at the top right, lists the messages that mention you. Settings › Notifications adds your own words that count as mentions.

help-files =
    ## Attaching files

    Drag files onto the channel, paste a picture, or press { $upload } and pick them. A message can carry up to ten files.

    ## Pictures

    Pictures show in the message; click one to open it full size. Right-click a picture to copy it.

    ## Downloading

    Click a file to download it. Text, code and Markdown files open in a preview, and Downloads at the top right lists everything you saved.

help-commands =
    ## Slash commands

    Type `/` at the start of a message to see the commands this server offers, with what each does. Some come with Mattermost, others from integrations.

    | Command | What it does |
    | --- | --- |
    | `/away` | Sets your status to away |
    | `/dnd` | Turns on Do Not Disturb |
    | `/online` | Sets your status to online |
    | `/code` | Sends the text as a code block |
    | `/collapse` | Collapses link previews |
    | `/echo` | Sends text back as you |
    | `/msg @name` | Sends a direct message |
    | `/join ~channel` | Joins a channel |
    | `/leave` | Leaves this channel |
    | `/mute` | Mutes this channel |

help-matty =
    Things Matty does that Mattermost's own apps don't, and where to find them. Most are kept on this computer. { $palette } opens the command palette.

    ## Your messages

    - **Undo**: just after you send, Undo in the notice takes the message back to the box.
    - **Remind me if no reply**: in a message's menu. Matty tells you if nobody has answered by the time you pick.
    - **Remind me in a while…**: in the command palette, for a reminder that isn't about a message.
    - **Insert a date**: the calendar at the end of the formatting row writes a day with its weekday.
    - **Mention lists**: Settings › Messages. Your own lists, such as on-call, that @mention everyone on them.
    - **Tint my messages**: Settings › Messages, to find your side of a long conversation.

    ## Channels

    - **Rename for me**, **Color tag** and **Hide from sidebar**: in a sidebar row's menu. Only you see them.
    - **My links**, **Threads here** and **My messages here**: in the channel name menu.
    - **Ask before I send here** and **Hide bot and integration posts**: in the channel name menu.
    - **New channel like this…**: in the channel name menu, with its header, purpose and category.
    - **When each channel was last active**: Settings › Appearance › Sidebar.

    ## Threads

    - **Snooze** and **Pin to top**: in a thread's menu in Threads.
    - **Mine** and **Mentions**: beside the filter in Threads.

    ## Notifications

    - **Recent notifications**: in the command palette, with Mark read and Clear.
    - **Unanswered mentions**: Settings › Notifications. A reminder about mentions you haven't answered.
    - **Pause notifications**: for one server, in its menu in Settings › Servers.

    ## Servers and screens

    - **Theme on this server**: in a server's menu in Settings › Servers, so you can tell servers apart.
    - **Screen sharing mode**: in the command palette. Hides notification text, your private notes and the names you gave while you share.
