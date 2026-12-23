import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";

const load = async () => {
  const hooks = registerHooks({
    resolve(specifier, context, next) {
      if (specifier === "cloudflare:workers") {
        return { url: "data:text/javascript,export class DurableObject {}", shortCircuit: true };
      }
      return next(specifier, context);
    },
  });
  const worker = await import("./worker.js");
  hooks.deregister();
  return worker;
};

test("the usage count takes only the app's query and keeps only flags", async () => {
  const { default: worker } = await load();
  const added = [];
  const env = { USAGE: { idFromName: () => "all", get: () => ({ add: (day, ping) => added.push(ping) }) } };
  const post = (query, method = "POST", headers = {}) =>
    worker.fetch(new Request(`https://karyalabs.dev/matty/api/ping?${query}`, { method, headers }), env, { waitUntil() {} });

  const ok = await post("v=1.0.1&os=linux&signed_in=1&week=1");
  assert.equal(ok.status, 204);
  assert.equal(ok.headers.get("access-control-allow-origin"), "*");
  assert.deepEqual(added, [{ os: "linux", version: "1.0.1", signed_in: 1, new: 0, week: 1, month: 0 }]);

  for (const bad of ["v=1.0.1&os=amiga", "v=hello&os=web", "os=web", "v=1.0.1-" + "x".repeat(40) + "&os=web"]) {
    assert.equal((await post(bad)).status, 400, bad);
  }
  assert.equal((await post("v=1.0.1&os=web", "GET")).status, 405);
  for (const asked of [{ "Sec-GPC": "1" }, { DNT: "1" }]) {
    assert.equal((await post("v=1.0.1&os=web", "POST", asked)).status, 204);
  }
  assert.equal(added.length, 1);
});
