// Types through an input method in Matty's web app and checks that the keys
// that belong to it (Enter to commit, arrows, Backspace) do nothing else
// (#170). Needs playwright. Usage:
//   node scripts/web-ime.mjs <dist-dir | https-url> [--shots <dir>]
// It sends what Chrome on macOS sends with a Japanese input source: every
// key pressed while composing arrives as `keydown` with its own name and key
// code 229, beside the composition events. The page must be the demo
// (`?demo=1` is added to a local build). Takes about half a minute.
import { createServer } from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import { extname, join, resolve } from 'node:path';
import { createRequire } from 'node:module';
const { chromium } = createRequire(import.meta.url)('playwright');

const args = process.argv.slice(2);
const shots = args.includes('--shots') ? args[args.indexOf('--shots') + 1] : null;
let url = args[0];
let server;
if (!/^https?:/.test(url)) {
  const root = resolve(url);
  const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.svg': 'image/svg+xml', '.ttf': 'font/ttf' };
  server = createServer(async (req, res) => {
    let path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
    if (path.endsWith('/')) path += 'index.html';
    try {
      const body = await readFile(join(root, path));
      res.writeHead(200, { 'Content-Type': types[extname(path)] || 'application/octet-stream', 'Cross-Origin-Opener-Policy': 'same-origin', 'Cross-Origin-Embedder-Policy': 'require-corp' });
      res.end(body);
    } catch { res.writeHead(404); res.end(); }
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  const sub = await stat(join(root, 'matty', 'index.html')).then(() => 'matty/', () => '');
  url = `http://127.0.0.1:${server.address().port}/${sub}?demo=1`;
}
const at = new URL(url);
at.searchParams.set('backend', 'webgl');

const browser = await chromium.launch({ args: ['--ignore-gpu-blocklist'] });
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
await page.goto(at.href);
await page.waitForFunction(() => document.getElementById('loading')?.hidden, null, { timeout: 120000 });
await page.waitForTimeout(4000);
const cdp = await page.context().newCDPSession(page);

// GPUI keeps the focused field's text in a hidden <textarea>.
const field = () => page.evaluate(() => document.querySelector('textarea')?.value);
const wait = () => page.waitForTimeout(500);
// A key the input method took: its own name, key code 229.
const ime = async (key, code = key) => {
  await cdp.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', key, code, windowsVirtualKeyCode: 229 });
  await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: 229 });
};
const compose = text => cdp.send('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length });
const commit = text => cdp.send('Input.insertText', { text });

let failed = 0;
const expect = async (what, wanted) => {
  await wait();
  const got = await field();
  const ok = got === wanted;
  failed += ok ? 0 : 1;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : `: ${JSON.stringify(got)}, not ${JSON.stringify(wanted)}`}`);
  if (shots) await page.screenshot({ path: join(shots, `${what.replaceAll(/[^a-z]+/gi, '-')}.png`) });
};
const clear = async () => {
  await page.keyboard.press('Control+a');
  await page.keyboard.press('Backspace');
  await wait();
};

await page.mouse.click(700, 745); // the composer
await wait();
await clear();

await ime('k', 'KeyK');
await compose('k');
await compose('か');
await expect('the first key is not typed as well', 'か');
await compose('かんじ');
await ime('Backspace');
await compose('かん');
await expect('Backspace belongs to the input method', 'かん');
await compose('漢字');
await ime('ArrowLeft');
await ime('Enter');
await expect('Enter while composing adds no line and sends nothing', '漢字');
await commit('漢字');
await expect('the text is committed', '漢字');
// Safari ends the composition before it reports the Enter that ended it.
await ime('Enter');
await expect('the Enter that committed does not send', '漢字');
await page.keyboard.press('Enter');
await expect('the next Enter sends', '');

await page.keyboard.press('Control+k');
await wait();
await compose('town');
await ime('Enter');
await expect('Enter while composing keeps the switcher open', 'town');
await commit('town');
await page.keyboard.press('Escape');

await browser.close();
server?.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
