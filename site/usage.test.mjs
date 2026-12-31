import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { UsageCounter, worker } from "./load-worker.mjs";

test("the usage count takes only the app's query and keeps only flags", async () => {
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

test("openings of the web app and the demo are counted, except for browsers that ask not to be", async () => {
  const added = [];
  const env = { USAGE: { idFromName: () => "all", get: () => ({ addOpen: (day, page, automated) => added.push([page, automated]) }) } };
  const open = async (page, headers = {}, method = "POST") =>
    (await worker.fetch(new Request(`https://karyalabs.dev/matty/api/open?page=${page}`, { method, headers }), env, { waitUntil() {} })).status;
  const browser = { "User-Agent": "Mozilla/5.0 Chrome/160.0 Safari/537.36" };

  assert.equal(await open("app", browser), 204);
  assert.equal(await open("demo", browser), 204);
  assert.equal(await open("demo", { "User-Agent": "Mozilla/5.0 HeadlessChrome/160.0" }), 204);
  assert.deepEqual(added, [["app", false], ["demo", false], ["demo", true]]);

  assert.equal(await open("app", { ...browser, "Sec-GPC": "1" }), 204);
  assert.equal(await open("demo", { ...browser, DNT: "1" }), 204);
  assert.equal(await open("other", browser), 400);
  assert.equal(await open("app", browser, "GET"), 405);
  assert.equal(added.length, 3);
});

test("our test runs of 25 December come out once, and the counted row is kept", () => {
  const db = new DatabaseSync(":memory:");
  const sql = {
    exec(query, ...values) {
      const rows = db.prepare(query).all(...values).map((row) => ({ ...row }));
      return { toArray: () => rows };
    },
  };
  const start = () => new UsageCounter({ storage: { sql }, blockConcurrencyWhile: (run) => run() }, {});
  const row = { day: "2026-12-25", os: "linux", version: "1.3.0", signed_in: 1 };
  const counted = { ...row, daily: 129, new: 88, weekly: 127, monthly: 127 };
  const other = { ...row, version: "1.2.0", daily: 3, new: 0, weekly: 1, monthly: 1 };

  start();
  for (const r of [other, counted]) {
    sql.exec("INSERT INTO usage VALUES (?, ?, ?, ?, ?, ?, ?, ?)", ...Object.values(r));
  }
  for (let restart = 0; restart < 2; restart++) {
    const left = start().rows().sort((a, b) => a.version.localeCompare(b.version));
    assert.deepEqual(left, [other, { ...row, daily: 5, new: 3, weekly: 3, monthly: 3 }]);
    assert.deepEqual(sql.exec("SELECT * FROM usage_counted").toArray(), [counted]);
  }
});
