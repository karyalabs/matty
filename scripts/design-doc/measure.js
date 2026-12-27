// Says how high a browser makes each artboard that `build` wrote, and saves
// what it looks like, light and dark, to pictures/ beside them.
//
//     node scripts/design-doc/measure.js FOLDER NAMES…
const fs = require("fs");
const path = require("path");
const { chromium } = require("playwright");

const [folder, ...names] = process.argv.slice(2);

(async () => {
  const pictures = path.join(path.resolve(folder), "pictures");
  fs.mkdirSync(pictures, { recursive: true });
  const browser = await chromium.launch();
  const page = await browser.newPage();
  const heights = {};
  for (const name of names) {
    const source = fs.readFileSync(path.join(folder, name), "utf8");
    const [, style, body] = source.match(/<helmet>\s*([\s\S]*?)<\/helmet>\n([\s\S]*?)\n<\/x-dc>/);
    const now = path.join(path.resolve(folder), `now-${process.pid}.html`);
    for (const theme of ["light", "dark"]) {
      const themed = body.replaceAll("{{theme}}", theme);
      fs.writeFileSync(
        now,
        `<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="ds/matty/tokens.css">${style}${themed}`,
      );
      await page.goto(`file://${now}`);
      await page.evaluate(() => document.fonts.ready);
      const box = await page.evaluate(() => {
        const { width, height } = document.querySelector(".artboard").getBoundingClientRect();
        return { width: Math.ceil(width), height: Math.ceil(height) };
      });
      heights[name] = box.height;
      await page.setViewportSize(box);
      await page.screenshot({ path: path.join(pictures, name.replace(".dc.html", `-${theme}.png`)) });
    }
    fs.rmSync(now);
  }
  await browser.close();
  console.log(JSON.stringify(heights));
})();
