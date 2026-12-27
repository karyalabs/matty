Matty is a fast, native client for Mattermost. People keep it open all day beside their work, so it is built to be quiet: calm surfaces, one accent, and text that carries the order of things. Boring is a compliment here. Someone who has used any chat app should need no learning.

The desktop app and the phone app are two designs of one product. They share the words, the icons and the rules on this page. They do not share layouts: the desktop is dense and driven by the keyboard, the phone is plain, large and driven by the thumb.

**Where to look**

- **Colors, Typography, Spacing**: the values. Names that start with `phone-` or `phone` are the phone app's; the rest are the desktop's.
- **Components**: the parts, with when to use each.
- **Desktop screens** and **Phone screens**: every screen there is, in sections. Look here before drawing a new one.
- **[Matty screens, editable](https://claude.ai/artifact/RNwt6WycZMrAJQoWE3ohtG)**: the same screens as designs you can change, on a canvas with a page for each section. Start a new design from one of them.
- **Desktop rules in full** and **Phone rules in full**: the written rules for each surface.

## Content fundamentals

- **Plain words, sentence case.** "Mark all as read", "New messages", "Browse channels". Never Title Case.
- **Talk to the person as you, and to Matty as Matty.** "You're offline. Matty shows what it has and sends when you're back."
- **A button says what it does.** "Delete", "Create", "Send". Never "OK" or "Submit".
- **An error is one sentence that says what is wrong and what to do.** "That code is not right. Enter the current code from your authenticator app."
- **Say what will happen before it does.** "It is removed for everyone in #general. This cannot be undone."
- **An ellipsis means more to come.** "Forward…" opens a list first; "Copy link" acts at once.
- **No exclamation marks, no jokes, no emoji in the interface.** Emoji belong to the people writing.
- Use one word for one thing: channel, message, thread, direct message, team, server. Not room, post, chat or workspace.

## Visual foundations

**Color.** Near-white or near-black surfaces that step in lightness as they come forward: `sidebar`, `background`, `popover`. The default theme's accent is ink, so almost nothing is saturated: `primary` fills the one button a view is for and the mention counts. A link is `link`, never `primary`. A selected row is a neutral grey, never the accent. Amber, `mention-highlight`, means a mention of you and nothing else.

**On the phone** there is one blue, `phone-primary`, for whatever can be tapped, on `phone-surface`. Red, `phone-error`, is only for mentions, the "New messages" line and destructive actions.

**Type.** IBM Plex Sans on the desktop, IBM Plex Mono for code, and the phone's own font on the phone. A message is `body` at 15px and everything around it is smaller or quieter. SemiBold is the only bold step and says unread, a name or a title.

**Layout.** A 4px grid. On the desktop: a sidebar of 200 to 400px, a conversation of at least 384px, and a right pane of 320 to 640px, all with 46px headers and no title bar. On the phone: one screen at a time, 16px sides, and a tab bar that a channel covers.

**Shape and depth.** Hairlines (`border`) separate; shadows are only for things in front of the page, such as menus and dialogs. Corners come from the radius scale: `radius-lg` for buttons and fields, `radius-md` for rows, `radius-xl` for dialogs.

**Motion.** 120 to 180ms, only to confirm something the person did. Nothing moves on its own, and reduced motion turns it all off.

**Light and dark are both designed.** Dark is not light turned over: the page is a dark grey, not black, and surfaces get lighter as they come forward. Check every design in both.

## Iconography

Lucide everywhere, drawn in the color of the text beside it: 16px in desktop headers, 14px in menus, 12px for chevrons, 20px in empty states, and 20 or 24 on the phone. An icon-only button always has a tooltip on the desktop and a spoken name on both. An icon is filled only to show that something is on.

The logo is two overlapping doors in blue and pink. Those colors belong to the logo; do not use them in the interface.

## Accessibility

- Body text is 7:1 or better, quiet text 4.5:1, and anything that is not text but has a meaning 3:1.
- Nothing is said by color alone. Presence has a shape, unread has a weight, an error has an icon.
- On the desktop every action can be reached with the keyboard, and focus is always visible in `ring`.
- On the phone a target is 44 points or more and every screen fits text at twice the size.
