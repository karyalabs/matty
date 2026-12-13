# Matty's UI strings

Matty looks up its UI text by id with `t!` (#225). The strings live in
[Fluent](https://projectfluent.org) files, one per area of the app, under
`locales/<tag>/`: for example `locales/en/login.ftl` for the sign-in card.
English (`en`) is the source. The build joins a language's files into one
resource, so a new area only adds a file, and an id must be unique across
all of them.

## Persian (فارسی)

Persian (`fa-IR`) is a [planned locale](../../../docs/PLAN.md) for
[#225](https://github.com/karyalabs/matty/issues/225). Matty currently
selects English for `fa-IR`. The build collects Fluent files, but adding a
directory alone does not enable a language.

For a translation PR, mirror the English filenames under `locales/fa-IR/`.
Keep the message IDs and variable names such as `{ $server }` unchanged.
Translate complete sentences so the variables can move into natural Persian
word order. Leave unfinished IDs out. The locale loader will need to fall
back to English per missing ID and resolve both `fa` and `fa-IR`.

Use the [Persian test messages](../../../docs/journeys/persian-rtl.md)
to review text rendering even before the interface is translated.
