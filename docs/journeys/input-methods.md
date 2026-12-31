# Typing through an input method (#170)

Japanese, Chinese and Korean are typed through the system's input method: the
word shows underlined while it is typed, and a key (often Enter or Space)
chooses it. Dead keys work the same way, with an accent waiting for its letter.
The rule Matty keeps: **while text is underlined, keys belong to the input
method**. Enter must not send, Escape must not close, arrows must not move a
list.

## What is checked without a person

| Check | Covers | Runs |
| --- | --- | --- |
| `tests/suite/input_methods.rs` | What Matty does with underlined and chosen text in the composer, a thread, the switcher and search | CI, every pull request |
| `node scripts/web-ime.mjs crates/matty-web/dist` | Key events as Chrome sends them during a composition, in the web app | By hand, about half a minute after `scripts/web build` |

Neither covers which keys the operating system keeps to itself, where the
candidate window opens, or what a real input method does next. That is what
the steps below are for.

## Set up

Use a test server or the demo, never a real conversation. Turn on the inputs:

- **macOS:** System Settings, Keyboard, Text Input, Edit, then add
  *Japanese: Romaji*, *Chinese, Simplified: Pinyin*, *Korean: 2-Set* and
  *ABC Extended*. Control+Space switches between them.
- **Windows 11:** Settings, Time & language, Language & region, then add
  Japanese, Chinese (Simplified) and Korean. Win+Space switches. Alt+`
  turns Japanese kana on, and right Alt turns Hangul on.
- **Linux:** IBus (GNOME's own, with *Japanese (Mozc)*, *Chinese (Intelligent
  Pinyin)* and *Korean (Hangul)*) and, separately, Fcitx 5 (KDE's usual one).
  Run each on Wayland and on X11.
- **Web:** Chrome and Safari on macOS, and Chrome or Edge on Windows, with the
  same input methods. Firefox once on any system.

## Steps

Do 1 to 8 for Japanese, Chinese and Korean, then 9 once.

| # | Do | Expect |
| --- | --- | --- |
| 1 | In the channel's composer type `kanji` (Japanese), `nihao` (Pinyin) or `dkssud` (2-Set). Don't choose yet. | かんじ, `ni hao` or 안녕 stands underlined once, with no Latin letter before it. The candidates open beside the text, not in a corner of the screen. |
| 2 | Press Down or Space through the candidates, then Enter. | The word is in the box. **Nothing is sent**, and there is no empty line. |
| 3 | Press Enter again. | The message is sent, once, as written. |
| 4 | Type again, then press Escape. | The input method drops the word or the candidates. The thread, dialog or search you are in stays open. |
| 5 | Type half a word, then click another channel. Come back. | The half word is in the first channel's draft, and the other channel's box is empty. |
| 6 | Repeat 1 to 3 in a thread's reply box and while editing a message (Up, then type). | The same. Enter that chooses does not save the edit. |
| 7 | Press Cmd/Ctrl+K and type a person's or channel's name through the input method. Choose with Enter, then Enter again. | The first Enter chooses the word and the list then shows matches. The second opens the first match. |
| 8 | Do the same in Search (Cmd/Ctrl+Shift+F). | The first Enter doesn't search. The second does. |
| 9 | Korean: type `@`, then the start of a Korean name, and **click** the name in the list while its last syllable is underlined. Also select a word, type a syllable after it and press Cmd/Ctrl+B. | One `@name`, not `@@name`. The syllable stays. |

Then with dead keys:

| # | Do | Expect |
| --- | --- | --- |
| 10 | macOS, *ABC Extended*: Option+E, then `e`. Windows or Linux with a *US International* layout: `'`, then `e`. | é, once. |
| 11 | Dead key, then Space. | The accent alone. |
| 12 | macOS, any Latin layout: hold `e` and pick è with 2. | è in place of the e, and no "2". |
| 13 | Linux, Compose key: Compose, `o`, `c`. | © |

## Record

Copy this into #170 for each system. A failed step needs the input method's
name and version, whether anything was sent, and a screen recording with made-up
text.

```text
Matty version:            System and version:
Input method and version: Wayland / X11 / browser and version:
Steps passed:             Steps failed (what happened):
```

## Results so far

| Date | Where | Result |
| --- | --- | --- |
| 2026-12-30 | Linux, X11 and Wayland, Fcitx 5 Pinyin, in a container | Steps 1 to 3 pass after #2693. Mozc could not run there. |
| 2026-12-31 | Web app, Chromium, composition events sent by `scripts/web-ime.mjs` | Before: the first key was typed as well (`kか`), and Enter while choosing sent the message. After: all seven checks pass. |
| | macOS, Windows, IBus, Safari, Firefox | **Not tried on a real keyboard yet.** |
