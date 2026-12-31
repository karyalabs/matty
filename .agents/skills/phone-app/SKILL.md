---
name: phone-app
description: Work on Matty's Flutter phone app in apps/mobile and its Rust bridge in crates/matty-mobile - set up, regenerate the bridge, run checks and tests. Use for any change under those folders or to a type they bridge.
---

# The phone app

Read `docs/mobile.md` first: it holds the design rules and how the bridge works.
Flutter's version is `FLUTTER_VERSION` in `.github/workflows/mobile.yml`.

```sh
scripts/mobile setup     # once; minutes, more on a cold cache
scripts/mobile bridge    # after a change in crates/matty-mobile/src/api
scripts/mobile check     # generated code, format, sizes, analyzer
scripts/mobile test                              # every test
scripts/mobile test test/reading_test.dart       # one file
cargo test -p matty-mobile                       # the Rust side
```

- **Rust decides, Dart shows.** An `if` about Mattermost data in Dart wants a
  field on a row. A rule the desktop has too goes in `matty-model`.
- Only what Dart may call or see goes in `src/api`: the generator bridges
  everything public there. Map `matty-model` types to types of its own.
- Commit the generated files with the change. Never edit them.
- Sizes, icons and spacing come from the scale in `lib/theme.dart`.
- Formatting all of `lib` rewrites the generated files too. Format the files
  you changed, or run `scripts/mobile bridge` afterwards.
- `Mobile` is not a required check, so auto-merge does not wait for it. Look at
  it yourself before saying a pull request is green.
- A changed plugin or Gradle file needs `scripts/mobile libraries`, which writes
  `android/app/gradle.lockfile` again. It needs the Android SDK.
- When a merge conflicts in generated files, take either side and run
  `scripts/mobile bridge`. Never merge them by hand.
- Say start and end, not left and right, so that a screen can be mirrored
  (`docs/mobile.md`).
- A crate that came or went in `Cargo.lock` needs
  `python3 scripts/mobile-licenses.py`.

To see it without a phone: `dart tool/server.dart` in `apps/mobile` is a small
stand-in server, `scripts/design-doc/phone/take` takes pictures of it on Linux,
and `scripts/android-walk` goes through it on GitHub's Android emulators
(`docs/mobile.md`, "On Android phones"). None of these is a real phone. Face ID,
the share sheet, notifications and the keyboard still need one.
