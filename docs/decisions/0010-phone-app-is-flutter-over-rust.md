# 0010: The phone app is Flutter, and Dart decides nothing

**Decision.** `apps/mobile` is Flutter. It draws rows that Rust made
(`crates/matty-mobile`) over the same sync engine, store and API client as the
desktop. A rule both apps need is in `matty-model`. The phone app does not use
gpuicn.

**Why it looks wrong.** GPUI runs on iOS, and one interface for all would save a
second set of widgets. If Flutter it is, then an `if` in Dart is shorter than a
field on a row, a bridge and generated code.

**Why it is so.**

- A phone app has to behave as phones do: scrolling, the keyboard, text
  selection, sheets, accessibility. Flutter has all of it on both systems.
- When the two apps each had a copy of a rule, the copies drifted: who may do
  what, what is unread, what a link opens. In `matty-model` a rule has one copy
  and one test.
- Rows computed in Rust keep Dart's work per frame small.

**What keeps it so.** `scripts/check-no-gpui.sh` for `matty-model` and
`matty-mobile`. `scripts/mobile check` for generated code that is out of date.
That Dart decides nothing is up to review.

Some things stay in Dart on purpose: they are about the phone and not about
Mattermost data. [mobile.md](../mobile.md) has the rules of the bridge.

The older GPUI phone layout (`scripts/ios-sim`, `packaging/ios`) goes away once
this app replaces it (#2230).
