# 0011: Code coloring gives up after a time limit

**Decision.** The syntax highlighter stops after a quarter of a second plus 10 µs
a byte, and the lines after that stay plain. A single regular expression stops
after 20 million steps (`patches/syntect`, `patches/onig_sys`).

**Why it looks wrong.** Output that depends on the clock is not deterministic,
and the usual answer to slow work is a background thread.

**Why it is so.** Anybody in a channel can post the text. A message made for it
froze the app for seconds, and one shape of ordinary JavaScript never finished at
all. A thread would keep the window alive, but the browser has only one
([0006](0006-web-runs-on-one-thread.md)), and a regular expression that never ends
would still take a core. In 5,612 real files nothing used more than a third of
the limit ([PINS.md](../PINS.md)).

Because the limit is meant for optimized code, `syntect` and `onig_sys` are
optimized in debug builds too.

**Look again when** syntect ends such a search itself.
