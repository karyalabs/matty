---
name: open-pr
description: Get a finished Matty change ready for review - checks, screenshots, design system document, changelog, pull request body. Use before opening or updating a pull request in this repository.
---

# Opening a pull request

1. **Checks.** The block in `AGENTS.md` once, on the final code, and what its
   second table asks for the files you touched.
2. **Changelog.** What users notice, under `## [Unreleased]` in `CHANGELOG.md`,
   as the last line under its heading (Added, Changed, Fixed or Removed).
   Name outside contributors as `@handle`. If a release went out while the
   branch was open, check that your line is not in the released section now: git
   merges it there without a conflict.
3. **Push a branch and open a draft**, one task each, body from
   `.github/pull_request_template.md`, with the task's number.
4. **Pictures**, if anything visible changed: the same view before and after at
   the same size (skill `run-matty`), dark too if colors changed, a video or GIF
   for motion, then

   ```sh
   scripts/pr-screenshots.py <PR> --pair "Sidebar, light" before.png after.png
   ```

   with one `--pair` for each view and theme. They go to the pull request's
   Artifacts tab; link `https://github.com/karyalabs/matty/pull/<PR>/artifacts`
   under Screenshots. The same `--name` adds a version. Never push them to
   `karyalabs/assets`. Until they are up, the pull request stays a draft. With
   nothing to see, write "Not applicable: <reason>".
5. **The design system document**, if anything visible changed in the desktop or
   phone app: both the catalogue in `scripts/design-doc/` and the screen's
   editable design in the document (`docs/design-doc.md`). The document is
   private to its owner. Without access, do the catalogue and say in the pull
   request which screens are still to be made again.
6. **How it was tested**: the commands and what they printed, the platforms
   tried, and the ones that were not.

`check` is the only required check: about 4 minutes on Karya's machines, longer
for a fork. There is no merge queue and no need to update the branch first.
Merging is the maintainer's call.
