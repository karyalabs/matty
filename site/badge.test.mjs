import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";

test("the Product Hunt badge comes from this site and survives an outage there", async (t) => {
  const hooks = registerHooks({
    resolve(specifier, context, next) {
      if (specifier === "cloudflare:workers") {
        return { url: "data:text/javascript,export class DurableObject {}", shortCircuit: true };
      }
      return next(specifier, context);
    },
  });
  const { default: worker } = await import("./worker.js");
  hooks.deregister();

  const kept = new Map();
  globalThis.caches = {
    default: {
      put: async (request, response) => void kept.set(request.url, await response.text()),
      match: async (request) => (kept.has(request.url) ? new Response(kept.get(request.url)) : undefined),
    },
  };
  const upstream = t.mock.method(globalThis, "fetch", async () => new Response("<svg>7</svg>"));
  const get = async (theme) => {
    const waits = [];
    const request = new Request(`https://karyalabs.dev/matty/badge/product-hunt-${theme}.svg`, {
      headers: { "User-Agent": "someone" },
    });
    const response = await worker.fetch(request, {}, { waitUntil: (wait) => waits.push(wait) });
    await Promise.all(waits);
    return response;
  };

  const ok = await get("light");
  assert.equal(ok.headers.get("content-type"), "image/svg+xml");
  assert.equal(await ok.text(), "<svg>7</svg>");
  const [url, options] = upstream.mock.calls[0].arguments;
  assert.match(url, /^https:\/\/api\.producthunt\.com\/.*theme=light$/);
  assert.equal(options.headers, undefined);

  upstream.mock.mockImplementation(async () => new Response("down", { status: 503 }));
  assert.equal(await (await get("light")).text(), "<svg>7</svg>");
  assert.equal((await get("dark")).status, 502);
});
