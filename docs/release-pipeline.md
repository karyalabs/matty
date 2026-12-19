# One approval for an ordered release

The [controller](../.github/workflows/train.yml) coordinates approved snapshots
of Matty and optionally gpuicn. The [manual release path](releasing.md)
remains available. Use one path at a time.

## What RC2 cost

GitHub Actions timestamps on December 16, 2026, in UTC. Durations overlap.
Job minutes below are elapsed execution time summed across runners, including
self-hosted machines. They do not measure billing or model usage.

| Stage | Wall time | What delayed feedback |
| --- | ---: | --- |
| [gpuicn release](https://github.com/karyalabs/gpuicn/actions/runs/49742041803) | 34.6 min | The canary ran cargo check. It could not detect a click on a clipped menu item. |
| [Matty pin PR](https://github.com/karyalabs/matty/actions/runs/49745355453) | 15.4 min | Linux waited 14m06s to run 49s of work. |
| [First queue run](https://github.com/karyalabs/matty/actions/runs/49748088395) | 24.2 min | macOS found the failure in 2m34s. The run used about 48.5 job minutes overall. |
| [Fixed queue run](https://github.com/karyalabs/matty/actions/runs/49752157251) | 16.1 min | All three platforms passed the same group-chat test after it scrolled the menu. |
| [Release](https://github.com/karyalabs/matty/actions/runs/49755220913) and [retry](https://github.com/karyalabs/matty/actions/runs/49759498535) | 55 min to publication | The self-hosted Mac failed signing within five minutes. The retry rebuilt Windows, Linux and web too. |

### First change

Exercise the existing first-minutes and new-message journeys on a gpuicn
pin change in the PR's macOS job. The warm Mac found the RC2 failure
while Linux was still queued. Keep the full queue matrix. Measure the
incremental PR cost and time to first failure before extending this rule.

## Operation

Deploy [gpuicn support](https://github.com/karyalabs/gpuicn/pull/286)
and this workflow to their default branches before using the combined path.
Use the existing Karya GitHub App installation for both repositories, with
Contents and Pull requests write and metadata read. Keep the required
`check` check, squash merges, PR body in squash messages and auto-merge
enabled. Without a merge queue the train merges its PR itself once `check`
is green; a merge that lands on any parent other than the plan's base stops
the train.
Restrict who can update workflow files and the bot state ref. The controller
does not change repository settings.

1. Review and merge ordinary changes as usual ([review-events.md](review-events.md)). Finish the
   reviews and let GitHub merge the selected PRs. A plan covers the resulting
   default-branch commits. It cannot authorize pending contributor code.
2. In Matty **Actions → Release train → Run workflow**, select **master** and
   **preview**. Enter the exact version (no v), release notes without a version
   heading and, if wanted, the next gpuicn version. Leave gpuicn blank for
   Matty only. A library release needs a nonempty Unreleased section.
3. Review the two commit IDs, versions, destinations and changelogs in the run
   summary. Run **approve** with the same fields and the full preview digest.
   Only the repository owner's existing GitHub ID can dispatch these operations.
   An amended plan, a new UTC day, a new state revision or a moved branch
   requires another preview. Preview uses read-only credentials.
4. The controller generates drafts and marks them ready, then requests
   normal queue enrollment for those precise heads. No extra review is
   inferred for other changes. The GitHub queue is authoritative.
   Under normal operation no further input is needed.

## Automatic sequence

- For a combined plan, release gpuicn first. Its workflow tests the approved
  Matty checkout against the candidate on a disposable hosted worker. The
  library tag and registry publish depend on those tests.
- The publication event wakes Matty. It verifies the GitHub tag, the
  registry checksum, downloaded archive and Cargo source revision. Only
  the exact dependency, its lock entry and the pin documentation can change.
  A dependency graph change needs a separately reviewed compatibility PR.
- The merged pin wakes the controller on master. The Matty-only path starts
  here. Generate the release PR with the approved notes, manifest version
  and workspace lock versions. If any other change landed, stop.
- The release workflow builds and verifies the desktop artifacts, requires
  signed updates and notarization for a train, and verifies the uploaded
  draft before making it public. Publication uses hosted builders. A confirmed
  capacity failure can retry one unassigned build once. See [recovery](releasing.md).
- Publication reconciles the tag and updater assets and records completion
  in the run summary. Web deployment, stable package channels and the
  [Flathub candidate](flathub.md) report their own results independently.
  Store submission requires review outside the release controller.

## Recovery and safeguards

Commands and PR code never run inside the controller. It edits known text
files through the Git data API and uses short-lived tokens. A single writer
updates the `release-train-state` branch with non-force ref changes. The
plan and notes are public, so never put secrets in them. A resumed plan
must match the original owner dispatch and its digest. The queue verifies
the plan is active and checks the generated branch's parent and tree on
both the PR and merge group. A stale PR or a new head cannot inherit a
release approval.

Use GitHub Actions failure notifications. Follow the failing job link.
Retry a transient failure with **Re-run failed jobs** on the original
commit. Use **resume** with no version inputs to reconcile a missed event.
Duplicate events look up the existing PR or tag. No scheduled watcher runs.
Resume cannot fix a code failure or approve new code.

To abandon an approval, first remove any enrolled PR from the queue, disable
its auto-merge and stop any release run that has not published. Then use
**stop** with the active digest. It stops future transitions and leaves
evidence intact. Never republish a crate or rewrite a public tag. If gpuicn
already published, finish the pin separately and preview a Matty-only plan.
Disable the Release train workflow to suspend coordination globally.

For a read-only smoke test run **preview**. For a local replay run
`python3 -B scripts/ci/test_train.py`. Live App enrollment, hosting and
signing require the deployed workflows. Check the first coordinated
prerelease before using stable. CI summaries show runner wait, execution
and first failure. Compare these with the RC2 baseline above.
