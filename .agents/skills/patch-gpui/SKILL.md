---
name: patch-gpui
description: Add, change or drop one of Matty's patches to GPUI (patches/gpui) or to another vendored crate such as gpui-base, cosmic-text, fontdb, syntect, onig_sys, wgpu-hal or markdown. Use when a bug or a cost is inside GPUI itself, or prepare-gpui.py refuses to run.
---

# Patching GPUI

Matty builds upstream GPUI plus the patches that `patches/gpui/series.json`
lists, in order, checked against a Git tree id. `docs/PINS.md` says what each
one is for. First ask whether the fix belongs in gpuicn or in Matty instead: a
patch has to be carried through every GPUI release.

## GPUI: a new patch

`vendor/gpui` is a Git repository whose **index** holds the patched tree, so
`git diff` there is your change alone.

```sh
python3 scripts/prepare-gpui.py            # start from the pinned tree
# edit vendor/gpui/..., then build and test Matty with it
git -C vendor/gpui diff --full-index > patches/gpui/NN-what-it-does.patch    # the next number
git -C vendor/gpui add -A
git -C vendor/gpui write-tree              # the new "tree"
```

A file you add needs `git -C vendor/gpui add -N <file>` before the diff.

Then in the same commit:

1. `series.json`: the file at the end of `patches`, and the new `tree`.
2. `docs/PINS.md`: a paragraph on what it fixes and when it can be dropped, and
   the number of patches in the table.
3. `python3 scripts/prepare-gpui.py` prints the same tree and changes nothing.

When a pull moves the pin or the patches, the script brings a `vendor/gpui`
without edits along by itself and writes only the files that differ.

If another pull request took your number, renumber yours and put it last in
`series.json`. Move `vendor/gpui` aside and run the script: the tree it calls
unexpected is the new `tree`. Run it again, and raise the number in `docs/PINS.md`.

Run it once more in a fresh clone or with `vendor/gpui` moved aside: the script
applies the series from nothing only when the folder is not there.

Test GPUI itself with
`cargo test -p gpui --features test-support --lib` in `vendor/gpui`.
Cargo rewrites `vendor/gpui/Cargo.lock` for it, and the script then says "GPUI
changed": `git -C vendor/gpui checkout Cargo.lock` puts it back. Matty's CI runs
none of the patched crates' own tests, so say which you ran. Those of the
Windows and macOS text systems only run there (`docs/PINS.md`, patch 47).

## GPUI: changing an old patch

Fold a fix into its patch only if no later one touches the same lines. Otherwise
add a new one: rewriting an early patch means regenerating those after it.

## The other crates

Each has a folder `patches/<crate>/`, applied in name order to the crate from
crates.io at the version in `Cargo.lock`. Its checksum is in `CRATES` in
`scripts/prepare-gpui.py`.

```sh
diff -ruN a b > ...   # or: git init in a copy of vendor/<crate>, edit, git diff
```

Paths in the patch are relative to the crate's root (`a/src/...`). The script
runs outside any repository on purpose: inside Matty's, `git apply` can skip such a
patch without an error.

`vendor/<crate>` is written again when the crate or a patch changes, so edits
made there are lost. Keep them as a patch before running the script.

## When the script refuses

| It says | Do |
| --- | --- |
| `GPUI changed: … has edits in` | Save those edits as a patch, or undo them with the command it prints |
| `GPUI changed: … holds patches that no commit here has` | You staged a patch and then left its branch, or a shallow clone lacks the commit it came from. Save what you need, then move the folder away |
| `Unexpected patched GPUI tree` | `tree` in `series.json` doesn't fit the patches: a patch was changed without it |
| `does not match its pinned checksum` | `Cargo.lock` moved that crate. Check the new version, add its checksum, rebase or drop its patches |

`cargo --locked` failing after a pull usually means the script was not run.
