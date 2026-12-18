# CI

## The simpler CI (trial)

Two new workflows run next to the old `ci.yml` while they prove themselves.
Once they do, `check` becomes the required check, the merge queue and labels
go, and `ci.yml` keeps only its nightly run.

- `check.yml`, on every pull request: Linux fmt, clippy and the plain-Rust
  checks; macOS clippy and the workspace tests; cargo-deny. The same jobs for
  every pull request, with no tiers, labels or path filters. `check` is the
  one result to wait on. Pull requests from this repository run on Karya's
  machines (macOS on the `karya-ci-macos` runners, which run as a separate
  `ci` user on the Mac mini); pull requests from forks run the same jobs on
  GitHub's machines.
- `after-merge.yml`, on every push to master: `check` again on the merged
  commit, this time with the Linux workspace tests, the web build and the
  live tests against Mattermost 12.0. It
  blocks nobody. A failure opens or comments on a "Master is failing" issue.

The rest of this page describes the old `ci.yml`.

`.github/workflows/ci.yml` runs the tiers of
[engineering-process.md](engineering-process.md) (section 5.2): pull
requests lint (T1), the merge queue tests Linux and affected platforms
(T2), and the slow release builds, Windows and every supported
Mattermost run once a night (T3), only when master moved since the last
good nightly. A manual run (`workflow_dispatch`) runs the nightly set.

| Job | Pull request (T1) | merge queue (T2) | nightly (T3) |
| --- | --- | --- | --- |
| `linux`: fmt, clippy, plain-Rust checks | always (skipped for docs-only changes) | always | always |
| `linux` workspace tests | `tests` label | always | always |
| `macos`: clippy | always (skipped for docs-only changes) | always | always |
| `macos` workspace tests | `macos` label | native app or macOS inputs | always |
| `macos` release build, `matty --version`, dev bundle, artifact | no | no | always |
| `deny` | when a `Cargo.toml`, `Cargo.lock` or `deny.toml` changes | same | always |
| `web` build | `web` label | browser or shared build inputs | always |
| `integration` (live Mattermost) | `integration` label: 12.0, 10.5 | 12.0 for API, store, sync or server setup | 12.0, 11.7, 10.11, 10.5 |
| `macos universal bundle` | `macos` label | when the packaging changes | always |
| `linux packages` (#216) | `linux` label | when the packaging changes | always |
| `windows`: clippy, tests (#215) | `windows` label | when Windows code changes | always |
| `windows installer` and installer smoke test (#215) | `windows` label | when `packaging/windows/` or `scripts/windows-package` change | always |
| `ci` | the one check to wait on | | |

A PR changing the workspace `gpuicn` pin runs the existing `first_minutes`
and `new_message` tests in the macOS job after clippy. A full macOS test
run already includes both. The [release pipeline proposal](release-pipeline.md)
explains why we check this interaction before queueing.

The queue checks the combined diff. Changes to dependencies, toolchains,
Cargo configuration or CI infrastructure run all three conditional suites.
The web build includes shared app code, locales, assets and WASM dependencies.
macOS clippy still runs on every code change. A direct push outside the queue
also runs all three suites. Keep the path lists in `ci.yml` aligned with
`matty-web` and the live test command as dependencies change.

"The packaging changes" means `packaging/`, `scripts/*-package`,
`scripts/release-*`, `scripts/dev-bundle`, `Cargo.lock`,
`rust-toolchain.toml` or `ci.yml` itself. Every decision about what runs is
made in the `changes` job's "Plan the run" step; the jobs only read its
flags.

The `full-ci` label runs every pull request job above. Add a label when a
change is risky in a way lint cannot see, and use the narrowest one: the
sync engine or the store (`tests`, `integration`), platform code
(`macos`, `windows`), or packaging (`linux`, `macos`).

Adding a label that is not a CI label starts a run that checks nothing: its
`ci` repeats the latest other `ci` result on the commit, and it never
cancels the real run.

When the macOS or integration jobs fail on master or nightly they open an
issue ("macOS CI is failing on master", "Integration tests are failing on
master"), or comment on the open one. Fix it before merging more.

A new push cancels the older run of the same pull request. Every master run
goes ahead, but each macOS, packaging and Windows job on master runs one at
a time: a running one finishes, and only the newest waiting one is kept.
That job shows as cancelled in the older run, and `ci` still passes because
the newer run checks the same code; no other job may be cancelled.
Artifacts are kept for 7 days.

`linux` also runs a test of the Linux notification backend against a
stand-in notification service, on a private `dbus-daemon` the test starts.

A release PR (`docs/releasing.md`) runs none of the jobs, in the pull
request or the queue, when its only change is the version in `Cargo.toml`
and `Cargo.lock` and the `CHANGELOG.md` entry (`scripts/ci/release-only`
decides): master already checked that tree, and Release builds every
platform from it. A release PR that changes anything else is checked as
usual.

The `windows` job's release build of `matty.exe` runs nightly only; the
`windows installer` job builds one whenever the Windows packaging changes.

## Each commit is checked once

The merge queue squashes a pull request onto the latest master, runs T2 on
that commit, and then moves master to exactly that commit. On push, `changes`
looks up the latest `ci.yml` merge group for the pushed SHA and verifies the
repository and master queue branch. It reads the jobs of that exact run
attempt once. A single completed, successful `ci` job for the same SHA lets
the push skip checkout, path filters and builds even if GitHub is still
closing the run. Missing or ambiguous results, failed runs and API errors
fall back to the normal push checks. The aggregate `ci` still runs.

There is no need to merge master into a pull request before queueing it. The queue
tests the combined tree. Marking a draft ready for review does not start a
run either, since the draft's own pushes already checked that commit.

The jobs on GitHub's runners save their Rust cache only from master, which
is now the nightly run (and the rare push outside the queue); every other
run restores the newest master cache.
The Release workflow can restore the `windows-release` cache saved by
hosted installer builds. It saves nothing itself.

## Feedback and timing

A failed job writes a link to its attempt in the run summary while the
other platforms finish. The required `ci` check still waits for every
planned job. Its summary links each job and separates wait (job creation
to runner start) from execution (start to finish). The first failure is
measured from the first job's creation to the first failed step's finish,
or that job's finish when step timing is unavailable.

The total adds execution minutes across runners, including parallel work.
It excludes skipped jobs and the aggregate itself. Reruns show only the
current attempt. These times come from one Actions jobs request in `ci`.
If reporting fails, the check still reflects the test results. Release-only
and no-work runs skip this request.

## Runners

Linux and macOS jobs run on Karya's own machines when the organization
variables `KARYA_LINUX_RUNNER` and `KARYA_MACOS_RUNNER` name them (the
older repository variables `MATTY_LINUX_RUNNER` and `MATTY_MACOS_RUNNER`
still work while those are unset), and on GitHub's runners (`ubuntu-latest`,
`macos-15`) when neither is set. Setup, labels and upkeep are in
[self-hosted-runners.md](self-hosted-runners.md). Pull requests from forks
always run on GitHub's runners.

To reserve fast feedback capacity, set `MATTY_LINUX_PR_RUNNER` or
`MATTY_MACOS_PR_RUNNER` to a dedicated runner label or label list. These
override only the `linux` and `macos` jobs on same-repository PRs, including
their optional tests. Leave them unset to share the normal pool. For
isolation, use disjoint labels for the general pool and the PR runners so
packaging and queue builds cannot claim the latter.

`changes`, `deny` and `ci` always stay on GitHub's Ubuntu runners: they take
seconds to a minute, and `changes` decides where the rest run. `integration`
stays there too (see self-hosted-runners.md). When the merge queue runs Linux
packaging, it also sends the web build to GitHub’s Ubuntu runners so tests,
packaging and web can start together.

Windows CI runs nightly and on relevant code or packaging changes.
The installer smoke test downloads the MSI from the packaging job and
installs, runs and uninstalls it on a fresh GitHub-hosted Windows machine.
This keeps the build service unprivileged.

Set the repository variable `MATTY_WINDOWS_RUNNER` to
`["self-hosted","Windows","X64","matty-win"]` to use the organization Windows runner
for master CI, release builds and the maintainer’s same-repository PRs to
master. Merge groups use hosted Windows for parallel Cargo builds and the
native tray test. Forks and other contributors also use hosted Windows. Delete the variable to
restore `windows-latest`. The MSI smoke test always runs on hosted Windows.
