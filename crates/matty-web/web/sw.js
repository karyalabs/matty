// Keeps a copy of the app shell in this browser, so the app's files never
// wait on the host and Matty still opens when the host can't be reached.
// The page itself comes from the host first, so a reload always shows the
// latest deploy; the kept copy is used only when the host doesn't answer
// within WAIT. A deploy's files are downloaded once, then kept, and the app
// itself is made from the version already kept when the deploy has a patch
// for that one (patch.mjs).
//
// Only same-origin GETs pass through here; Mattermost servers never do.
const SHELL = new URL("./", self.location).href;
const SHELL_PATH = new URL(SHELL).pathname;
// One cache per folder: the app (/matty/app/) and the demo (/matty/) can
// share an origin, and each drops whatever its own page doesn't name.
const CACHE = `matty-shell:${SHELL_PATH}`;
// Before the app moved to /matty/app/, every copy shared this one.
const OLD_CACHE = "matty-shell-v1";
const APP_FILE = /matty-web[^"'\/]*\.(?:js|wasm|ttf)/g;
const WAIT = 1500;

importScripts("./sw-patch.js"); // applyPatch

self.addEventListener("install", (event) => {
  self.skipWaiting();
  // The worker this one replaces is keeping the new page already. Doing the
  // same here, while the page loads, would download the app twice.
  if (self.registration.active) return;
  // The page that registered this already has its files, so this costs the
  // browser's own cache, not a download.
  event.waitUntil(
    caches
      .open(CACHE)
      .then(async (cache) => {
        const page = await latest();
        if (page) await keepShell(cache, page);
      })
      .catch(() => {}),
  );
});
self.addEventListener("activate", (event) =>
  event.waitUntil(Promise.all([self.clients.claim(), caches.delete(OLD_CACHE)])),
);

self.addEventListener("fetch", (event) => {
  const { request } = event;
  if (request.method !== "GET" || !request.url.startsWith(SHELL)) return;
  const path = new URL(request.url).pathname;
  if (request.mode === "navigate" && (path === SHELL_PATH || path === SHELL_PATH + "index.html")) {
    event.respondWith(shell(event));
  } else if (/\/matty-web[^/]*\.(?:js|wasm|ttf)$/.test(path)) {
    event.respondWith(appFile(request.url));
  }
});

// The host's page when it answers within WAIT, else the kept one; the kept
// copy then moves to whatever the host answers.
async function shell(event) {
  const cache = await caches.open(CACHE);
  const fresh = latest();
  event.waitUntil(fresh.then((page) => page && keepShell(cache, page.clone())).catch(() => {}));
  const kept = await cache.match(SHELL);
  if (!kept) return (await fresh)?.clone() || fetch(event.request);
  const page = await Promise.race([fresh, new Promise((done) => setTimeout(done, WAIT, null))]);
  return page ? page.clone() : kept;
}

// The host's page, or null when it can't be had. Its patches are known
// before the page is shown, so before it asks for the app.
function latest() {
  return fetch(SHELL, { cache: "no-cache" })
    .then(async (response) => {
      if (!response.ok || response.redirected) return null;
      patches = patchesIn(await response.clone().text());
      return response;
    })
    .catch(() => null);
}

// What patch.mjs wrote into the last page the host sent: the version of the
// app it makes, that file's SHA-256, and the versions it starts from.
let patches; // unknown until this worker has asked the host for the page
function patchesIn(html) {
  try {
    return JSON.parse(html.match(/<script [^>]*id="patches">([^<]*)</)[1]);
  } catch {
    return null;
  }
}

// Keeps a page once the files it names are kept, so a kept page never names
// a file that isn't; then drops whatever no page names any more.
async function keepShell(cache, page) {
  const html = await page.clone().text();
  const files = [...new Set(html.match(APP_FILE) || [])].map((f) => new URL(f, SHELL).href);
  await Promise.all(files.map((file) => keepFile(cache, file)));
  await cache.put(SHELL, page);
  for (const old of await cache.keys()) {
    if (old.url !== SHELL && !files.includes(old.url)) await cache.delete(old);
  }
}

// One download per file, shared by the page loading it and keepShell.
const downloads = new Map();
function keepFile(cache, url) {
  if (!downloads.has(url)) {
    const download = (async () => {
      if (await cache.match(url)) return;
      const response = (await patched(cache, url)) ?? (await fetch(url));
      if (!response.ok) throw new Error(`${url}: ${response.status}`);
      await cache.put(url, response);
    })().finally(() => downloads.delete(url));
    downloads.set(url, download);
  }
  return downloads.get(url);
}

// The app file at `url`, made from the version kept here and a small patch.
// Null when there is no patch for that version or anything at all goes
// wrong; the whole file is downloaded then.
async function patched(cache, url) {
  // This worker may have replaced the one that served the page.
  if (patches === undefined && url.endsWith(".wasm")) await latest();
  const known = patches;
  const app = (version) => new URL(`matty-web_bg-${version}.wasm`, SHELL).href;
  if (!known || url !== app(known.to)) return null;
  try {
    for (const version of known.from) {
      const kept = await cache.match(app(version));
      if (!kept) continue;
      const answer = await fetch(new URL(`matty-web-${version}-${known.to}.patch`, SHELL));
      if (!answer.ok) throw new Error(`the patch answered ${answer.status}`);
      const [old, patch] = await Promise.all([kept.arrayBuffer(), answer.arrayBuffer()]);
      const file = applyPatch(new Uint8Array(old), new Uint8Array(patch));
      const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", file));
      if ([...hash].map((byte) => byte.toString(16).padStart(2, "0")).join("") !== known.sha256) {
        throw new Error("the patch made another file");
      }
      return new Response(file, { headers: { "Content-Type": "application/wasm" } });
    }
  } catch (error) {
    console.warn("Matty downloads the whole app:", error);
  }
  return null;
}

// The app's files are named by their content, so a kept one never changes.
async function appFile(url) {
  const cache = await caches.open(CACHE);
  try {
    await keepFile(cache, url);
    const kept = await cache.match(url);
    if (kept) return kept;
  } catch {}
  return fetch(url);
}
