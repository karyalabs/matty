# Persian and right-to-left layout

[Localization and RTL layout #225](https://github.com/karyalabs/matty/issues/225)
tracks implementation. These checks come from
[the Persian community request](https://github.com/karyalabs/matty/issues/225#issuecomment-7665737317).

## Message checks you can run today

Use a test conversation. Copy each sample into the composer, check the
preview, then send it and open the message in a thread. Repeat with a
narrow window so the lines wrap. Check the same messages in search results.

```text
سلام @sara، نسخه‌ی Matty 2.4.1 (build 42) آماده است؟
Build 42 (نسخه‌ی آزمایشی) passed ۳ of ۵ checks.
جلسه ساعت ۱۴:۳۰ (UTC+03:30) شروع می‌شود.
نشانی https://example.com/docs?q=matty&v=2 را باز کنید.
فایل /home/sara/app/config.toml را در C:\work\app\config.toml کپی کنید.
برای بررسی، `git diff -- src/main.rs` را اجرا کنید.
```

- The first paragraph starts on the right and the second on the left.
  Persian letters join correctly. The half-space in «می‌شود» survives
  editing, search and copying.
- Check both sets of digits, the version, time, parentheses, question mark
  and mention. Punctuation stays with the phrase it belongs to.
- The URL, paths and inline command read left to right. Copy each into a
  plain-text editor and compare it to the sample. The URL target includes
  both query parameters. No extra direction marks enter the copied text.
- Paste the following Markdown. The code block stays left-aligned and
  preserves indentation. Copy code returns the original source.

````markdown
نمونه‌ی کد را بررسی کنید.

```rust
if count > 0 {
    println!("سلام");
}
```
````

## The layout, without a translation

`MATTY_LOCALE=ar-XB` starts Matty from right to left with marked English, and
`MATTY_PREVIEW=1` beside it needs no server. Mirrored so far: gpuicn's
components (messages, menus, sidebar rows, dialogs), the sidebar, the channel's
header, the message box, Settings and the window's own buttons. The panes
themselves change sides with the next gpuicn release, whose `Resizable`
starts at the right.

Not mirrored yet: search, saved, threads and drafts rows, channel info and the
directory, attachments, and rows inside some Settings pages. They read from left
to right around text that is aligned to the right.

## Once a Persian interface build is available

1. With no local override, open a Mattermost account whose locale is
   `fa-IR`. Check that the interface uses فارسی. Try `fa` too. Switch to
   English, restart, and switch back to the account preference.
2. Check sign-in, the sidebar and its collapsed state, split panes, threads,
   search, dialogs, settings and pop-outs. The sidebar starts on the right,
   details open on the left, and navigation arrows and resize handles
   follow their panes. Native window controls stay in their platform positions.
3. Check the composer, formatting toolbar, menus and keyboard focus order
   at desktop and phone widths. Type, select, delete and undo across the
   Persian/English boundary. Repeat the message checks in both UI languages.
4. Check dates, times, unread counts and plurals with zero, one and several
   items. Verify that a missing translation shows English without changing
   the surrounding layout direction.

Share findings on #225 with the build, platform, UI language, window size,
sample and expected result. Include screenshots with private data removed.
For copying or editing bugs, include the actual pasted text too.
