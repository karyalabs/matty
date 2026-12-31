---
name: release-matty
description: Prepare, watch and finish a Matty release. Use when the maintainer asks for a release, or when a Release run failed. Merging the release pull request publishes, so it needs the maintainer's explicit yes.
---

# Releasing Matty

If a release train plan is active (**Release train** in Actions,
`docs/release-pipeline.md`), use that and not this. Otherwise
`docs/releasing.md` is the procedure. This is the order of work and what goes
wrong. **Merging the pull request that changes the version publishes the app.**
Never merge it, or run Release with "Publish", on your own.

## Before

- `after-merge.yml` is green on the commit you start from. A commit that only
  changes `site/`, `docs/` or Markdown has no such run: go by the one before.
- Every pull request meant for it is merged. gpuicn is released first if Matty
  needs something unreleased from it (skill `bump-ui-stack`).
- Read the diff since the last tag, not only its titles:
  `git log --oneline v<last>..origin/master`.
- Do the first-minutes walk on that commit (skill `run-matty`).
- A dry run (**Release**, nothing ticked) builds and signs everything and
  publishes nothing.

## The pull request

Title "Release <version>" (After merge gives a commit whose message starts with
"Release " a queue of its own), and in one commit:

- `version` in `Cargo.toml`, then `cargo metadata --format-version 1 >/dev/null`
  for `Cargo.lock`;
- `CHANGELOG.md`: the Unreleased lines under `## [<version>] - <date>`, an empty
  Unreleased above, a sentence or two on top, the link at the bottom. Check each
  line against what its pull request really does.

Say in the body what was not tried by hand (macOS, Windows, real desktops).

## After the merge

The run takes 25 to 50 minutes. It checks once that After merge passed for the
same commit and does not wait for it. Hold other merges until it has published:
they would not be in the release, but once master has moved, the automatic retry
and a manual "Publish" run no longer work.

| It fails with | Do |
| --- | --- |
| one build got no hosted machine, often the Mac | It is retried once by itself if nothing else failed. After that, re-run the failed jobs: the other builds are kept |
| "Check the release commit" | After merge is still running or failed for that commit. Get it green first, then re-run the failed jobs |
| a bug in the code | Merge the fix and bump the version again. Only the commit that set the version can publish |
| one 5xx from GitHub | Re-run the failed jobs |
| `Flatpak repository` | The release stands. Fix the cause and re-run the failed jobs soon, but never in an older release's run (`docs/flatpak.md`) |

Then check what people get: the release's eight desktop packages, the web archive and `SHA256SUMS`, the
Homebrew cask, the Nix pull request, the Flatpak repository (stable only; without its
secrets the job only warns), karyalabs.dev/matty/app, and that an
installed version offers the update.
