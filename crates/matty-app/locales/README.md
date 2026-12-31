# Matty's UI strings

Matty looks up its UI text by id with `t!` (#225). The strings live in
[Fluent](https://projectfluent.org) files, one per area of the app, under
`locales/<tag>/`: for example `locales/en/login.ftl` for the sign-in card.
English (`en`) is the source. The build joins a language's files into one
resource, so a new area only adds a file, and an id must be unique across
all of them.

## Add a language

1. Make `locales/<tag>/`, such as `locales/fa-IR/`, and copy the English
   files you translate. That alone turns the language on: the build finds the
   folder, and Matty shows it to anyone whose system asks for that language.
   `fa` and `fa-AF` get `fa-IR` too when nothing closer is there.
2. Translate whole sentences. Keep the ids and the values, such as
   `{ $server }`, and move a value to where your language wants it.
3. Leave out what you haven't done. English stands in for each missing id.
4. `MATTY_LOCALE=<tag>` starts Matty in it on any system.

Two files are easy to miss. `dates.ftl` has the months, the weekdays and the
order of a date. `components.ftl` has the words gpuicn's components draw, such
as "Close" and "Search emoji".

## Pseudo-locales

- `MATTY_LOCALE=en-XA` accents every letter and brackets each string, a third
  longer, so clipped and untranslated text both show. CI opens the main window
  and Settings in it and fails on a label that English has as well
  (`tests/suite/localization.rs`).
- `MATTY_LOCALE=ar-XB` is the same from right to left.

## What no file here translates yet

- The lines the system writes in a channel ("Ada joined the channel"). They
  are worded in `crates/matty-model`, which the phone app shares, and
  `channel.rs` matches those words to pick an icon.
- Text from the server: error messages, plugin dialogs and role names.
- The digits. Numbers, dates and times use 0 to 9.
- The language can't be chosen in Settings, and Matty doesn't follow the
  account's own language yet.

## Persian (فارسی)

Persian (`fa-IR`) is a [planned locale](../../../docs/PLAN.md) for
[#225](https://github.com/karyalabs/matty/issues/225). It has no translation
yet, so Matty shows English.

Use the [Persian test messages](../../../docs/journeys/persian-rtl.md)
to review text rendering even before the interface is translated.
