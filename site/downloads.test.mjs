import test from "node:test";
import assert from "node:assert/strict";
import { worker } from "./load-worker.mjs";

test("download redirects work with or without the browser opt-out", async () => {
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

test("an address that names no file shows the downloads and counts nothing", async () => {
  const added = [];
  const env = {
    ASSETS: { fetch: () => Response.json({ files: { mac: { url: "https://example.org/matty.dmg" } } }) },
    DOWNLOADS: { idFromName: () => "all", get: () => ({ add: (...row) => added.push(row) }) },
  };
  for (const kind of ["nope", "constructor"]) {
    const response = await worker.fetch(new Request(`https://karyalabs.dev/matty/download/${kind}`), env, { waitUntil() {} });
    assert.equal(response.headers.get("location"), "https://karyalabs.dev/matty/#download", kind);
  }
  assert.deepEqual(added, []);
});
