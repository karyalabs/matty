# CI

Three workflows, one required check, no merge queue and no CI labels.

| Workflow | When | What | Blocks |
| --- | --- | --- | --- |
| `check.yml` | every pull request | Linux fmt, clippy and the plain-Rust checks; macOS clippy, the app icon and the workspace tests when the change can reach them; cargo-deny; no Rust file that nothing compiles; the browser app's type-check; the phone app's checks and tests when the change can reach it; a release-train PR's plan | yes: `check` is the required check |
| `after-merge.yml` | every push to master that touches more than `site/`, `docs/` and Markdown | `check` again on the merged commit, now with the Linux workspace tests; the web build; the live tests against Mattermost 12.0 | no: a failure opens or comments on "Master is failing" |
| `nightly.yml` | 02:23 UTC and by hand | Linux and macOS workspace tests, the macOS release build and dev bundle, the universal bundle, the Linux packages, Windows (clippy, tests, installer and its smoke test), live tests on every supported Mattermost, cargo-deny, and `check` as a fork's pull request runs it | no: a failure opens or comments on "Nightly is failing" |
| `security.yml` | 04:41 UTC and by hand | known security flaws in everything Matty, gpuicn and gpui-icons depend on, also Go, Dart and npm packages, the Android app's libraries and GitHub actions ([below](#known-security-flaws)) | no: it keeps the issue "Known security flaws in dependencies" and comments there when a flaw is new or its fix came out |

The phone app's checks (`phone-check.yml`, on GitHub's machines) are part of
`check`, so they block a merge. They take about 3 minutes and are left out only
when a pull request changes nothing the app is built from
([mobile.md](mobile.md)). `scripts/ci/touches-phone.py` decides that from the
crates' own manifests. They used to run for `apps/mobile` and `matty-mobile`
alone, and most changes to the sync engine and the models under them reached
master without one phone test.

`server-plugin.yml` runs beside `check` when a pull request touches the
server's plugin ([notifications.md](notifications.md)). `flatpak.yml` does the same when it
touches the Linux packaging ([flatpak.md](flatpak.md)). They are not
required, so they do not block a merge.

After a merge `mobile.yml` runs the phone app's checks again and builds the Android app on Linux and the iPhone app for the
simulator on one of GitHub's Macs. Those are often short: when none is free in
about 15 minutes, GitHub cancels `build (iphone)`. That says nothing about the
change; run the job again. It does not move to our own Mac, which the required
check needs.

## When master is red

After merge, Nightly, Mobile, Server plugin and Site each keep one issue
("Master is failing", "Nightly is failing" and so on) through
the shared action
[`report-failure`](https://github.com/karyalabs/.github/tree/main/actions/report-failure). A failure opens it or comments on it, with the errors of
each job. A job that no machine took or that ran out of time is a failure too.
The next run that is all green closes it, so an open one means red now. Two
jobs may go without a machine, because GitHub's Macs often are short: `build
(iphone)` and the Mac of Nightly's `fork check`. Their run says so in a
warning, and does not close an issue.

## When a pull request is red

The red `check` explains the failed jobs in a few lines each: the compiler's
error with its file and line, the failed test with its panic, the advisory and its
fix. They are annotations of `check` and the run's summary, written by
[`explain-failure`](https://github.com/karyalabs/.github/tree/main/actions/explain-failure).
It reads the logs after the fact and decides nothing.

## From pull request to master

1. Open the pull request, and turn on auto-merge (`gh pr merge --auto
   --squash`, or the button).
2. `check` runs: about 4 minutes on our machines.
3. When it is green, GitHub squashes the pull request onto master. There is
   no queue and no need to update the branch first.
4. `after-merge.yml` checks the merged commit. If two pull requests passed
   alone but break together, it says so within minutes; fix it forward
   before merging more.

Every pull request runs the same jobs, apart from two that are left out when the
change cannot reach them: the phone app's, and `macos`. `macos` is left out
when every changed file is in a place that no crate reads: the phone app's Dart
side, the website, the server plugin, the push relay, and documents. One pull request
in four is like that, and each used to hold one of our two Mac runners for three
minutes. `scripts/ci/touches-desktop.py` has the list. Anything not on it runs
`macos`, and its test fails when a crate starts to read a file from there.
`check` passes without `macos` only when that script ran and said so. There are
no tiers or labels. A new push to a pull request cancels its older run.

A push that only changes `site/`, `docs/` or Markdown files skips After
merge: it would hold both Linux runners (the web build and the Linux tests)
while the site deploy waited behind them. The two docs
that tests read (`docs/accessibility/contrast.md`,
`docs/markdown-deviations.md`) still start it. `site.yml` builds and deploys
the website on GitHub's machines, so a site change is live about a minute
after merge. `macos` does not run for such a change before the merge either, so
nightly is its first run of the desktop tests.

Release checks `after-merge.yml` for the exact commit it releases
([releasing.md](releasing.md)), and the release train verifies its own PRs
inside `check` ([release-pipeline.md](release-pipeline.md)).

## Where jobs run

Pull requests from this repository, master and the nightly run use Karya's
machines ([self-hosted-runners.md](self-hosted-runners.md)): macOS on the
Mac mini's `karya-ci-macos` runners, which run as a separate `ci` user,
and Linux on the OVH box (`KARYA_LINUX_RUNNER`), except for a pull request's
`linux` job. That one runs on GitHub's machines: on ours it took 50 seconds, but
waited up to half an hour behind the web build and the Linux tests of other
merges. A pull request's
`macos` job goes to one of GitHub's Macs when it should be done there sooner
(`scripts/ci/pick-mac.py`): it takes 9 minutes there and 4 or 5 on ours, but ours does
two at a time and can be away. If GitHub has no
Mac free, run the failed job again and it goes to ours. If ours does not come,
cancel the run and run all its jobs again, which chooses anew. Our machines keep `target/` warm
between jobs, and `check.yml` and the nightly tests build incrementally
there (`CARGO_INCREMENTAL`). Pull requests from forks run every job on GitHub's machines,
so outside code never runs on ours; GitHub still asks a maintainer to
approve their runs ([review-events.md](review-events.md)). Those runs start
from a build cache (`.github/actions/build-cache`). GitHub lets a pull
request read only caches saved on master, and master runs on our machines, so
the nightly `fork-check` job runs `check.yml` on GitHub's machines to save it.
`fill-cache.yml` does the same after a merge that changes the patches, `Cargo.lock` or
what else the cache is built from, or every pull request would build GPUI again until
then.

`check.yml` runs the workspace tests with `scripts/ci/test-programs`: the programs
`cargo test` would run, built with the same arguments, but at the same time.
Most of them wait on timers and small servers with the processor idle. Each
program's output is a folded group in the log, and what failed is printed again
at the end. It never tries anything again. Nightly still uses plain `cargo test`.

cargo-deny, the live Mattermost tests and the nightly Windows jobs always run
on GitHub's machines. Release dry runs build Windows on the organization
Windows runner when `MATTY_WINDOWS_RUNNER` is set.

## Budgets

`scripts/ci/budgets.json` holds the longest time each job may usually take, without
waiting for a machine, and the fewest tests it must run. Nightly compares the last
30 successful runs with it and fails on a slower job, on fewer tests, on a skipped
one and on a job that no longer exists. `scripts/ci/budgets.py --tighten` writes
down what got better. Loosening one takes a pull request that says why.

## Known security flaws

`security.yml` looks up every lockfile of matty, gpuicn and gpui-icons, and
every action that a workflow in them or in `karyalabs/.github` uses. A tag such
as `@v4` is looked up as the release it points to that day. It does not cover:

- **The iPhone app's own libraries.** There are none: every plugin is Dart and
  Swift from `pubspec.lock`, and none brings a pod or Swift package of
  its own. Look again when a new plugin does.
- **What builds the Android app.** `gradle.lockfile` has what goes into the app.
  Google's and Flutter's build tools (Gradle plugins) bring old libraries with
  known flaws, such as netty and commons-compress. They run only on the machine
  that builds, and we do not choose their versions; they change with the Android
  Gradle plugin in `apps/mobile/android/settings.gradle.kts`.
- **Nix packages.** The database has no list of flaws for nixpkgs, and guessing
  from another Linux's list says nothing about what nixpkgs already patched.
  Every release takes the newest nixpkgs instead ([nix.md](nix.md)).
- **What a workflow installs by hand**, such as with `pip install` or `npx`.

## Why it is shaped like this

The old CI checked each pull request twice (a lint tier on the pull
request, then the tests again in the merge queue), picked jobs with labels
and path filters, and needed approval and a `/queue` comment to land. Most
of a pull request's time went to that process, not to the builds. Now the
macOS workspace tests, which cover most of the code, run on every pull
request in a few minutes, and the slower or platform-specific suites run
after merge or nightly, where a failure costs a fix-forward instead of
everyone's wait.

### If everything should pass before the merge

Nothing here stops a merge that only After merge would catch. A merge queue would:
`after-merge.yml` also starts for one (`merge_group`), and ends in a `check`
that needs every suite. It has not run that way yet. To turn it on, a maintainer opens
Settings, Rules, Rulesets, "default branches", ticks "Require merge queue" with
the method "Squash and merge" and a status check timeout of 60 minutes, and saves. A
merge then waits for After merge, 5 minutes as a rule and 10 on a busy day, and
`gh pr merge --auto` enters the queue. Unticking it undoes it. Keep the push in
`after-merge.yml` all the same: a release needs that run.

## Not in CI

The GPUI app's iPhone simulator build (#1153) runs on no workflow. Check it
by hand on a Mac with Xcode when a change touches iOS code or bumps GPUI,
GPUI Kit or gpuicn: `scripts/ios-sim` builds it, `scripts/ios-sim --run` opens
it in a simulator.

The phone app is built but never opened in a simulator or emulator, and never
built for release or signed.
