import test from "node:test";
import assert from "node:assert/strict";
import { createHash, randomBytes, webcrypto } from "node:crypto";
import { readFile } from "node:fs/promises";
import vm from "node:vm";
import { makePatch } from "./patch.mjs";

const old = randomBytes(200_000);
// Bytes changed here and there, some added, some gone, and a part moved.
const now = Buffer.concat([old.subarray(90_000, 120_000), randomBytes(500), old.subarray(0, 80_000), old.subarray(81_000)]);
for (let i = 40; i < now.length; i += 997) now[i] ^= 3;
const patch = makePatch(old, now);

test("a patch makes the new file from the old one", () => {
  assert.ok(patch.length < 10_000, `${patch.length} bytes`);
  assert.ok(now.equals(self.applyPatch(old, patch)));
  for (const [a, b] of [[old, old], [old, Buffer.alloc(0)], [Buffer.alloc(0), now], [old, now.subarray(0, 5)]]) {
    assert.ok(b.equals(self.applyPatch(a, makePatch(a, b))));
  }
});

test("a patch that takes too long to make is given up", () => {
  assert.equal(makePatch(randomBytes(20_000), randomBytes(20_000), -1), null);
});

// Opens the page of version bb in a browser that has version aa, with
// `served` in place of the patch. Gives what the page got and what the host
// was asked for.
async function update(served) {
  const page = "https://matty.example/matty/app/";
  const app = (version) => `${page}matty-web_bg-${version}.wasm`;
  const sha256 = createHash("sha256").update(now).digest("hex");
  const patches = JSON.stringify({ to: "bb", sha256, from: ["aa"] });
  const host = new Map([
    [page, `<script type="application/json" id="patches">${patches}</script>"./matty-web_bg-bb.wasm"`],
    [app("bb"), now],
    [`${page}matty-web-aa-bb.patch`, served],
  ]);
  const kept = new Map([[page, new Response("")], [app("aa"), new Response(old)]]);
  const cache = {
    match: async (url) => kept.get(url)?.clone(),
    put: async (url, response) => void kept.set(url, response),
    keys: async () => [...kept.keys()].map((url) => ({ url })),
    delete: async ({ url }) => kept.delete(url),
  };
  const asked = [];
  const listeners = {};
  const worker = vm.createContext({
    URL, setTimeout, Uint8Array, JSON,
    crypto: webcrypto,
    console: { warn() {} },
    registration: { active: {} },
    location: new URL("sw.js", page),
    caches: { open: async () => cache },
    addEventListener: (name, listener) => (listeners[name] = listener),
    applyPatch: self.applyPatch,
    importScripts() {},
    Response,
    fetch: async (url) => {
      asked.push(String(url).slice(page.length));
      const body = host.get(String(url));
      return body ? new Response(body) : new Response("", { status: 404 });
    },
  });
  worker.self = worker;
  vm.runInContext(await readFile(new URL("web/sw.js", import.meta.url), "utf8"), worker);
  const waits = [];
  const open = (url, mode) =>
    new Promise((respondWith) =>
      listeners.fetch({ request: { method: "GET", url, mode }, respondWith, waitUntil: (work) => waits.push(work) }),
    );
  await open(page, "navigate");
  const got = Buffer.from(await (await open(app("bb"))).arrayBuffer());
  await Promise.all(waits);
  assert.ok(now.equals(got));
  assert.deepEqual([...kept.keys()].sort(), [page, app("bb")]);
  return asked;
}

test("the service worker updates the app with the patch", async () => {
  assert.deepEqual(await update(patch), ["", "matty-web-aa-bb.patch"]);
});

test("the service worker downloads the whole app when the patch fails", async () => {
  const whole = ["", "matty-web-aa-bb.patch", "matty-web_bg-bb.wasm"];
  assert.deepEqual(await update(null), whole);
  assert.deepEqual(await update(Buffer.from("<!doctype html>")), whole);
  assert.deepEqual(await update(patch.subarray(0, patch.length / 2)), whole);
  for (let i = 0; i < 40; i++) {
    const broken = Buffer.from(patch);
    broken[Math.floor((i / 40) * patch.length)] ^= 1 << i % 8;
    assert.deepEqual(await update(broken), whole);
  }
});
