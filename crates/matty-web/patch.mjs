// Makes a deploy a small download for a browser that has an earlier version:
// a patch of about 1 MB from that version's app to this one's, instead of
// the whole app (6.5 MB as Brotli). web/sw.js applies it. Runs before
// compress.mjs, which packs the patches too.
//
//   node patch.mjs FROM...
//
// Each FROM is an earlier build: the address its page is served at, or a
// folder. One that can't be had, or is too different for a patch to be worth
// it, is skipped: browsers with that version download the whole app.
//
// A patch, after its header, is three lists: which parts of the old file to
// copy and how many new bytes follow each; the bytes of those copies that
// change, mostly function numbers, which move when a function is added; and
// the new bytes. All numbers are LEB128.
import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { gzipSync } from "node:zlib";

globalThis.self ??= globalThis;
await import("./web/sw-patch.js");

const WASM = /matty-web_bg-([0-9a-f]+)\.wasm/;
// How long one patch may take to make. Similar builds take 5 to 10 seconds.
const LIMIT = 45_000;

// The patch from `old` to `now`, or null when it takes longer than `limit`.
export function makePatch(old, now, limit = LIMIT) {
  const deadline = Date.now() + limit;
  const copies = [];
  const changes = [];
  const added = [];
  let from = 0;
  let to = 0;
  let quiet = 0;
  for (const part of matches(old, now, deadline)) {
    if (!part) return null;
    const jump = part.old - from;
    number(copies, jump < 0 ? -jump * 2 - 1 : jump * 2);
    number(copies, part.same);
    number(copies, part.extra);
    for (let i = 0; i < part.same; i++, quiet++) {
      const change = (now[to + i] - old[part.old + i]) & 255;
      if (!change) continue;
      number(changes, quiet);
      changes.push(change);
      quiet = -1;
    }
    quiet += part.extra;
    to += part.same;
    for (const end = to + part.extra; to < end; to++) added.push(now[to]);
    from = part.old + part.same;
  }
  const head = [];
  for (const value of [now.length, copies.length, changes.length, added.length]) number(head, value);
  return Buffer.concat([head, copies, changes, added].map((part) => Buffer.from(part)));
}

function number(list, value) {
  for (; value > 127; value = Math.floor(value / 128)) list.push((value % 128) + 128);
  list.push(value);
}

// The parts of `old` that make up `now`, in order: `same` bytes from `old`
// on, some of them changed, then `extra` new ones. This is bsdiff's search
// (Colin Percival), with hash chains in place of its suffix array. Ends with
// a null when `deadline` passes.
function* matches(old, now, deadline) {
  const MIN = 8;
  const TRIES = 64;
  const LONG = 256;
  const hash = (file, i) =>
    (Math.imul(file.readInt32LE(i), 0x9e3779b1) ^ Math.imul(file.readInt32LE(i + 4), 0x85ebca77)) >>> 9;
  const first = new Int32Array(1 << 23).fill(-1);
  const next = new Int32Array(old.length);
  for (let i = old.length - MIN; i >= 0; i--) {
    const h = hash(old, i);
    next[i] = first[h];
    first[h] = i;
  }
  const run = (a, b) => {
    let length = 0;
    while (a + length < old.length && b + length < now.length && old[a + length] === now[b + length]) length++;
    return length;
  };

  let scan = 0; // where in `now` the search is
  let length = 0; // the longest match there,
  let at = 0; // and its place in `old`
  let lastScan = 0;
  let lastAt = 0;
  let checks = 0;
  while (scan < now.length) {
    // Look for a match clearly better than going on with the last one.
    const offset = lastAt - lastScan;
    const goesOn = (i) => old[i + offset] === now[i];
    let score = 0;
    scan += length;
    let scored = scan;
    for (length = 0; scan < now.length; scan++) {
      if (++checks % 4096 === 0 && Date.now() > deadline) {
        yield null;
        return;
      }
      length = 0;
      if (scan + MIN <= now.length) {
        const same = scan + offset;
        if (same >= 0 && same < old.length) {
          const n = run(same, scan);
          if (n >= MIN) [length, at] = [n, same];
        }
        let place = length < LONG ? first[hash(now, scan)] : -1;
        for (let i = 0; place >= 0 && i < TRIES; i++, place = next[place]) {
          if (length && old[place + length] !== now[scan + length]) continue;
          const n = run(place, scan);
          if (n > length) [length, at] = [n, place];
        }
      }
      for (; scored < scan + length; scored++) if (goesOn(scored)) score++;
      if ((length === score && length) || length > score + 8) break;
      if (goesOn(scan)) score--;
    }
    if (length === score && scan < now.length) continue;

    // Grow the last match forwards and this one backwards while at least
    // half of the bytes agree, and split what both would cover.
    let ahead = 0;
    for (let i = 0, same = 0, best = 0; lastScan + i < scan && lastAt + i < old.length; ) {
      if (old[lastAt + i] === now[lastScan + i]) same++;
      i++;
      if (same * 2 - i > best) [best, ahead] = [same * 2 - i, i];
    }
    let back = 0;
    if (scan < now.length) {
      for (let i = 1, same = 0, best = 0; scan >= lastScan + i && at >= i; i++) {
        if (old[at - i] === now[scan - i]) same++;
        if (same * 2 - i > best) [best, back] = [same * 2 - i, i];
      }
    }
    const overlap = lastScan + ahead - (scan - back);
    if (overlap > 0) {
      let keep = 0;
      for (let i = 0, gain = 0, best = 0; i < overlap; i++) {
        if (now[lastScan + ahead - overlap + i] === old[lastAt + ahead - overlap + i]) gain++;
        if (now[scan - back + i] === old[at - back + i]) gain--;
        if (gain > best) [best, keep] = [gain, i + 1];
      }
      ahead += keep - overlap;
      back -= keep;
    }
    yield { old: lastAt, same: ahead, extra: scan - back - (lastScan + ahead) };
    lastScan = scan - back;
    lastAt = at - back;
  }
}

// An earlier build's app: the version in its name, and the file.
async function build(from) {
  const read = /^https?:/.test(from)
    ? async (name) => {
        const answer = await fetch(new URL(name, from), { signal: AbortSignal.timeout(60_000) });
        if (!answer.ok) throw new Error(`${name || from} answered ${answer.status}`);
        return Buffer.from(await answer.arrayBuffer());
      }
    : (name) => readFile(`${from}/${name || "index.html"}`);
  const [name, version] = (await read("")).toString().match(WASM) ?? [];
  if (!name) throw new Error("its page names no app file");
  return { version, wasm: await read(name) };
}

async function main() {
  const dist = new URL("dist/matty/", import.meta.url);
  const app = new URL("app/", dist);
  // Without what an earlier run added.
  const page = (await readFile(new URL("index.html", app), "utf8")).replace(/ *<script [^>]*id="patches">.*\n/, "");
  const now = await build(app.pathname);
  const whole = gzipSync(now.wasm).length;
  const from = [];
  for (const source of process.argv.slice(2)) {
    try {
      const old = await build(source);
      if (old.version === now.version || from.includes(old.version)) continue;
      const patch = makePatch(old.wasm, now.wasm);
      const size = patch ? gzipSync(patch).length : Infinity;
      if (size > whole / 3) {
        console.log(`${source}: too different for a patch`);
        continue;
      }
      if (!now.wasm.equals(self.applyPatch(old.wasm, patch))) throw new Error("the patch doesn't work");
      const name = `matty-web-${old.version}-${now.version}.patch`;
      // The demo has the same files.
      for (const folder of [app, dist]) await writeFile(new URL(name, folder), patch);
      from.push(old.version);
      console.log(`${name}: ${patch.length} bytes, ${size} gzipped`);
    } catch (error) {
      console.log(`${source}: no patch: ${error.message}`);
    }
  }
  if (!from.length) {
    console.log("::warning::No patches: every returning browser downloads the whole app after this deploy.");
    return;
  }
  // Versions, not file names: sw.js keeps every app file the page names.
  const patches = { to: now.version, sha256: createHash("sha256").update(now.wasm).digest("hex"), from };
  const line = `    <script type="application/json" id="patches">${JSON.stringify(patches)}</script>\n  </head>`;
  const named = page.replace("  </head>", line);
  if (named === page) throw new Error("index.html has no </head> line to name the patches before");
  for (const folder of [app, dist]) await writeFile(new URL("index.html", folder), named);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main();
