# Flathub source build

Matty's own Flatpak repository ships today ([flatpak.md](flatpak.md)).
Flathub is a separate, later step, and has rules this repository can't
meet on its own. Flathub's
[Generative AI policy](https://docs.flathub.org/docs/for-app-authors/requirements)
says the manifest submitted to Flathub must contain no AI-generated or
AI-assisted content. AI tools also must not open the submission pull
request or write its commits, description or review replies, and
AI-generated app code must be disclosed. The generator below was written
with AI help, so its output is a reference for checking a build, not a
file to submit. A maintainer writes the Flathub manifest and pull request
by hand.

[Prepare Flathub candidate](../.github/workflows/flathub.yml) runs separately
after a stable GitHub release is published. It has read-only repository
access and uploads a review artifact to the workflow run. It never submits
to Flathub. Prereleases skip this job.

For a **dry run**, dispatch that workflow on a branch or tag available in
`karyalabs/matty`. The artifact pins the selected commit and uses its UTC
commit date. A release run additionally pins the stable tag, verifies its
commit and workspace version, and uses the publication date. Keep all
three files from the artifact together.

The [generator](../packaging/linux/flathub/prepare.py) reuses the runtime
and permissions from the [local Flatpak](../packaging/linux/flatpak/dev.karyalabs.Matty.yml).
It replaces the prebuilt binary with Matty's Git source, the Cargo sources
from `flatpak-cargo-generator` and release-specific AppStream metadata.
The workflow checks crate checksums and Git revisions against `Cargo.lock`,
validates the desktop entry and AppStream file, and expands the manifest.
The artifact contains download instructions. The actual sandbox build
and runtime checks below still need a Linux builder.

## Verify the artifact

On a Linux machine with the Flathub remote, Flatpak and flatpak-builder,
unpack the artifact into an empty directory. Allow space for the SDK,
the upstream GPUI checkout and Matty patches, all locked dependencies and a Rust release build.
Check the SDK's Rust extension meets the workspace `rust-version`
(currently 1.100). If it is too old, wait for a compatible SDK or update
the runtime and extension together and repeat the build.

```sh
flatpak install --user flathub org.freedesktop.Platform//25.08 \
  org.freedesktop.Sdk//25.08 org.freedesktop.Sdk.Extension.rust-stable//25.08
flatpak-builder --user --download-only build dev.karyalabs.Matty.yml
flatpak-builder --user --disable-download --install build dev.karyalabs.Matty.yml
flatpak info --user --show-permissions dev.karyalabs.Matty
flatpak run dev.karyalabs.Matty
```

Use an isolated test account to avoid replacing a local Flatpak with the
same ID. The second builder invocation must succeed from downloaded
sources with `cargo build --frozen` and no build network grant. Check
that no build script expects additional downloads or paths outside the
vendored GPUI crates. Repeat on each architecture offered.

## Before a submission

- Review sandbox grants against actual usage, especially Secret Service,
  Downloads, network, microphone access via PulseAudio and session bus
  names. Exercise sign-in, restart with saved credentials, sign-out,
  attachment selection and download, notifications, tray and automatic
  Away on Wayland and X11.
- Verify the app ID and domain ownership with the maintainers. Complete
  AppStream screenshots, content rating and release metadata. Run the
  [Flathub linter](https://docs.flathub.org/docs/for-app-authors/linter/)
  on the manifest and built repository. Record build logs and any
  outstanding review requirements.
- Follow the [submission process](https://docs.flathub.org/docs/for-app-authors/submission/).
  After acceptance, review each stable artifact in a separate update PR
  against the listing repository. Preserve listing-specific changes.
  Track store review independently of the desktop release.
