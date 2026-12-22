#!/usr/bin/env node
// Builds the Matty website into site/dist (site/README.md).
//
//   node site/build.mjs [--assets <karyalabs/assets checkout>] [--releases <file>]
//
// Copies public/ into dist/matty, fills in the newest release (version, date, sizes, and the
// file addresses /matty/download/<kind> redirects to), and fetches the screenshots
// from karyalabs/assets at ASSETS_REF, or from a local checkout.
import { cp, mkdir, readdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { canonical, page as guidePage, pages as guidePages } from "./guide.mjs";

const here = dirname(fileURLToPath(import.meta.url));
// The site is karyalabs.dev/matty/, so its files are in dist/matty; only
// _headers, which Cloudflare reads from the root, stays at the top.
const root = join(here, "dist");
const dist = join(root, "matty");
const REPO = "karyalabs/matty";
// The karyalabs/assets commit the screenshots come from. Move it when the
// images under matty/site/ change.
const ASSETS_REF = "fa0271b62492e0b48320fef6f1bbfdb01b2dbdc7";

// Which release file each /matty/download/<kind> serves.
const KINDS = {
  mac: (n) => n.endsWith(".dmg"),
  "mac-zip": (n) => n.endsWith("-macos-universal.zip"),
  windows: (n) => n.endsWith(".msi"),
  "windows-zip": (n) => n.endsWith("-windows-x86_64.zip"),
  deb: (n) => n.endsWith("_amd64.deb"),
  rpm: (n) => n.endsWith(".x86_64.rpm"),
  appimage: (n) => n.endsWith(".AppImage"),
  "linux-tar": (n) => n.endsWith("-linux-x86_64.tar.gz"),
  checksums: (n) => n === "SHA256SUMS",
};

const args = process.argv.slice(2);
const flag = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : null);
// A local copy of the releases API answer, for building without network:
// gh api --paginate 'repos/karyalabs/matty/releases?per_page=100' | jq -s 'add' > releases.json
const localReleases = flag("--releases");
const localAssets = flag("--assets");

async function latestRelease() {
  const list = localReleases ? JSON.parse(await readFile(localReleases, "utf8")) : await fetchReleases();
  // The newest stable release once there is one; betas after it stay on
  // GitHub for the people who follow the beta channel in the app.
  const published = list.filter((r) => !r.draft);
  const release = published.find((r) => !r.prerelease) ?? published[0];
  if (!release) throw new Error("no published release");
  const files = {};
  for (const [kind, test] of Object.entries(KINDS)) {
    const asset = release.assets.find((a) => test(a.name));
    if (!asset) throw new Error(`${release.tag_name} has no file for ${kind}`);
    files[kind] = { name: asset.name, url: asset.browser_download_url, size: asset.size };
  }
  return {
    tag: release.tag_name,
    version: release.tag_name.replace(/^v/, ""),
    published: release.published_at,
    prerelease: release.prerelease,
    files,
  };
}

async function fetchReleases() {
  const headers = { Accept: "application/vnd.github+json", "User-Agent": "matty-site-build" };
  if (process.env.GITHUB_TOKEN) headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
  // A long run of prereleases can push stable off the first page.
  const releases = [];
  const perPage = 30;
  for (let page = 1; ; page++) {
    const url = `https://api.github.com/repos/${REPO}/releases?per_page=${perPage}&page=${page}`;
    const res = await fetch(url, { headers });
    if (!res.ok) throw new Error(`GitHub releases: ${res.status} ${await res.text()}`);
    const batch = await res.json();
    releases.push(...batch);
    if (batch.length < perPage || batch.some((r) => !r.draft && !r.prerelease)) return releases;
  }
}

async function image(name) {
  if (localAssets) return readFile(join(localAssets, "matty/site", name));
  const url = `https://raw.githubusercontent.com/karyalabs/assets/${ASSETS_REF}/matty/site/${name}`;
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: ${res.status}`);
  return Buffer.from(await res.arrayBuffer());
}

const mb = (bytes) => `${Math.round(bytes / 1e6)} MB`;
const date = (iso) =>
  new Date(iso).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });

await rm(root, { recursive: true, force: true });
await cp(join(here, "public"), dist, { recursive: true });
await rename(join(dist, "_headers"), join(root, "_headers"));

const release = await latestRelease();
await writeFile(join(dist, "release.json"), JSON.stringify(release, null, 2) + "\n");

const lockup = (await readFile(join(here, "public/karya-lockup.svg"), "utf8"))
  .replace(/^<svg /, '<svg role="img" aria-hidden="true" ');
function releaseStatus({ version, prerelease }) {
  if (!prerelease) return "Ready for daily use, on every platform.";
  const stage = version.split("-")[1]?.split(".")[0];
  if (stage === "rc") return "This is a release candidate for final testing.";
  if (stage === "alpha") return "This is an early alpha build for testing.";
  if (stage === "beta") return "This is a beta build for testing.";
  return "This is a prerelease build for testing.";
}

const values = {
  VERSION: release.version,
  TAG: release.tag,
  DATE: date(release.published),
  BUILD: release.version + "-" + Date.now().toString(36),
  KARYA_LOCKUP: lockup.trim(),
  // The way back to karyalabs.dev, first in every page's header.
  MAKER: '<a class="maker" href="https://karyalabs.dev/" aria-label="Karya Labs home"><svg viewBox="0 0 48 48" aria-hidden="true"><path fill="currentColor" d="M8.5 41V2.66h5.72v23.81l12.91-14.2h7.24L23.13 24.37 34.8 41h-6.59l-8.91-13.07-5.08 5.4V41Z"/><rect x="37.7" y="34.54" width="6.46" height="6.46" fill="currentColor"/></svg></a>',
  STATUS: releaseStatus(release),
  CADENCE: "Choose stable or beta updates in Settings.",
  BREW: release.prerelease
    ? "Homebrew cask <code>karyalabs/tap/matty</code> arrives with the first stable release."
    : "Or with Homebrew: <code>brew install --cask karyalabs/tap/matty</code>",
};
for (const [kind, file] of Object.entries(release.files)) values[`SIZE_${kind}`] = mb(file.size);

// The user guide, site/guide/*.md, as /matty/guide/<page>/.
const guide = await guidePages(join(here, "guide"));
const htmlFiles = (await readdir(dist)).filter((name) => name.endsWith(".html"));
for (const entry of guide) {
  const file = join("guide", entry.slug, "index.html");
  await mkdir(join(dist, "guide", entry.slug), { recursive: true });
  await writeFile(join(dist, file), guidePage(entry, guide));
  htmlFiles.push(file);
}

// Only the landing page and rendered guides belong in the public sitemap.
const urls = ["https://karyalabs.dev/matty/", ...guide.map(canonical)];
await writeFile(join(dist, "sitemap.xml"), `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${urls.map((url) => `  <url>
    <loc>${url}</loc>
  </url>`).join("\n")}
</urlset>
`);

const images = new Set(["og.png"]);
for (const name of htmlFiles) {
  let html = await readFile(join(dist, name), "utf8");
  html = html.replace(/\{\{(\w+)\}\}/g, (all, key) => {
    if (!(key in values)) throw new Error(`${name}: nothing fills ${all}`);
    return values[key];
  });
  for (const m of html.matchAll(/\/img\/([\w.-]+\.(?:webp|png))/g)) images.add(m[1]);
  await writeFile(join(dist, name), html);
}

await mkdir(join(dist, "img"), { recursive: true });
for (const name of images) {
  const target = name === "og.png" ? join(dist, name) : join(dist, "img", name);
  await writeFile(target, await image(name));
}
console.log(`Built site/dist for ${release.tag} with ${guide.length} guide pages and ${images.size} images`);
