# karyalabs.dev/matty

The Matty website: a static page with the download buttons, served by a
Cloudflare Worker on the `karyalabs.dev` zone at <https://karyalabs.dev/matty/>.
The web app is at `/matty/app/`, from its own Worker (`crates/matty-web`,
[docs/web.md](../docs/web.md)); that route is more specific, so it wins. The
old address, `matty.karyalabs.dev`, redirects every path to the same one under
`karyalabs.dev/matty`.

| Path | What |
| --- | --- |
| `public/` | The pages, styles, script and fonts. `{{NAME}}` placeholders are filled by the build. |
| `build.mjs` | Writes `dist/`: copies `public/` into `dist/matty/`, renders the guide, fills in the newest release, and fetches the screenshots. |
| `guide/` | The user guide, one Markdown page per area, served at `/matty/guide/<page>/`. `guide.mjs` renders it; its Markdown subset is in that file's header, and the build fails on anything outside it or a link to a guide page that doesn't exist. Update the guide in the same pull request as a change people would look up. The live site shows the latest release's guide, so the update goes out with the release that has the change. |
| `worker.js` | Answers what no file matches: `/matty/download/<kind>`, `/matty/api/downloads`, the Product Hunt badge, the 404 page and the old host's redirect, plus the download counter. |
| `wrangler.jsonc` | The Worker and its routes. |

Each guide needs a short navigation `title`, a standalone `pageTitle`, a
`description` and an `order`. The build uses the same paths for navigation,
canonical links and `/matty/sitemap.xml`. The sitemap lists the landing page
and all guides. The hub references it from the main sitemap index.

Every link in `public/` is absolute under `/matty/`.

## Downloads and privacy

`/matty/download/<kind>` redirects to the corresponding file from the latest stable
release on GitHub (`mac`, `mac-zip`, `windows`, `windows-zip`, `deb`, `rpm`, `appimage`,
`linux-tar`, `checksums`). The build writes the addresses into
`release.json`, so the Worker never calls GitHub at request time.

By default each GET of `/matty/download/<kind>` adds one to a row in the `DownloadCounter`
Durable Object (SQLite): day, kind, version, and whether the User-Agent
looked automated. Nothing else about the request is read or stored.
`/matty/api/downloads` returns the rows, and `/matty/stats#downloads` draws them, with
the sum of GitHub's per-file counters in a line below. GitHub's counters alone overstate real use: every file of
every release gets about one automated download soon after publishing.

Open /matty/#exclude-me to skip the site counter on this browser. This sets
one local preference and adds `?count=0` to download links. Open /matty/#include-me
to reset it. Storage-disabled browsers honor the fragment on the current page.
GitHub and Cloudflare keep their own counts.

`POST /matty/api/ping` is the app's anonymous usage count
([docs/usage-count.md](../docs/usage-count.md)). It adds the query's flags to
one row per day, platform, version and signed-in in the `UsageCounter`
Durable Object and reads nothing else about the request, except that one from
a browser asking not to be tracked (`Sec-GPC: 1` or `DNT: 1`) isn't added; a
query the app wouldn't send gets 400. `/matty/api/usage` returns the rows, and
`/matty/stats#usage` shows them.

`POST /matty/api/open?page=app` (or `demo`) adds one opening of the web app
or the demo to that day's total, from the page itself
(`crates/matty-web/web/index.html`), with the same exception. `/matty/api/opens`
returns the rows, and `/matty/stats#web` shows them.

`/matty/badge/product-hunt-light.svg` and `-dark.svg` are Product Hunt's own
badge for the launch, fetched by the Worker and kept for five minutes, so the
vote count stays current and browsers never contact Product Hunt.

`/matty/stats` is one line chart for all three counts. The tiles pick the count,
and the toggles pick the running total or each day, one line or one per platform
or version, and the time range (`public/stats.js`).

The 3D blocks on the landing page are shared by the Karya Labs sites and come
from `karyalabs.dev/stage/1/stage.js` (`karyalabs/karyalabs.dev`, `src/stage/`,
which documents the `data-stage` attributes). `main.js` loads them when the page
is idle, and never with reduced motion. A local build has no such file, so the
page shows its still version there.

The site has no cookies, no analytics and no third-party requests (`/matty/stats`
also reads the public GitHub releases API from the browser).

## Screenshots

Images live in [karyalabs/assets](https://github.com/karyalabs/assets) under
`matty/site/` (never in this repository): WebP at 1200 and 2400 px wide for
each feature, light and dark, plus `og.png` (1200 × 630). They come from the
preview fixtures, so every name and message in them is made up. To change
one, push the new file to assets and move `ASSETS_REF` in `build.mjs`.

## The speed numbers

The speed section replays the measured times at their real length. Its numbers
are in `public/index.html`; karyalabs.dev shows the same ones (its
`src/components/play/Race.astro`), so change both together. The other projects'
colours in "More from Karya Labs" are the `field` colours in that repository's
`projects.toml`.

## Build and run locally

```sh
gh api repos/karyalabs/matty/releases/latest > /tmp/release.json
node site/build.mjs --release /tmp/release.json [--assets ../assets]
cd site && npx wrangler@4 dev   # http://localhost:8787/matty/
```

Without `--release` the build calls the GitHub API (with `GITHUB_TOKEN` when
set); without `--assets` it downloads the images.

## Deploy

`.github/workflows/site.yml` builds and deploys from master when `site/`
changes, after every release (so the version and links move), and by hand
(Actions → Site → Run workflow). It uses `CLOUDFLARE_API_TOKEN` and
`CLOUDFLARE_ACCOUNT_ID` from the `release` environment.

The route `karyalabs.dev/matty*` uses the zone's proxied record for the bare
domain. Deploy the web app first when its routes change, since Cloudflare
gives a route to one Worker at a time. The old `matty.karyalabs.dev/*` route
keeps its proxied DNS record (`AAAA matty 100::`) so the redirect answers.
