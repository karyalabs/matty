// Requests no file in dist/ matches (wrangler.jsonc). The site is
// karyalabs.dev/matty/, and its old address, matty.karyalabs.dev, sends every
// path to the same one there. /matty/download/<kind> sends
// you to that file of the newest release on GitHub; the build wrote their
// addresses into release.json. Each download adds one to a counter for that
// day, file kind, version and whether the request looked automated, judged
// from the browser's name (User-Agent). Nothing about the person (address,
// browser, referrer) is kept.
// /matty/api/ping is the app's anonymous usage count (UsageCounter below),
// and /matty/api/open counts openings of the web app and the demo.
import { DurableObject } from "cloudflare:workers";

// Link previews, crawlers and scripts. They still get the file; they are
// counted apart so the numbers show people.
const AUTOMATED = /bot|crawl|spider|slurp|preview|scan|fetch|curl|wget|python|go-http|java|okhttp|headless|httpclient|axios|node|ruby|perl|libwww/i;

export class DownloadCounter extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(`CREATE TABLE IF NOT EXISTS downloads (
        day TEXT NOT NULL, kind TEXT NOT NULL, version TEXT NOT NULL, automated INTEGER NOT NULL,
        count INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (day, kind, version, automated))`);
    });
  }

  add(day, kind, version, automated) {
    this.ctx.storage.sql.exec(
      `INSERT INTO downloads (day, kind, version, automated, count) VALUES (?, ?, ?, ?, 1)
       ON CONFLICT (day, kind, version, automated) DO UPDATE SET count = count + 1`,
      day, kind, version, automated ? 1 : 0,
    );
  }

  rows() {
    return this.ctx.storage.sql
      .exec("SELECT day, kind, version, automated, count FROM downloads ORDER BY day")
      .toArray();
  }
}

const counter = (env) => env.DOWNLOADS.get(env.DOWNLOADS.idFromName("all"));

// The app's anonymous usage count (docs/usage-count.md). Once a UTC day a
// running Matty posts its version, platform, whether a server is signed in,
// and whether this is its first count ever, this week or this month. It
// sends no identifier, so the counter keeps only per-day totals: summing
// `daily` gives daily active installs, `weekly` over a week the weekly
// ones, `monthly` over a month the monthly ones, `new` the new installs.
// As for downloads, nothing about who sent it (address, browser) is read.
export class UsageCounter extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(`CREATE TABLE IF NOT EXISTS usage (
        day TEXT NOT NULL, os TEXT NOT NULL, version TEXT NOT NULL, signed_in INTEGER NOT NULL,
        daily INTEGER NOT NULL DEFAULT 0, new INTEGER NOT NULL DEFAULT 0,
        weekly INTEGER NOT NULL DEFAULT 0, monthly INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (day, os, version, signed_in))`);
      this.ctx.storage.sql.exec(`CREATE TABLE IF NOT EXISTS opens (
        day TEXT NOT NULL, page TEXT NOT NULL, automated INTEGER NOT NULL,
        count INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (day, page, automated))`);
      leaveOutTestRuns(this.ctx.storage.sql);
    });
  }

  add(day, ping) {
    this.ctx.storage.sql.exec(
      `INSERT INTO usage (day, os, version, signed_in, daily, new, weekly, monthly)
       VALUES (?, ?, ?, ?, 1, ?, ?, ?)
       ON CONFLICT (day, os, version, signed_in) DO UPDATE SET daily = daily + 1,
         new = new + excluded.new, weekly = weekly + excluded.weekly, monthly = monthly + excluded.monthly`,
      day, ping.os, ping.version, ping.signed_in, ping.new, ping.week, ping.month,
    );
  }

  rows() {
    return this.ctx.storage.sql
      .exec("SELECT day, os, version, signed_in, daily, new, weekly, monthly FROM usage ORDER BY day")
      .toArray();
  }

  // Each opening of the web app or the demo, not each person.
  addOpen(day, page, automated) {
    this.ctx.storage.sql.exec(
      `INSERT INTO opens (day, page, automated, count) VALUES (?, ?, ?, 1)
       ON CONFLICT (day, page, automated) DO UPDATE SET count = count + 1`,
      day, page, automated ? 1 : 0,
    );
  }

  opens() {
    return this.ctx.storage.sql
      .exec("SELECT day, page, automated, count FROM opens ORDER BY day")
      .toArray();
  }
}

// On 2026-12-25 about 124 of the 129 counts from Linux 1.3.0 were our own
// test runs, told apart by when and from where they came in Cloudflare's
// request log (#2514). `new` is the most that can have been real. The row as
// it was counted stays in `usage_counted`. Only that exact row is changed, so
// running this again does nothing.
function leaveOutTestRuns(sql) {
  const row = `day = '2026-12-25' AND os = 'linux' AND version = '1.3.0' AND signed_in = 1
    AND daily = 129 AND new = 88 AND weekly = 127 AND monthly = 127`;
  sql.exec(`CREATE TABLE IF NOT EXISTS usage_counted (
    day TEXT NOT NULL, os TEXT NOT NULL, version TEXT NOT NULL, signed_in INTEGER NOT NULL,
    daily INTEGER NOT NULL, new INTEGER NOT NULL, weekly INTEGER NOT NULL, monthly INTEGER NOT NULL,
    PRIMARY KEY (day, os, version, signed_in))`);
  sql.exec(`INSERT OR IGNORE INTO usage_counted
    SELECT day, os, version, signed_in, daily, new, weekly, monthly FROM usage WHERE ${row}`);
  sql.exec(`UPDATE usage SET daily = 5, new = 3, weekly = 3, monthly = 3 WHERE ${row}`);
}

const usage = (env) => env.USAGE.get(env.USAGE.idFromName("all"));

const OSES = new Set(["macos", "windows", "linux", "web", "ios"]);
const VERSION = /^\d{1,4}\.\d{1,4}\.\d{1,4}(-[0-9A-Za-z.]{1,24})?$/;

// The app's query, or null when it isn't one the app sends.
export function parsePing(params) {
  const os = params.get("os");
  const version = params.get("v");
  if (!OSES.has(os) || !VERSION.test(version || "")) return null;
  const flag = (name) => (params.get(name) === "1" ? 1 : 0);
  return { os, version, signed_in: flag("signed_in"), new: flag("new"), week: flag("week"), month: flag("month") };
}

// The browser asks sites not to track (Global Privacy Control, or the older
// Do Not Track). The web app then sends no count; one from a version before
// it knew to is dropped here.
const declines = (headers) => headers.get("Sec-GPC") === "1" || headers.get("DNT") === "1";

// Any page may post the count (a Matty web build can be hosted anywhere),
// and none may read anything back.
const OPEN = { "Access-Control-Allow-Origin": "*", "Cache-Control": "no-store" };

// Adds one to today's openings of `page`, unless the browser asks not to be
// tracked. Automated ones are kept apart, as for downloads.
const PAGES = new Set(["app", "demo"]);
function countOpen(request, url, env, ctx) {
  if (request.method !== "POST") return new Response(null, { status: 405, headers: { ...OPEN, Allow: "POST" } });
  const page = url.searchParams.get("page");
  if (!PAGES.has(page)) return new Response(null, { status: 400, headers: OPEN });
  if (!declines(request.headers)) {
    const automated = AUTOMATED.test(request.headers.get("User-Agent") || "bot");
    ctx.waitUntil(usage(env).addOpen(new Date().toISOString().slice(0, 10), page, automated));
  }
  return new Response(null, { status: 204, headers: OPEN });
}

// The "Featured on Product Hunt" badge, fetched from here so a visitor's
// browser never contacts Product Hunt; nothing about the visit is passed on.
// Its vote count is live, so it is kept for five minutes. When Product Hunt
// doesn't answer, the last good badge stands in.
const BADGE = "https://api.producthunt.com/widgets/embed-image/v1/featured.svg?post_id=1375017&theme=";
const BADGE_HEADERS = {
  "Content-Type": "image/svg+xml",
  "Cache-Control": "public, max-age=300",
  "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'; sandbox",
  "X-Content-Type-Options": "nosniff",
};

async function productHuntBadge(theme, ctx) {
  const lastGood = new Request(`${HOME}/badge/last-good/${theme}`);
  try {
    const response = await fetch(BADGE + theme, {
      cf: { cacheEverything: true, cacheTtlByStatus: { "200-299": 300, "300-599": 0 } },
      signal: AbortSignal.timeout(4000),
    });
    const svg = await response.text();
    if (response.ok && svg.includes("<svg")) {
      const kept = new Response(svg, { headers: { ...BADGE_HEADERS, "Cache-Control": "public, max-age=2592000" } });
      ctx.waitUntil(caches.default.put(lastGood, kept));
      return new Response(svg, { headers: BADGE_HEADERS });
    }
  } catch {
    // Fall through to the last good one.
  }
  const kept = await caches.default.match(lastGood);
  if (kept) return new Response(kept.body, { headers: BADGE_HEADERS });
  return new Response(null, { status: 502, headers: { "Cache-Control": "no-store" } });
}

const OLD_HOST = "matty.karyalabs.dev";
const HOME = "https://karyalabs.dev/matty";

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (url.hostname === OLD_HOST) {
      const path = url.pathname.replace(/^\/matty(?=\/|$)/, "");
      return Response.redirect(`${HOME}${path}${url.search}`, 301);
    }
    const match = url.pathname.match(/^\/matty\/download\/([a-z0-9-]+)\/?$/);
    if (match) {
      const release = await (await env.ASSETS.fetch(new URL("/matty/release.json", url))).json();
      const kind = match[1];
      if (!Object.hasOwn(release.files, kind)) return Response.redirect(new URL("/matty/#download", url), 302);
      if (request.method === "GET" && url.searchParams.get("count") !== "0") {
        const automated = AUTOMATED.test(request.headers.get("User-Agent") || "bot");
        const day = new Date().toISOString().slice(0, 10);
        ctx.waitUntil(counter(env).add(day, kind, release.version, automated));
      }
      return new Response(null, {
        status: 302,
        headers: { Location: release.files[kind].url, "Cache-Control": "no-store" },
      });
    }
    if (url.pathname === "/matty/download" || url.pathname === "/matty/download/") {
      return Response.redirect(new URL("/matty/#download", url), 301);
    }
    const badge = url.pathname.match(/^\/matty\/badge\/product-hunt-(light|dark)\.svg$/);
    if (badge) return productHuntBadge(badge[1], ctx);
    if (url.pathname === "/matty/api/ping") {
      if (request.method === "OPTIONS") {
        return new Response(null, { status: 204, headers: { ...OPEN, "Access-Control-Allow-Methods": "POST" } });
      }
      if (request.method !== "POST") return new Response(null, { status: 405, headers: { ...OPEN, Allow: "POST" } });
      const ping = parsePing(url.searchParams);
      if (!ping) return new Response(null, { status: 400, headers: OPEN });
      const day = new Date().toISOString().slice(0, 10);
      if (!declines(request.headers)) ctx.waitUntil(usage(env).add(day, ping));
      return new Response(null, { status: 204, headers: OPEN });
    }
    if (url.pathname === "/matty/api/open") return countOpen(request, url, env, ctx);
    if (url.pathname === "/matty/api/opens") {
      return Response.json(await usage(env).opens(), {
        headers: { "Cache-Control": "public, max-age=300" },
      });
    }
    if (url.pathname === "/matty/api/usage") {
      return Response.json(await usage(env).rows(), {
        headers: { "Cache-Control": "public, max-age=300" },
      });
    }
    if (url.pathname === "/matty/api/downloads") {
      return Response.json(await counter(env).rows(), {
        headers: { "Cache-Control": "public, max-age=60" },
      });
    }
    return env.ASSETS.fetch(new URL("/matty/404.html", url)).then(
      (page) => new Response(page.body, { status: 404, headers: page.headers }),
    );
  },
};
