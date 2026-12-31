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
   installs a prebuilt binary. The job runs on GitHub's machine and never
   holds up the release. It fails when the binary needs a newer glibc than
   the runtime has, because such a build installs and then does not start.
2. After a stable release publishes, `Flatpak repository` runs
   `scripts/flatpak-repo sign` with `MATTY_FLATPAK_GPG_KEY`, then `upload`
   to the R2 bucket `matty-flatpak`. Content-addressed objects go first, so
   a client never sees a summary that names a missing object. The summary
   and its signature go last and together. A client that reads one of each
   in those few seconds refuses the update and gets it at its next try.
   `upload` stops before it changes anything when the address already has
   another signing key.
   Betas don't update the repository.
3. `scripts/flatpak-repo check` downloads the whole release from the public
   address and checks it against the published key. It fails the job when a
   file is missing, the commit is another one or the signature is wrong.

If the job fails, the GitHub release stands and Flatpak users stay on the
version before. Fix the cause and choose **Re-run failed jobs** on that
Release run: every step can be repeated. Do it soon if the upload stopped
between a summary and its signature, because updates fail until then. GitHub keeps the run's
`flatpak-repo` artifact for 90 days.

To take back a bad release, publish a newer one. Don't re-run `Flatpak
repository` in an older release's run: Flatpak refuses a commit older than
the installed one ("Update is older than current version"), so everyone who
has the newer version would get that error at each update.

A pull request that touches the packaging runs
[Flatpak](../.github/workflows/flatpak.yml): it builds, signs with a
throwaway key, installs and starts the newest release on a clean machine.

Each run builds a new repository that holds only the new commit. Clients
update from it without the earlier commit, and the old objects stay in the
bucket. That is about 38 MB more for each release.

The binary's object is about 38 MB (Matty 1.7.0). That is over the 25 MiB
per-file limit of Workers static assets, so the repository is in R2 and not
on the website's Worker.

## One-time setup

- `MATTY_FLATPAK_GPG_KEY` in the `release` environment: an armored,
  passphrase-free signing key. Every installed copy trusts this key, so
  keep a backup. If the key is lost, every user has to remove the remote and
  install again. For that case, delete `karyalabs.flatpakrepo` from the
  bucket, or the upload refuses the new key.
- The R2 bucket `matty-flatpak`, with the custom domain
  `flatpak.karyalabs.dev`.
- `CLOUDFLARE_API_TOKEN` (already used for the web deploy) needs write
  access to R2: **Account › Workers R2 Storage › Edit**.

Make the bucket, the domain and the token's access first, and add the key
last. Until the key is there, the publish job only writes a warning; from
then on it uploads, and fails if it can't. The README gets the install
command after the first upload, so that it never points at an empty
address.

## Test locally

This needs `flatpak`, `flatpak-builder`, `ostree` and `gpg`. The key is
made for the trial and has no passphrase.

```sh
export MATTY_FLATPAK_URL=http://127.0.0.1:8765
home="$(mktemp -d)"
gpg --homedir "$home" --batch --passphrase '' \
  --quick-gen-key "Trial <trial@example.com>" ed25519 sign never
scripts/flatpak-repo build 1.7.0 target/release/matty
MATTY_FLATPAK_GPG_KEY="$(gpg --homedir "$home" --armor --export-secret-keys)" \
  scripts/flatpak-repo sign target/dist/flatpak/repo
python3 -m http.server 8765 --bind 127.0.0.1 --directory target/dist/flatpak &
scripts/flatpak-repo check target/dist/flatpak/repo
flatpak install --user "$MATTY_FLATPAK_URL/dev.karyalabs.Matty.flatpakref"
flatpak run dev.karyalabs.Matty
```

Clean up with `flatpak uninstall --user dev.karyalabs.Matty` and
`flatpak remote-delete --user karyalabs`, or the trial's remote is in the
way of the real one.

## Known gaps

- **Open at login** is not offered: the desktop doesn't read the autostart
  folder inside the sandbox. The fix is the Background portal.
- **Making Matty the `mattermost://` handler** runs `xdg-mime`, which can't
  change the host's defaults from the sandbox. The desktop file still
  registers both schemes. When the official app holds the scheme, browser
  sign-in goes there and Matty can't see that, so choose Matty in the
  desktop's settings, or sign in with a password or token.
- **Files outside Downloads** can only be attached through the file dialog.
  A file copied in the file manager or dropped on the window comes as a path
  that the sandbox can't open.
- **Coming from the .deb, .rpm or AppImage**, you sign in again: the sandbox
  has its own data folder.
