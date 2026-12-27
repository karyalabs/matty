# The design system document

[Matty design system](https://claude.ai/artifact/RNwt6WycZMrAJQoWE3ohtG) is
the one design reference for the whole product. It is a design canvas, private
to its owner, and everything in it can be edited: real text, icons and boxes
that use Matty's tokens, with a light and a dark side. Its pages are:

- **Start here, Rules in full, Foundations, Components**: the design system.
  `scripts/design-doc/build` writes these from this repository, so fix them
  here, not in the document.
- **Desktop** and **Phone** pages: every screen, a page for each section. They
  are exported from the running apps.

To take a copy, open Share, Export, Entire project. That is a zip with every
artboard as a web page of its own; `design-contents.dc.html` links to them all.

## When to update it

In the same piece of work as any change a user can see. A new screen, dialog,
menu or state gets a new line; a removed one loses its line.

| What changed | What to do |
| --- | --- |
| A desktop screen | Change its line in `desktop.screens` if needed and make its artboard again |
| A phone screen | Take it in the simulator and make its artboard again |
| A color, size or font | Build. A new color needs its use described in `tokens.json` |
| A component's look | Change its example in `components/`, then build |
| A design rule | Change `docs/DESIGN.md`, `docs/mobile.md` or `pages/`, then build |

## The design system pages

1. Download the live `project/canvas.json` and `project/exported.json` into one
   folder, and make the artboards. This needs Playwright for Node and a
   checkout of `karyalabs/gpui-icons` next to this one:

   ```sh
   scripts/design-doc/build out --canvas canvas.json
   ```

2. Look at `out/pictures`: every artboard, light and dark.
3. Place them. `--commit` notes which Matty the whole document matches, so give
   it only when the screens are up to date as well:

   ```sh
   scripts/design-doc/canvas canvas.json --design out --commit "$(git rev-parse HEAD)"
   ```

4. Send the changed `design-*.dc.html`, `ds/matty` if a token changed, and the
   two JSON files to `project/` in the document (artifact
   `c56bc4c2-c701-4bfc-911a-1e2a4ee614ed`).

The contents list every screen in `canvas.json`. After adding or removing one,
place the screens first (below), then build and place the design system again.

## Desktop screens

The desktop artboards are not drawn by hand. A Matty built with
`scripts/design-doc/export.patch` writes what it lays out and paints, frame by
frame, and the tools below turn the last frame into an artboard. The patch is
for this only and never ships: it is not in `patches/gpui`.

1. Build Matty with the export, and take the screens that changed. This runs on
   Linux only, on displays of its own, with Matty's made-up data and no usage
   count. It needs `xvfb xdotool imagemagick webp mesa-vulkan-drivers`:

   ```sh
   python3 scripts/prepare-gpui.py
   patch -d vendor/gpui -p1 < scripts/design-doc/export.patch
   cargo build -p matty
   scripts/design-doc/capture shots --slow 2.5 --displays 2 --only main msg-menu
   ```

   Next to each picture is now the frame (`main-light.json`), and
   `shots/pictures` has the images in them. This build is slow, so without
   `--slow` a screen can be caught before its last step. To get the normal
   GPUI back, `patch -R` the same way.
2. Turn the frames into artboards. `editable` needs the light and dark frame of
   each screen, and `DS` is the document's `project/ds/matty` folder:

   ```sh
   scripts/design-doc/editable shots raw --tokens DS/tokens.json --only main msg-menu
   mkdir -p raw/pictures
   for f in shots/pictures/*.png; do cwebp -quiet -q 88 "$f" -o "raw/pictures/$(basename "$f" .png).webp"; done
   node scripts/design-doc/settle.js raw artboards DS main msg-menu
   ```

   `settle.js` needs Playwright. It moves what a browser lays out elsewhere
   than the app, and prints how many elements are still `off`, which should be
   0. It saves a light and a dark picture of each artboard: compare them with
   those in `shots`.
3. Place them: download the live `project/canvas.json` and
   `project/exported.json` into one folder, then

   ```sh
   scripts/design-doc/canvas canvas.json --sent artboards
   ```

4. Look at every new artboard, then send them, the pictures they name
   (`project/pictures/`) and the two JSON files to the document. **An artboard
   someone edited by hand is not overwritten without asking them.** It is one
   whose live hash is not the one in the live `exported.json`.

## Phone screens

These are made the same way, from the app in the iPhone simulator, with the
tools in `scripts/design-doc/phone/`. They need a Mac with Xcode, Flutter,
Chrome and ImageMagick.

1. Build Matty with the export and start it in the booted simulator. The
   artboards are 402 by 874, which is an iPhone 18 Pro:

   ```sh
   scripts/design-doc/phone/take --install
   ```

   It copies `export.dart` into the app for that build only, and takes it out
   again. Don't commit it there.
2. Take each screen that changed, by the steps that lead to it. It saves the
   frame and a picture of it, light and dark. `--keyboard` adds the same screen
   with its text field in use, and `--show` prints what is on screen, which is
   what steps can name:

   ```sh
   scripts/design-doc/phone/take --show
   scripts/design-doc/phone/take shots phone-tabs-home Home --keyboard --steps "home; tap:Home"
   ```

   The name is `phone-<page>-<title>`. The demo workspace has most screens. The
   ones for team admins, forms, scheduled messages and the like need a server,
   which must hold made-up data only.
3. Turn them into artboards and compare them with the app:

   ```sh
   scripts/design-doc/phone/artboard shots artboards --tokens DS/tokens.json
   scripts/design-doc/phone/compare shots artboards DS
   ```

   `artboard` prints what it does not know how to draw, which should be
   nothing. `compare` puts both side by side and measures how far apart they
   are. A wrong icon is too small to show in that number, so look at the pairs.
4. Send the changed artboards and the pictures they name to the
   document, as above. For a new screen, add its place to `canvas.json`, or give
   `canvas` the list of all of them with `--phone`. `--sent` works here too.

The status bar and the keyboard belong to the phone, not the app, so `artboard`
draws them itself. A text style it has not met keeps the app's letter spacing,
which can come out a little wide or narrow in a browser: add it to `SPACING`.
The splash screen is drawn by hand, because it is gone before anything can be
read.

## Room

A canvas holds 40 pages and 512 files, and `canvas` stops before that. Small
phone sections share a page: one page of `phone.json` `holds` the others. When
files run short, put the small images of `project/pictures/` into the artboards
that use them.

## What is missing

The document's "What is missing" (`pages/What-is-missing.md`) lists the screens
that cannot be made this way yet. Keep it honest.
