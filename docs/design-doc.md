# The design system doc

[Matty design system](https://claude.ai/artifact/3rEY4GgvpjUkQK4MU8zghw) is
the design reference for the whole product: colors, type, spacing, icons and
components, then every desktop screen (light and dark) and every phone screen,
in sections. It is private to its owner. It is built from this repository by
`scripts/design-doc/`, so fix it here, not in the doc.

## When to update it

In the same piece of work as any change a user can see. A new screen, dialog,
menu or state gets a new line; a removed one loses its line.

| What changed | What to do |
| --- | --- |
| A desktop screen | Change its line in `desktop.screens` if needed, take the picture again |
| A phone screen | Take it in the simulator, upload it to the doc, list it in `phone.json` |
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

## Phone pictures

They come from the iPhone simulator with the demo workspace, and are stored as
uploads in the doc: one sheet holds several screens. `phone.json` lists the
sheets, and where on its sheet each screen is. A new picture can be a sheet of
its own.

## What is missing

The doc's own "What is missing" page (`pages/What-is-missing.md`) lists the
screens that cannot be taken this way yet. Keep it honest.
