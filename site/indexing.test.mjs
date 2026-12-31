// What the site tells search engines (the hub's INDEXING.md, in
// karyalabs/karyalabs.dev, has the reasons): the stats page and the 404 page
// ask to stay out, every other page names its own address as canonical, and
// the sitemap lists only pages that can be indexed.
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const here = import.meta.dirname;
const head = (file) => readFileSync(file, "utf8").split("</head>")[0];
// Any robots or googlebot meta tag, whatever the order of its attributes.
const robots = (file) => head(file).match(/<meta\b[^>]*\bname="(?:robots|googlebot)"[^>]*>/i)?.[0].match(/\bcontent="([^"]*)"/i)?.[1];
const canonical = (file) => head(file).match(/<link rel="canonical" href="([^"]*)"/)?.[1];

const NOINDEX = ["404.html", "stats.html"];
const CANONICAL = { "index.html": "https://karyalabs.dev/matty/", "privacy.html": "https://karyalabs.dev/matty/privacy" };

test("only the stats and 404 pages are noindex", () => {
  const pages = readdirSync(join(here, "public")).filter((name) => name.endsWith(".html"));
  assert.deepEqual(pages.sort(), [...NOINDEX, ...Object.keys(CANONICAL)].sort(), "a new page: decide whether it is indexed");
  for (const name of NOINDEX) {
    assert.equal(robots(join(here, "public", name)), "noindex", name);
    assert.equal(canonical(join(here, "public", name)), undefined, `${name} is noindex, so it names no canonical`);
  }
  for (const [name, url] of Object.entries(CANONICAL)) {
    assert.equal(robots(join(here, "public", name)), undefined, name);
    assert.equal(canonical(join(here, "public", name)), url, name);
  }
});

// After `node site/build.mjs`, as in CI.
test("the sitemap lists only indexable pages that name themselves", { skip: !existsSync(join(here, "dist/matty/sitemap.xml")) }, () => {
  const dist = join(here, "dist/matty");
  const locs = [...readFileSync(join(dist, "sitemap.xml"), "utf8").matchAll(/<loc>([^<]*)<\/loc>/g)].map((m) => m[1]);
  assert.ok(locs.includes("https://karyalabs.dev/matty/"));
  assert.ok(locs.length > 5, "the guide pages are listed");
  for (const loc of locs) {
    assert.match(loc, /^https:\/\/karyalabs\.dev\/matty\/([a-z0-9-]+\/)*$/);
    const file = join(dist, loc.slice("https://karyalabs.dev/matty/".length), "index.html");
    assert.ok(existsSync(file), `${loc} has no page`);
    assert.equal(robots(file), undefined, loc);
    assert.equal(canonical(file), loc);
  }
});
