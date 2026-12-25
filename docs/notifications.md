# Notifications on the phone

An app that is not on screen hears of new messages only through Apple. The
server's own setting for that names one push service for everybody, usually
Mattermost's, which delivers to Mattermost's app and no other. Matty leaves
that setting alone and uses a small plugin on the server instead:

1. The server decides that a message is worth a notification, by the user's
   settings, as for the official app.
2. It tells its plugins (the `NotificationWillBePushed` hook, Mattermost 9.0
   and newer) before it looks for the user's official apps.
3. Matty's plugin sends the notification to Apple for each iPhone the user has
   Matty on. The official app's own goes out as before.

A server that has push notifications turned off sends none here either. Without
the plugin the app never asks for permission, and works as before.

The plugin is not written yet. This page is what it has to do.

## What the app tells the plugin

Both are under `/plugins/dev.karyalabs.matty/api/v1/` with the session's token,
like any request to the server.

| Request | Answer |
| --- | --- |
| `GET status` | `{"ready": true}` once the plugin can reach Apple |
| `PUT device` with `{"token", "sandbox", "account"}` | Any JSON object |

- `token` is what Apple calls the app on this phone, in hexadecimal, and
  `sandbox` whether that is Apple's test service, as in development builds.
- `account` is the app's own name for the account. It comes back with each
  notification, because one phone can have accounts on several servers.
- The plugin keeps the device with the session that sent it, one for each
  session, and sends nothing once that session has ended, on the phone or
  anywhere else. It asks the server about the session each time.

The app sends its device each time it starts and after signing in.

## What a notification holds

```json
{
  "aps": {
    "alert": { "title": "Hiring", "body": "@cyd: Shall we call them?" },
    "sound": "default",
    "badge": 3,
    "thread-id": "<root or channel id>"
  },
  "matty": { "account": "…", "channel": "<id>", "root": "<id>", "post": "<id>" }
}
```

- The title and the text are the server's, so its setting for how much a
  notification says (System Console, Push Notification Contents) counts here.
- `root` is empty unless the message is a reply and the user has threads
  collapsed. It and `channel` name the conversation the message shows in.
- When the user reads a conversation on another device, the notification has
  `"content-available": 1` and no alert, and `matty` has `"read": true`. The
  app takes that conversation's notifications off the phone. iOS delivers
  these when it sees fit.
- `badge` is what the server counts. The app counts again when it opens, with
  every server on the phone.

## On the phone

`apps/mobile/lib/notifications.dart` follows the accounts, and
`ios/Runner/AppDelegate.swift` talks to iOS for it.

- The user is asked for permission the first time a server with the plugin is
  open, not before.
- The conversation on screen makes no sound and shows no banner; the others do.
- Tapping one opens the message in its channel or thread, on its server.
- Signing out ends the session, and with it the notifications, and takes those
  already here off the phone. When the server cannot be reached, the app takes
  none for any account until it has told it, so nobody reads on in the account
  of someone who left. It keeps trying, but after a week the other accounts get
  theirs again. A server that is out of the phone's reach for longer than that
  and can still reach Apple could then show some for the account that left.
- iPhone only. Android needs Google's service and its own part in the app.
