import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";

test("download redirects work with or without the browser opt-out", async () => {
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
  const file = "https://example.org/matty.dmg";
  let added = 0;
  const env = {
    ASSETS: { fetch: () => Response.json({ files: { mac: { url: file } } }) },
    DOWNLOADS: { idFromName: () => "all", get: () => ({ add() { added++; } }) },
  };
  for (const [search, expected] of [["?count=0", 0], ["", 1]]) {
    const request = new Request("https://karyalabs.dev/matty/download/mac" + search);
    const response = await worker.fetch(request, env, { waitUntil() {} });
    assert.equal(response.status, 302);
    assert.equal(response.headers.get("location"), file);
    assert.equal(added, expected);
  }
});
