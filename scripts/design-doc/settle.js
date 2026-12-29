// Lays out the artboards that `editable` wrote in a browser, moves and sizes
// what lands elsewhere than the app drew it, and takes the marks out.
//
//     node scripts/design-doc/settle.js RAW OUT TOKENS_FOLDER [ids…]
const fs = require("fs");
const path = require("path");
const http = require("http");
const { chromium } = require("playwright");

const [raw, out, tokens, ...only] = process.argv.slice(2);

/** Runs in the page: returns how far the worst element still is, and where. */
function settle(limit) {
  const marked = [...document.querySelectorAll("[data-b]")];
  const wanted = new Map(marked.map((e) => [e, e.dataset.b.split(",").map(Number)]));
  const round = (n) => Math.round(n * 10) / 10 + "px";
  const add = (e, side, by) => {
    e.style[side] = round((parseFloat(e.style[side]) || 0) + by);
  };
  const out = (e) => e.style.position === "absolute";
  const hugs = (e) =>
    !e.children.length || e.dataset.t || [...e.childNodes].some((n) => n.nodeType === 3 && n.data.trim());
  const place = () => {
    for (let pass = 0; pass < 4; pass++) {
      let moved = 0;
      for (const e of marked) {
        const [x, y, w, h] = wanted.get(e);
        let box = e.getBoundingClientRect();
        const text = hugs(e) && e.tagName === "DIV" && e.textContent.trim();
        const wide = text && e.style.whiteSpace !== "" && e.style.whiteSpace !== "pre-wrap" ? 2.5 : 1;
        if (Math.abs(box.width - w) > wide) {
          e.style.width = round(w + (text && !wide ? 1 : 0));
          e.style.minWidth = "";
          e.style.maxWidth = "";
          if (!out(e)) {
            e.style.flex = "";
            e.style.flexShrink = "0";
          }
          moved++;
        }
        if (Math.abs(e.getBoundingClientRect().height - h) > 1) {
          e.style.height = round(h);
          e.style.minHeight = "";
          e.style.maxHeight = "";
          if (!out(e)) e.style.flexShrink = "0";
          moved++;
        }
        for (const [axis, side, far, to] of [
          ["x", "left", "right", x],
          ["y", "top", "bottom", y],
        ]) {
          for (let attempt = 0; attempt < 3; attempt++) {
            box = e.getBoundingClientRect();
            const by = to - box[axis];
            if (Math.abs(by) <= limit) break;
            moved++;
            if (out(e)) {
              if (e.style[far] && !e.style[side]) add(e, far, -by);
              else add(e, side, by);
            } else if (attempt < 2) {
              add(e, side === "left" ? "marginLeft" : "marginTop", by);
            } else {
              e.style.position = "relative";
              add(e, side, by);
            }
          }
        }
      }
      if (!moved) break;
    }
  };
  place();
  // Where the browser breaks a line elsewhere than the app, the app's breaks become real ones.
  for (const e of document.querySelectorAll("[data-w]")) {
    const breaks = e.dataset.w.split(",").map(Number);
    const at = (index) => {
      const walk = document.createTreeWalker(e, NodeFilter.SHOW_TEXT);
      for (let node; (node = walk.nextNode()); index -= node.length) if (index < node.length) return [node, index];
      return [null, 0];
    };
    const top = (index) => {
      const [node, offset] = at(index);
      if (!node) return null;
      const range = document.createRange();
      range.setStart(node, offset);
      range.setEnd(node, offset + 1);
      return range.getBoundingClientRect().top;
    };
    if (breaks.every((index) => index < 3 || top(index) - top(index - 2) > 5)) continue;
    for (const index of breaks.reverse()) {
      const [node, offset] = at(index);
      if (!node) continue;
      if (offset) node.splitText(offset).before(document.createElement("br"));
      else node.before(document.createElement("br"));
    }
  }
  place();
  let worst = 0;
  let where = "";
  let off = 0;
  for (const e of marked) {
    const [x, y, w, h] = wanted.get(e);
    const box = e.getBoundingClientRect();
    const by = Math.max(Math.abs(box.x - x), Math.abs(box.y - y), Math.abs(box.height - h));
    if (by > 2) off++;
    if (by > worst)
      [worst, where] = [
        by,
        `${e.tagName} "${e.textContent.slice(0, 40)}" ${e.dataset.b} at ${[box.x, box.y, box.width, box.height].map(Math.round)}`,
      ];
  }
  return { count: marked.length, off, worst: Math.round(worst * 10) / 10, where };
}

function clean() {
  for (const e of document.querySelectorAll("[data-b]")) {
    e.removeAttribute("data-b");
    e.removeAttribute("data-t");
    e.removeAttribute("data-w");
    for (const side of ["marginLeft", "marginTop"]) if (parseFloat(e.style[side]) === 0) e.style[side] = "";
  }
  return document.querySelector("[data-theme]").outerHTML;
}

/** The file behind an address, or null for one outside the two folders the page needs. */
function served(address) {
  try {
    const url = decodeURIComponent(address.split("?")[0]);
    const [folder, name] = url.startsWith("/ds/matty/") ? [tokens, url.slice(10)] : [raw, url.slice(1)];
    const file = fs.realpathSync(path.join(folder, name));
    return file.startsWith(fs.realpathSync(folder) + path.sep) ? file : null;
  } catch {
    return null;
  }
}

(async () => {
  fs.mkdirSync(out, { recursive: true });
  const types = { ".css": "text/css", ".ttf": "font/ttf", ".webp": "image/webp", ".html": "text/html" };
  const server = http.createServer((request, response) => {
    const file = served(request.url);
    response.setHeader("content-type", types[path.extname(file || "")] || "text/plain");
    if (!file) return response.writeHead(404).end();
    fs.readFile(file, (error, data) => response.end(error ? "" : data));
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const now = `now-${process.pid}.html`; // several can run at once
  const at = `http://127.0.0.1:${server.address().port}/`;
  const browser = await chromium.launch();
  const names = fs
    .readdirSync(raw)
    .filter((f) => f.endsWith(".dc.html") && (!only.length || only.includes(f.slice(8, -8))));
  const page = await browser.newPage({ deviceScaleFactor: 2 });
  for (const name of names) {
    const source = fs.readFileSync(path.join(raw, name), "utf8");
    const [, before, body, after] = source.match(/^([\s\S]*?<\/helmet>\n)([\s\S]*?)(\n<\/x-dc>[\s\S]*)$/);
    const [, width, height] = source.match(/"width":(\d+),"height":(\d+)/).map(Number);
    await page.setViewportSize({ width, height });
    const page_of = (body, theme) =>
      `<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="/ds/matty/tokens.css"><style>body{margin:0} *{box-sizing:border-box}</style>${body.replaceAll("{{theme}}", theme)}`;
    fs.writeFileSync(path.join(raw, now), page_of(body, "light"));
    await page.goto(at + now);
    await page.evaluate(() => document.fonts.ready);
    const report = await page.evaluate(settle, 1.25);
    let settled = await page.evaluate(clean);
    settled = settled
      .replace('data-theme="light"', 'data-theme="{{theme}}"')
      .replace("color-scheme: light", "color-scheme: {{theme}}");
    fs.writeFileSync(path.join(out, name), before + settled + after);
    for (const theme of ["light", "dark"]) {
      fs.writeFileSync(path.join(raw, now), page_of(settled, theme));
      await page.goto(at + now);
      await page.evaluate(() => document.fonts.ready);
      await page.screenshot({ path: path.join(out, name.replace(".dc.html", `-${theme}.png`)) });
    }
    console.log(name.slice(8, -8), `${Math.round(settled.length / 1024)} KB,`, JSON.stringify(report));
  }
  fs.rmSync(path.join(raw, now), { force: true });
  await browser.close();
  server.close();
})();
