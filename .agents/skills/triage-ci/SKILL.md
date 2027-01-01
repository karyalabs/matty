---
name: triage-ci
description: Find out why a Matty check is red and whether the change caused it. Use for a failing pull request check and for the "Master is failing", "Nightly is failing" and "Known security flaws" issues.
---

# A red check

## Find the failing line

On a pull request, the red `check` holds what matters of every failed job: the
compiler's error, the failed test and its panic, the advisory. No log needed:

```sh
id=$(gh api 'repos/karyalabs/matty/commits/<sha>/check-runs?check_name=check' --jq '.check_runs[0].id')
gh api repos/karyalabs/matty/check-runs/$id/annotations --jq '.[] | "\(.title)\n\(.message)\n"'
```

Anywhere else, find the job and read its log:

```sh
gh api 'repos/karyalabs/matty/actions/runs?branch=master&per_page=20' \
  --jq '.workflow_runs[] | "\(.id) \(.name) \(.conclusion) \(.head_sha[0:7])"'
gh api 'repos/karyalabs/matty/actions/runs/<run>/jobs?per_page=100' \
  --jq '.jobs[] | select(.conclusion != "success" and .conclusion != "skipped") | "\(.id) \(.name) \(.conclusion)"'
gh api repos/karyalabs/matty/actions/jobs/<job>/logs | grep -nE 'error|panicked|FAILED|##\[error\]' | head -40
```

The issues get a comment for each failed run, with the errors of each job and a
link. Read the newest: the oldest may be fixed. A green run closes the issue.

## Which kind

| Signs | It is | Do |
| --- | --- | --- |
| Job `cancelled` after about 15 minutes with no steps | GitHub had no free Mac | Re-run the failed jobs |
| `actool` crashes in "The app icon compiles with actool" on a hosted Mac | Apple's tool | Re-run the failed jobs |
| `docker` pull refused, crates.io or GitHub 5xx | the network | Re-run the failed jobs |
| `deny` red with a RustSec number nobody touched | a notice published today | Update that crate. An exception in `deny.toml` needs a reason and an issue |
| Only `web` red after a merge | desktop-only code in shared files | skill `web-build` |
| Only Linux tests red after a merge | pull requests test on macOS only | Run that test on Linux |
| Only Windows red in Nightly | nothing else runs the tests on Windows | Look for what differs there: the caption buttons, paths, slower disks |
| Master doesn't compile, and each pull request was green | two merges that git joined and the compiler can't, such as the same function added twice | Fix it forward |
| `--locked` fails after merging master into a branch | a merged `Cargo.lock` | Take master's `Cargo.lock`, move `vendor/gpui` aside, run `prepare-gpui.py`. If the branch changed a dependency, `cargo metadata --format-version 1 >/dev/null` then adds it back |
| One live test red, different each time | a race with the server | Read the server log at the end of the job. Repeat the test 20 times locally before calling it a flake |
| "test is not deterministic" from GPUI | a real thread behind a test window | Give the window a channel that never closes, or the preview |

A re-run proves nothing about a race. If it passes on the second try, find out
why before closing the issue. Never skip, ignore or loosen a test to get green.

`scripts/ci/security-notices.py` writes the security issue. A patch that fixes a
published flaw says `Fixes: <advisory>` in its header, and the script then
leaves that flaw out.

When several pull requests merge in a row, only the newest waiting After merge
run is kept, so a red run can come from any merge since the last finished one.

Which workflow does what: `docs/CI.md`.
