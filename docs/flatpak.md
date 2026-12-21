# Flatpak

Matty publishes its own Flatpak repository at
<https://flatpak.karyalabs.dev/repo/>, separate from Flathub
([flathub.md](flathub.md)). The app ID is `dev.karyalabs.Matty` and the
branch is `stable`. To install it, run:

```sh
flatpak install --user https://flatpak.karyalabs.dev/dev.karyalabs.Matty.flatpakref
```

The `.flatpakref` file adds the remote `karyalabs` with its signing key and
gets the runtime from Flathub. `flatpak update` then follows each stable
release.

## How a release reaches the repository

1. The [Release](../.github/workflows/release.yml) workflow's
   `flatpak x86_64` job runs on every Release run, dry runs included. It
   takes the binary from the Linux tarball and runs
   `scripts/flatpak-repo build`. The packaging is the
   [manifest](../packaging/linux/flatpak/dev.karyalabs.Matty.yml) that
   installs a prebuilt binary. The job fails when the binary needs a newer
   glibc than the runtime has, because such a build installs and then does
   not start.
2. After a stable release publishes, `Flatpak repository` signs the commit
   and summary with `MATTY_FLATPAK_GPG_KEY` and uploads the files to the R2
   bucket `matty-flatpak`. Content-addressed objects go first, so a client
   never sees a summary that names a missing object. Betas don't update the
   repository.

Each run builds a new repository that holds only the new commit. Clients
update from it without the earlier commit, and the old objects stay in the
bucket.

The binary's object is about 26 MB. That is over the 25 MiB per-file limit
of Workers static assets, so the repository is in R2 and not on the
website's Worker.

## One-time setup

- `MATTY_FLATPAK_GPG_KEY` in the `release` environment: an armored,
  passphrase-free signing key. Every installed copy trusts this key, so
  keep a backup. If the key changes, every user has to add the remote
  again.
- The R2 bucket `matty-flatpak`, with the custom domain
  `flatpak.karyalabs.dev`.
- `CLOUDFLARE_API_TOKEN` (already used for the web deploy) needs write
  access to R2.

Until all three are in place, the publish job only writes a warning.

## Test locally

```sh
scripts/flatpak-repo build 1.0.0 target/release/matty
MATTY_FLATPAK_GPG_KEY="$(gpg --armor --export-secret-keys KEY)" \
  scripts/flatpak-repo sign target/dist/flatpak/repo
(cd target/dist/flatpak && python3 -m http.server 8765) &
sed 's|https://flatpak.karyalabs.dev/repo/|http://127.0.0.1:8765/repo/|' \
  target/dist/flatpak/dev.karyalabs.Matty.flatpakref >/tmp/test.flatpakref
flatpak install --user /tmp/test.flatpakref
flatpak run dev.karyalabs.Matty
```

## Known gaps

- **Open at login** writes `~/.config/autostart` on the host. In the
  sandbox, that is the app's own config folder, so the setting has no
  effect. The fix is the Background portal.
- **Making Matty the `mattermost://` handler** runs `xdg-mime`, which can't
  change the host's defaults from the sandbox. The desktop file still
  registers both schemes.
