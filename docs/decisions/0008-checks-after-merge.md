# 0008: A pull request does not run every test, and master can turn red

**Decision.** One required check, `check`: Linux lints, macOS lints and tests,
cargo-deny, the browser app's type-check, the phone app's tests when the change can reach the app, and for a
release train's pull request its plan. The Linux tests,
the built browser app with its size, and the live server tests run after the merge; Windows and the
packages run nightly. Pull requests have no merge queue, labels or other path filters;
After merge skips a push that only changes `site/`, `docs/` or Markdown. A
failure opens an issue and is fixed forward.

**Why it looks wrong.** A pull request can merge green and still turn master red:
the browser app outgrew Cloudflare's limit that way, and live tests failed.

**Why it is so.** The process before this checked each pull request twice, with
labels, path filters and a queue, and most of a pull request's time went to that
and not to building ([CI.md](../CI.md), "Why it is shaped like this"). The macOS
tests cover most of the code in about 4 minutes. The rest would hold two shared
Linux machines for much longer on every push.

**What it asks of you.** Before merging a change to shared app code that adds a
large dependency or much code, run `scripts/web build` and read the size. Before a release, After
merge must be green for that very commit, and the Release workflow insists on it.

**Look again when** the browser build takes under five minutes on a GitHub machine.
