# Self-hosted runners

Matty uses an Ubuntu server and a Mac mini for CI and releases. An organization
Windows runner handles trusted CI and release dry runs.

## How the switch works

For Linux and macOS, the organization variables
`KARYA_LINUX_RUNNER` and `KARYA_MACOS_RUNNER`
(<https://github.com/organizations/karyalabs/settings/variables/actions>)
take precedence over the repository variables
(<https://github.com/karyalabs/matty/settings/variables/actions>).
Windows uses only its repository variable.

| Variable | Value once the runners are up | Unset |
| --- | --- | --- |
| `MATTY_WINDOWS_RUNNER` | `["self-hosted","Windows","X64","matty-win"]` | `windows-latest` |
| `MATTY_LINUX_RUNNER` | `["self-hosted","Linux","X64","matty"]` | `ubuntu-latest` |
| `MATTY_MACOS_RUNNER` | `["self-hosted","macOS","ARM64","matty"]` | `macos-15` (the organization rejects `macos-14`) |

The value is a `runs-on` value written as JSON. CI reads it in its `changes`
job. The release workflow reads the same variables. If a
machine goes offline, unset the corresponding variable to route new jobs to
GitHub. Cancel and rerun any workflows already waiting for that machine.

What runs where with all three platforms configured:

| Job | Runner |
| --- | --- |
| CI `linux`, `web`, `linux packages` | OVH box. During merge groups with Linux packaging, web runs on GitHub-hosted Ubuntu. |
| CI `macos`, `macos universal bundle` | Mac mini |
| CI `changes`, `deny`, `ci` | GitHub's Ubuntu (seconds to a minute each) |
| CI `integration` (live Mattermost) | GitHub's Ubuntu: on the box the server could not reach the tests' integrations on the host, and four servers beside the builds broke timing-sensitive tests |
| CI `windows`, `windows installer` | Organization Windows runner for master and maintainer PRs to master. Hosted otherwise. |
| CI `windows-tray` | When the VPS runs the workspace, GitHub-hosted Windows runs the native window visibility test in parallel. Hosted workspace runs already include it. |
| CI `windows installer smoke test` | GitHub-hosted Windows, using the MSI from `windows installer` |
| Release `macos universal` (signing, notarization) | Hosted for publication, Mac mini for dry runs |
| Release `linux x86_64` and web build | Hosted for publication, OVH box for dry runs |
| Release `windows x86_64` | Organization Windows runner on master, hosted otherwise |
| Release `GitHub Release`, `Homebrew cask bump` | GitHub's runners |
| `record fixtures` (manual) | GitHub's Ubuntu |

## Before anything else: keep fork pull requests off the machines

Matty is a public repository. A pull request from a fork can change the
workflow files it runs with, so it could ask for these runners by label and
run its own code on Arya's machines. CI already sends fork pull requests to
GitHub's runners, but only an approval step stops an edited workflow:

1. Open <https://github.com/karyalabs/matty/settings/actions>.
2. Under **Approval for running fork pull request workflows from
   contributors**, choose the strictest option, **Require approval for all
   external contributors** (older pages say "outside collaborators").
3. Save.

Then read a fork's workflow changes before approving its run. The runners
run as an unprivileged user, but that user is in the `docker` group on the
OVH box, which is as good as root there.

## Windows CI

Register the x64 runner in the Karya-Windows organization group with labels
`karya-win` and `matty-win`. Grant group access only to selected repositories.
Run it as a dedicated non-administrator Windows service. Give it a writable
work directory on the additional disk. The jobs share this checkout and run
one at a time. Keep the external contributor approval rule above in place
and review any changes to workflows before approving a run.

The service needs Git Bash, PowerShell 7, Python, jq, 7-Zip, .NET SDK 8,
rustup, MSVC x64 build tools and the Windows SDK. Install WiX into the
job's temporary directory to avoid conflicts on repeated builds.
On a 50 GB work disk, set `KARYA_CI_TARGET_MAX_GB=32` and
`KARYA_CI_MIN_FREE_GB=12` in the service environment. The shared
`self-hosted-prep` action clears stale distributions and prunes the Rust
build cache when either threshold is crossed. Keep Cargo and rustup homes
outside the checkout. The service defaults to three Cargo jobs on 8 GB of RAM.
The Windows workspace test step uses one build job to keep the largest
rustc processes from overlapping. Self-hosted Clippy and test builds omit
debug symbols. Debug assertions and test execution stay enabled.
Git Bash must pass the literal `/target/` pattern to Git during cleanup.
Set `MSYS2_ARG_CONV_EXCL` on the prep step so the disk thresholds above
control when the cache is evicted.

The Windows service uses `ACTIONS_RUNNER_HOOK_JOB_STARTED` to run
`C:\MattyPolicy\check.ps1` before job steps. Allow master pushes, scheduled and manual
builds and same-repository PRs to master by devaryakjha (99560530).
CI routes every merge group to GitHub-hosted Windows. Keep the service policy and repository selection in sync when
onboarding projects. Jobs share persistent disk and service credentials.
Only add equally trusted projects. Keep fork code on GitHub-hosted machines.

On this VPS the unoptimized Markdown stress test exceeded 500 ms twice.
The Windows test job uses Cargo test profile optimization level 1 only for
`matty-markdown` and `pulldown-cmark` on the self-hosted runner. Debug
assertions stay enabled. Hosted builds retain the default profile.

## Linux: the OVH box

The script installs the packages the jobs expect (the ones GitHub's image
has), Docker if missing, Rust 1.100.1 and the web build's nightly, creates a
`matty-ci` user and registers the runners as systemd services.

1. Open <https://github.com/karyalabs/matty/settings/actions/runners/new>,
   pick **Linux**, and copy the token from the `./config.sh` line (it starts
   with `A` and is valid for an hour). Do not run the commands on that page.
2. On the box:

   ```sh
   git clone --depth 1 https://github.com/karyalabs/matty /tmp/matty-setup
   sudo /tmp/matty-setup/scripts/ci/setup-linux-runners --token <TOKEN>
   ```

   It registers one runner for every 4 cores and 8 GB of memory, up to 4;
   pass `--count N` to choose. Each runner runs one job at a time, so with 3
   a pull request's `linux`, `web` and two `integration` jobs run almost all
   at once. Plan for about 60 GB of disk per runner plus 10 GB for images.
3. Check the runners show as **Idle** at
   <https://github.com/karyalabs/matty/settings/actions/runners>.
4. Set `MATTY_LINUX_RUNNER` to `["self-hosted","Linux","X64","matty"]`.

Running the script again with a fresh token adds runners up to the count and
updates the packages and toolchains.

## macOS: the Mac mini

Register a separate runner for Matty next to the ones the other repositories
use. A runner belongs to one repository, so this does not touch them.

1. Make sure the Mac has:
   - Xcode or its command line tools (`xcode-select --install`); the
     release job needs `xcrun notarytool` and `stapler`.
   - rustup with Matty's toolchain and both macOS targets:

     ```sh
     curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
     ~/.cargo/bin/rustup toolchain install 1.100.1 --profile minimal \
       -c rustfmt,clippy -t aarch64-apple-darwin,x86_64-apple-darwin
     ```

   - `gh` (`brew install gh`): the macOS job uses it to open the "macOS CI is
     failing on master" issue.
   - Optionally Rosetta (`softwareupdate --install-rosetta --agree-to-license`),
     so the universal bundle job also runs the Intel slice.
2. Open <https://github.com/karyalabs/matty/settings/actions/runners/new>,
   pick **macOS** and **ARM64**, and copy the version in the download URL and
   the token.
3. In Terminal, as the user the other runners use:

   ```sh
   mkdir ~/actions-runner-matty && cd ~/actions-runner-matty
   curl -sSfLO https://github.com/actions/runner/releases/download/v<VERSION>/actions-runner-osx-arm64-<VERSION>.tar.gz
   tar xzf actions-runner-osx-arm64-<VERSION>.tar.gz
   ./config.sh --unattended --url https://github.com/karyalabs/matty \
     --token <TOKEN> --name mac-mini-matty --labels matty --work _work
   echo "$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin" > .path
   ./svc.sh install && ./svc.sh start
   ```

   The service is a LaunchAgent, so that user must stay logged in, and the
   Mac must not sleep (System Settings, Energy: prevent automatic sleeping).
   Signing needs the logged-in session too.
4. Check it shows as **Idle**, then set `MATTY_MACOS_RUNNER` to
   `["self-hosted","macOS","ARM64","matty"]`.

One runner means one macOS job at a time. On master each merge queues the
`macos` and `macos universal bundle` jobs, and only the newest waiting one
of each is kept (docs/CI.md), so a burst of merges does not pile up.

The release job imports the Developer ID certificate into a temporary
keychain in the job's temp folder and deletes it at the end, even when the
job fails, so the certificate never stays on the Mac.

## Upkeep

The jobs look after themselves:

- **Warm builds.** On a self-hosted runner the checkout is reused and
  `target/` is kept between jobs, so cargo builds incrementally instead of
  restoring GitHub's cache (rust-cache is skipped there).
  The shared `karyalabs/.github/actions/self-hosted-prep` action runs after
  every checkout: it deletes every other untracked file, empties
  `target/dist` so no job uploads an older package, and deletes `target/`
  once it passes 60 GB. To change that limit for every repository on a
  runner, add `KARYA_CI_TARGET_MAX_GB=40` to the runner folder's `.env` and
  restart its service.
- **Tools.** wasm-bindgen, wasm-opt and appimagetool are downloaded once per
  runner into its tool cache (`scripts/ci/fetch-tool`). Debian packages are
  installed only if missing (the shared `gpui-deps` action), so the jobs
  never need sudo on the box. The Rust toolchain comes from
  `rust-toolchain.toml` through the shared `rust-toolchain` action, so a
  version bump touches that file only.
- **Test servers.** Each integration job starts its Mattermost server under
  its own Compose project and port, and removes it with its volumes when it
  ends. A daily cron job on the OVH box (`/usr/local/bin/matty-ci-cleanup`)
  removes any a cancelled job left, prunes dangling images and deletes
  runner logs older than two weeks. Mattermost images are kept, so later
  runs skip Docker Hub.
- **Runner updates.** The runners update themselves when GitHub ships a new
  version.
- **Disk on the Mac.** The Mac mini runs several runners and repositories,
  so the per-checkout `target/` limits add up. A LaunchAgent from
  `karyalabs/.github` (`runner/macos`) runs at login and every 6 hours. It
  keeps 100 GB free: first it removes old runner logs and versions,
  Homebrew and Xcode caches, unused git dependencies and pinned toolchains
  no checkout uses, then, when no job is running, the `target/` folders of
  checkouts unused for a week and after that the largest ones. Install it
  once on the Mac, as the runners' user:

  ```sh
  git clone --depth 1 https://github.com/karyalabs/.github /tmp/karya-github
  /tmp/karya-github/runner/macos/install
  ```

  `karya-runner-cleanup --report` shows where the space is, and the log is
  `~/Library/Logs/karya-runner-cleanup.log`. When a job starts with less
  than 30 GB free, `self-hosted-prep` drops that checkout's `target/` and the
  run shows a "Runner disk low" warning. Set `KARYA_CI_MIN_FREE_GB` in the
  runner folder's `.env` to change that.

If jobs sit at "Waiting for a runner", the machine or its service is down:
run `sudo ./svc.sh status` in the runner's folder (`~matty-ci/matty-runner-1`
on the box, `~/actions-runner-matty` on the Mac), or delete the variable
to fall back to GitHub's runners.
