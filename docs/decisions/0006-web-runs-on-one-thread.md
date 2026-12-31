# 0006: The browser app does everything on the page's one thread

**Decision.** GPUI's background tasks and the sync engine run on the page's main
thread. `?threads=1` turns GPUI's web workers on, for experiments only.

**Why it looks wrong.** The build carries what threads need: a nightly
toolchain, a standard library with atomics, shared memory and cross-origin
isolation. Then it doesn't use them, and a slow task holds up a frame.

**Why it is so.** A browser forbids blocking the main thread. When it meets a
lock that a worker holds, `Atomics.wait` traps, GPUI's `App` stays borrowed and
the page never answers again. Signed in to a server with live traffic, that
happened in most runs. Without workers it has not, and frames cost the same
([web.md](../web.md), "Performance").

The nightly build stays because GPUI's web platform needs shared memory to
compile and start.

**Look again when** no lock is shared between the main thread and a worker, in
GPUI, GPUI Kit and Matty.
