# One approval for an ordered release

Proposal for [v1](https://github.com/karyalabs/matty/issues/1473). Only the
early gpuicn interaction check ships with this document. Keep the current
[release procedure](releasing.md) until a dry run passes.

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

## What the maintainer approves

Keep ordinary code review separate from permission to publish. For an
ordinary PR, approve its exact head and opt into GitHub auto-merge. For a
release, review one generated plan showing the channel and versions, base
SHAs, selected PRs and reviewed head SHAs in dependency order, expected
dependency changes, changelog and destinations. Allow a Matty-only plan.
The selected stable or prerelease channel is explicit and immutable.

Use a protected GitHub environment on the trusted default branch for the
release decision. Bind approval to the plan digest and workflow revision.
New code, a new destination, unrelated base changes or a changed plan
invalidate that approval. A generated version, checksum or notes update
can proceed only if it matches the approved transformation. Never infer
publication consent from a green check, label, comment or contributor reply.

## Execution after approval

Use the existing Karya GitHub App and merge queues. Persist the plan and
current step in a protected, bot-owned ref with compare-and-swap updates.
Keep one active plan per target. Reject a second start instead of replacing
a pending release. Use one GitHub check for progress and links to evidence.

| Verified event | Next action |
| --- | --- |
| Plan approved | Check reviews, head SHAs and dependencies. Enqueue independent approved PRs with expected head SHAs. Allow unrelated work to be reviewed during the freeze. |
| Selected gpuicn tree green | Run Matty's two interaction suites against that exact candidate in isolation before publishing to crates.io. If a compatibility change is needed, require a revised plan. A compile-only canary cannot satisfy this gate. |
| Consumer tests pass | Generate the gpuicn release PR, verify the allowed diff and let the queue merge it. Reuse the existing publish workflow. |
| Crate available | Extend the existing bump-downstream action to include docs/PINS.md. Verify crate origin, version, checksum and lockfile diff. Never force-push over a maintainer fix. Queue the bot PR through normal checks. |
| Pin merged and required Matty changes green | Verify the actual merged tree, including the exact pin. Generate the Matty release PR from that commit. Queue only version, workspace lock versions and approved notes. Block a stale release PR if its base moves. |
| Release commit green | Build the approved commit in parallel. Verify all expected packages, signatures, notarization and checksums before publication. Skip stable-only destinations for RCs. |
| Release published | Verify the public tag, manifest and downloads. Resume any failed distribution step independently. Send one summary and finish. |

Match each event to its repository, workflow ID, ref, commit and plan.
On an event, fetch current GitHub state once and advance only if the
prerequisites hold. Replayed events must find the same PR, tag or uploaded
artifact. Handle out-of-order events by checking already completed steps.
A manual Resume rechecks the same state after a missed event. No agent
watch loop, sleeping runner or scheduled full-repo scan. A blocked plan
reports the first actionable failure, owner, failing job and next action.

### Trust boundaries

- Keep fork CI on disposable GitHub-hosted workers with read-only permissions
  and no secrets. Preserve GitHub's fork-run approvals. Never check out PR
  code in a privileged event handler. Require review again after a push.
- A trusted controller reads metadata only. Restrict App installation
  tokens to the repo and operation being performed. Protect workflow,
  dependency source, signing and permission changes with explicit review.
- Keep required checks and queue protections. A green PR cannot substitute
  for validation of the combined tree. Verify queue provenance and base
  before reusing a result. Never promote fork caches into signing jobs.

## Rollout and recovery

1. Record queue wait, execution time, time to first actionable failure,
   job minutes per merge, duplicate builds and interventions per release.
   Report p50 and p95 separately for cold and warm runners. Protect fast
   feedback capacity from packaging jobs. Use the existing 3-minute PR,
   8-minute queue and 30-minute release budgets as targets.
2. Probe signing with a tiny disposable binary before expensive builds.
   On a known runner failure retry only the Mac job once on a hosted Mac
   at the same SHA. Keep successful platform artifacts with verified
   digest and run provenance. Stop on invalid credentials, failed tests
   or signature mismatches. Never retry a failed assertion to get green.
3. Run the controller in read-only mode against RC2 events. Replay a stale
   head, duplicate publication, late CI failure, missing artifact and
   changed dependency. Expect zero writes. Then dry-run one prerelease
   end to end with publishing disabled. Require zero manual transitions
   after approval on the happy path before enabling writes.
4. Disable the controller and revoke its write token to return to manual
   release PRs. Keep a record of completed irreversible steps. Resume
   from published versions without retagging or republishing them.

## Flathub for v1

The [local manifest](../packaging/linux/flatpak/dev.arya.matty.yml) wraps
a prebuilt binary. Prepare a separate source build with pinned, vendored
Cargo inputs, offline compilation, AppStream validation and permission
review. Test sign-in, keyring, file dialogs, notifications and idle status
inside the sandbox. Submit for Flathub review separately. Once accepted,
open an update PR from each verified stable tag and track its result
independently. Store review time must not tie up a desktop release runner.
