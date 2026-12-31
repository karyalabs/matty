# Releasing Matty

For the event-driven route see [One approval for an ordered release](release-pipeline.md).
Use the following standalone procedure only outside an active plan.

A release is a pull request. This follows D5 and D7 of
[engineering-process.md](engineering-process.md): one release a week from a
green master, plus a hotfix release when a release-blocking fix lands.

## Cutting a release

1. Claude opens the release PR from master, titled "Release <version>":
   - `version` in `Cargo.toml`'s `[workspace.package]` becomes the new
     version (pre-release suffix included), and `Cargo.lock` follows
     (`cargo metadata --format-version 1 >/dev/null` updates it);
   - `CHANGELOG.md` gets a `## [<version>] - YYYY-MM-DD` entry written
     by hand from what merged since the last release, and the link at the
     bottom.
2. Merging it is the go. `release.yml` sees an unreleased version on
   master and builds macOS (signed, notarized), Linux and Windows from that
   commit, verifies push CI for that commit, then creates the
   tag `v<version>` and the GitHub release with the changelog entry on top,
   signs the update manifest, bumps and merges the Homebrew cask on
   karyalabs/homebrew-tap (stable versions only), opens a self-merging pull request that points the Nix flake at
   the release ([nix.md](nix.md)), pushes the web app's Docker image to
   `ghcr.io/karyalabs/matty-web` ([self-hosting.md](self-hosting.md)) and
   deploys the web build to karyalabs.dev/matty/app and
   demo.karyalabs.dev/matty. A stable version also goes to Matty's own
   Flatpak repository, once that is set up ([flatpak.md](flatpak.md)).
3. Nothing else is pushed by hand: no tags.

The release PR runs the usual `check` ([CI.md](CI.md)), so it lands in a
few minutes. The
Release workflow builds macOS, Linux, Windows and the web bundle side by
side; the deploy after publishing only uploads the web bundle. Windows, on
GitHub's runners, is the longest build; it restores CI's nightly cache.

The Linux app is tuned to how it is used (profile-guided optimization).
`scripts/linux-tuned-build` builds it with counters, switches channels,
scrolls and types in the preview, then builds it again with what it counted.
On the journey it is trained on, that takes 7 to 12% less CPU per frame, and it
makes the Linux build about 7 minutes longer. If any step of it fails, the
release gets the plain build and the run shows a warning.

## Signing and recovery

Publication uses GitHub-hosted builders so an offline private worker cannot
hold up a release. Dry runs retain the private pool. If GitHub reports a
hosted capacity failure before a single build starts, Recover release runner
retries that job and its dependants once on the same commit. A newer master,
another failure, manual cancellation or any started build step blocks recovery.

Only master builds use Developer ID credentials. Before compiling either
Mac architecture, the runner signs and verifies a temporary executable.
If the shared Mac reports both a broken certificate chain and
`errSecInternalComponent` on that probe, Release retries the Mac job
once on GitHub's macos-15 runner with the same commit and signing steps.
Linux, Windows and web keep their original builds. Other errors stop
the Mac job. No retry switches a signed build to ad hoc signing.

A version is published only from its own release commit, the one that
set the version in `Cargo.toml` (`scripts/ci/release-plan`). While a release
is still building, or after its run failed, a later push to master that
touches `Cargo.toml` releases nothing, and it can't cancel the release's run:
runs that may publish wait only for runs of the same commit. To finish a
release whose run failed, use **Re-run failed jobs** on that run. A manual
run with "Publish the release" is refused on any other commit; if the
release commit can no longer be published, bump the version in a new
release PR.

Before publishing, Release checks the latest `after-merge.yml` run on
master for the exact release SHA and the `check` job in its current
attempt. Both must have completed successfully. If After merge is still
running, use **Re-run failed jobs** in Release once it passes. This keeps the built packages.
If After merge was cancelled, re-run it first.
A commit that only changes `site/`, `docs/` or Markdown has no After merge
run ([CI.md](CI.md)), so publish a commit that changed more; a release
train's own commit always does, since it bumps `Cargo.toml`.

A web-only run of a master commit deploys the browser build After merge
made of that commit, waiting for it if it is still building, and builds
its own only when there is none.
If code needs fixing, merge the fix and bump the version in a new release
PR: a manual run with **Publish the release** checked works only while the
release commit is still master's newest. The manual hosted desktop option
still routes both Mac and Windows builds to GitHub.

Release checks the exact filenames, nonzero sizes and checksums for each
successful desktop build. Pre-releases may omit a failed Linux or Windows
build. Stable releases require all eight desktop packages, a notarized Mac
build and a signed update manifest with its public key configured.

Release uploads a draft first, then compares every GitHub asset digest
with the local file, including the checksum list and any update manifest
and signature. A mismatch leaves the draft private. A retry can refresh
a draft for the same commit and release channel. Inspect any draft from
a different commit before retrying. Published releases are never replaced.
After publication, the tag must resolve to the release SHA before the
downstream jobs run.

## Restoring missing checksums

If only `SHA256SUMS` is missing, run **Release** on master with the
original successful Release run ID in `restore_checksums`. Leave the
other options off. This requires the original build artifacts and the
current version’s tag. It checks each package against both the build
and the published asset digest before uploading the missing list.
It does not overwrite an existing file or republish the release.

## Dry runs

Running **Release** on master without ticking "Publish the release" builds,
signs and notarizes everything and publishes nothing. The same dry run
runs every Monday at 03:17 UTC on master, so a broken step shows up before
release day.

## Versions

`Cargo.toml` is the one source of the version: `matty --version`, the
update manifest, the packages and the tag all read it. The Linux packages
turn a pre-release's `-` into `~` for rpm, and the MSI keeps only the three
numbers (it replaces an installed build of the same three numbers).

Before 1.0 every release was a beta, `0.1.0-beta.N`. From 1.0.0 on:

- a stable release is `MAJOR.MINOR.PATCH` with no suffix. GitHub marks it
  as the latest release, the website's download buttons follow it, the
  Homebrew cask moves to it, and the in-app updater offers it on both
  channels;
- a beta of the next minor version is `MAJOR.MINOR.0-beta.N` (for example
  `1.1.0-beta.1` after `1.0.0`). GitHub marks it as a pre-release, and only
  the beta channel in Settings > Advanced offers it;
- a fix for the current stable release is a patch version (`1.0.1`), cut
  the same way.

## Update channels

The app follows the channel picked in Settings > Advanced. A fresh install
of a beta starts on the beta channel and a fresh install of a stable
release starts on stable; a choice, once saved, sticks. The beta channel
gets every release, so it never falls behind stable. People who installed
a beta before 1.0 stay on the beta channel until they switch.

## Settings this needs (Arya, once)

- The `v*` tag ruleset must let the release workflow create tags: karya-karta,
  the Karya bot app, is on its bypass list, and its `KARYA_BOT_APP_ID` and
  `KARYA_BOT_PRIVATE_KEY` organization secrets reach matty
  ([org-settings.md](org-settings.md) steps 4 and 5).
- `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` in the `release`
  environment, for the web deploy (karyalabs.dev, [web.md](web.md)).
- karya-karta must be installed on karyalabs/homebrew-tap too: it
  bumps the cask with the same app secrets.
- `ghcr.io/karyalabs/matty-web` must be public. GitHub makes a new package
  private, so after the first release that pushes it: the organization's
  **Packages** tab → **matty-web** → **Package settings** → **Change
  visibility** → **Public**. If that is greyed out, allow public packages in
  the organization's **Settings → Packages** first.
