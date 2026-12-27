# The design system doc

[Matty design system](https://claude.ai/artifact/3rEY4GgvpjUkQK4MU8zghw) is
the design reference for the whole product: colors, type, spacing, icons and
components, then every desktop screen (light and dark) and every phone screen,
in sections. It is private to its owner. It is built from this repository by
`scripts/design-doc/`, so fix it here, not in the doc.

The screens themselves, as designs that can be edited, are on a design canvas:
[Matty screens, editable](https://claude.ai/artifact/RNwt6WycZMrAJQoWE3ohtG).
It has a page for each section and an artboard for each screen, made of real
text, icons and boxes that use the doc's colors, with a light and dark switch.
The doc has the pictures and the rules, the canvas has the designs: a change
to a screen goes to both.

## When to update it

In the same piece of work as any change a user can see. A new screen, dialog,
menu or state gets a new line; a removed one loses its line.

| What changed | What to do |
| --- | --- |
| A desktop screen | Change its line in `desktop.screens` if needed, take the picture and the artboard again |
| A phone screen | Take it in the simulator, upload it to the doc, list it in `phone.json`, and make its artboard again |
| A color, size or font | Build. A new color needs its use described in `tokens.json` |
| A component's look | Change its example in `components/` |
| A design rule | Change `docs/DESIGN.md` or `docs/mobile.md`; the doc quotes them |

## How to update it

1. Take the pictures of the screens that changed. This runs on Linux only, on
   displays of its own, with Matty's made-up data and no usage count. It needs
   `xvfb xdotool imagemagick webp mesa-vulkan-drivers`.

   ```sh
   cargo build -p matty   # or MATTY_BIN=<the matty-linux-x86_64 CI artifact>
   scripts/design-doc/capture shots --only main msg-menu
   ```

   Without `--only` it takes every screen, which is slow. To build without
   retaking the rest, first download the doc's `project/assets/Desktop/`
   pictures into `shots`.
2. Look at every new picture. A click that missed leaves an ordinary window
   behind, not an error.
3. Build the doc, with a checkout of `karyalabs/gpui-icons` next to this one:

   ```sh
   scripts/design-doc/build out --shots shots
   ```

4. Send `out/project` to the doc (artifact
   `17121046-277d-473f-8683-56098c36e87a`): the new pictures and every file
   that is not a picture, with `design-system.json` last. Keep the live
   `design-system.json`'s `createdOnFiles`. Remove the files of removed
   screens. The commit the doc matches is in its `lastChange`.

## The editable screens

### Desktop screens

The desktop artboards are not drawn by hand. A Matty built with
`scripts/design-doc/export.patch` writes what it lays out and paints, frame by
frame, and the tools below turn the last frame into an artboard. The patch is
for this only and never ships: it is not in `patches/gpui`.

1. Build Matty with the export, and take the screens that changed:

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
   each screen, and `DS` is the canvas's `project/ds/matty` folder:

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

4. Send the artboards, the pictures they name (`project/pictures/`), and the
   two JSON files to the canvas (artifact
   `c56bc4c2-c701-4bfc-911a-1e2a4ee614ed`). **An artboard someone edited by
   hand is not overwritten without asking them.** It is one whose live hash is
   not the one in the live `exported.json`.

### Phone screens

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
4. Send the changed artboards and the pictures they name to the canvas, as
   above. For a new screen, add its place to `canvas.json`, or give `canvas`
   the list of all of them with `--phone`.

The status bar and the keyboard belong to the phone, not the app, so `artboard`
draws them itself. A text style it has not met keeps the app's letter spacing,
which can come out a little wide or narrow in a browser: add it to `SPACING`.
The splash screen is drawn by hand, because it is gone before anything can be
read.

## Phone pictures

They come from the iPhone simulator with the demo workspace, and are stored as
uploads in the doc: one sheet holds several screens. `phone.json` lists the
sheets, and where on its sheet each screen is. A new picture can be a sheet of
its own, dark on the left and light on the right. A section taller than seven
rows is cut off, so split it, and give the later parts the first one's name as
`page`: they share its page on the canvas.

## What is missing

The doc's own "What is missing" page (`pages/What-is-missing.md`) lists the
screens that cannot be taken this way yet. Keep it honest.
