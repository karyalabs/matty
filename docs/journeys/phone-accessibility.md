# The phone app with a screen reader, large text and every language

What only a real iPhone and a real Android phone can show ([#225](https://github.com/karyalabs/matty/issues/225),
[#170](https://github.com/karyalabs/matty/issues/170)). It takes about 40
minutes a phone.

## What is checked without a person

`apps/mobile/test` runs in CI's `phone` job:

| Test | Covers |
| --- | --- |
| `app_test.dart`, "everything to tap is large enough and has a name" | Names and sizes (44 by 44) on the 22 screens people use most |
| "a screen reader hears what a list shows without words" | Unread, mentions, private, online and the open tab |
| "every screen fits large text on a small phone" | A screen of 320 by 568 with text 3.1 times as large, the most an iPhone has |
| "every screen can be mirrored" | The same screens from the right, with arrows that point the other way |
| `languages_test.dart` | Hebrew and Arabic beside English, words an input method has not finished, what is said when a message comes |

On 1 January 2027 all 180 screens of the phone app were also gone through with a
program that reads the tree a screen reader gets, in both looks:

- Every control has a name and is at least 44 high.
- Every text and icon stands out enough from what is behind it, light and dark
  (4.5 to 1, and 3 to 1 for icons and large text).
- Each screen was turned to landscape (874 by 402, with the camera's edge), and
  opened on a tablet upright, on its side and in a narrow split. Everything fits
  or scrolls, and nothing lies under the camera.

- On an emulator with Android 16, TalkBack went through Home and a channel in the
  order of the screen, and said a new message once. `scripts/android-walk`'s
  `talkback` does it again ([mobile.md](../mobile.md)).

None of this can tell how VoiceOver goes through the app, how a finger on
the glass does with TalkBack, or what a real keyboard sends.

## Set up

- An iPhone, and an Android phone with Google's TalkBack. A build as people get
  it, not a debug one.
- "Try the demo" for reading, and a test server with a second person for new
  messages. Never a real workspace.
- iPhone: Settings, Accessibility, Accessibility Shortcut, VoiceOver, so that
  three presses of the side button turn it on. Android: hold both volume keys.
- Keyboards: Hebrew, Arabic, Japanese (Romaji and Kana), Chinese (Pinyin),
  Korean, and on Android both Gboard and the maker's own.

Copy the tables into the run's issue. Write down the words you hear when they
differ, and record the screen for a step that fails.

## VoiceOver and TalkBack

| Step | Do | Expect | iPhone | Android |
| --- | --- | --- | --- | --- |
| A1 | Open the app and swipe right through Home | Top to bottom: team, Search, Threads, Saved, sections, channels, tabs. An unread channel starts with "Unread", one with mentions says how many | | |
| A2 | Swipe to a section's name and double-tap | It says it is a heading, and whether it is open or closed | | |
| A3 | Open Launch v2 | The cursor goes to the new screen. A message reads as name, time, text, in that order | | |
| A4 | On a message, open the actions (swipe up or down; TalkBack's menu, Actions) | "Message actions" opens the menu. Closing it puts the cursor back on the message | | |
| A5 | Swipe into a message with a link and a name | The message is read whole first. Then each is a stop of its own, called a link, and opens with a double tap | | |
| A6 | Type in the message box, then move away and back | It is called "Message Launch v2" both empty and with text in it | | |
| A7 | Have the other person send a message while the channel is open | Name and text are said once, without asterisks or addresses. On Android nothing is left to swipe to afterwards | | |
| A8 | Hide that person, and have them write again | Only "Message from someone you hid." is said | | |
| A9 | Send a message without a connection | "Not sent" and why can be found, and "Try again" works | | |
| A10 | Open a picture, then close it | Its file name is said, "Close" is there, and the cursor comes back | | |
| A11 | Change a switch and a row of choices (Activity: All, Mentions, Threads) | On or off, and which one is selected, is said after the change | | |
| A12 | Turn Screen Curtain on (three fingers, three taps) and send a message to the other person from Home | It can be done without looking | | |

## Large text, bold text, less motion

| Step | Do | Expect | iPhone | Android |
| --- | --- | --- | --- | --- |
| B1 | Largest text (iPhone: Accessibility, Display & Text Size, Larger Text, all the way; Android: Font size and Display size at most) and go through the four tabs, a channel, a thread and its menu | No words over others or cut in half. Buttons can all be reached | | |
| B2 | Write four lines in the message box with the keyboard open | The box, Send and some of the messages stay on screen | | |
| B3 | Turn on Bold Text | Everything is bolder, and nothing moves out of place | | |
| B4 | Turn on Reduce Motion (Android: Remove animations) and open a channel, a sheet and a picture | Nothing slides or grows | | |
| B5 | Look at Home and a channel outside in the sun, light and dark | Grey text can be read | | |

## Turned on its side

| Step | Do | Expect | iPhone | Android |
| --- | --- | --- | --- | --- |
| E1 | Turn the phone with a channel open, both ways | The same messages stay in sight, and nothing lies under the camera | | |
| E2 | Write in the message box on its side | The box, Send and at least one message stay above the keyboard | | |
| E3 | On a tablet, open a channel and a thread, then turn it | The list and the conversation are beside each other when there is room, and what was open and typed is still there | | |

## Input methods

Do C1 to C4 with each of Japanese, Chinese and Korean.

| Step | Do | Expect | iPhone | Android |
| --- | --- | --- | --- | --- |
| C1 | Write a word and choose it from the row above the keyboard | It appears once, in the place of what was underlined | | |
| C2 | Tap Send while a word is still underlined | The word goes with the message, once, and the box is empty after | | |
| C3 | Write `@` and the start of a name, still underlined, and pick a person | The name takes the place of what was written, and nothing is left over | | |
| C4 | Delete back into a word, and write in the middle of a line | Only what was there is deleted. The cursor stays | | |
| C5 | Dictate a message, and swipe one on the keyboard | Words come once, with spaces | | |
| C6 | Type the sign-in code with an Arabic or Persian keyboard's digits | It is taken as the same code | | |

## From the right

| Step | Do | Expect | iPhone | Android |
| --- | --- | --- | --- | --- |
| D1 | Write `שלום, אני בדרך!` | Text starts at the right of the box, and the `!` is at its left end | | |
| D2 | Send it, and `נתראה ב-12:30 (UTC+3)?`, and an English line | Hebrew on the right, English on the left, digits and brackets in order | | |
| D3 | Hold in the middle of the Hebrew text in the box, and drag the handles | The handles follow the finger. What is copied is what was marked | | |
| D4 | Send `مرحبا @ada، الإصدار 2.4.1 جاهز` | Arabic letters join, and the `@` is before the name. A tap on the name opens the person | | |
| D5 | Look at that conversation in Messages and Activity | One line, in order, with the dots at its end | | |

Matty has only English so far, so its own screens stay as they are when the
phone is set to Hebrew or Arabic. The mirrored ones are checked by the test above
until there is a language that needs them.
