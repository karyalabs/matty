// Packs the app's files in dist/ with Brotli at its best setting, each
// beside its original, for worker.js to serve, and for the web servers of
// people who host their own copy. Runs before every deploy and in `scripts/web
// package`, not in every build: it takes a minute or two.
//
//   node compress.mjs
import { copyFile, readdir, readFile, writeFile } from "node:fs/promises";
import { promisify } from "node:util";
import { brotliCompress, constants } from "node:zlib";

const brotli = promisify(brotliCompress);
const dist = new URL("dist/matty/", import.meta.url);
const app = new URL("app/", dist);
const files = (await readdir(app)).filter((name) => /^matty-web.*\.(wasm|js|ttf|patch)$/.test(name));
if (!files.some((name) => name.endsWith(".wasm"))) {
  throw new Error("no web build in dist/; run scripts/web build");
}
await Promise.all(
  files.map(async (name) => {
    const plain = await readFile(new URL(name, app));
    const small = await brotli(plain, {
      params: {
        [constants.BROTLI_PARAM_QUALITY]: constants.BROTLI_MAX_QUALITY,
        [constants.BROTLI_PARAM_LGWIN]: constants.BROTLI_MAX_WINDOW_BITS,
        [constants.BROTLI_PARAM_SIZE_HINT]: plain.length,
      },
    });
    await writeFile(new URL(`${name}.br`, app), small);
    // The demo has the same files.
    await copyFile(new URL(`${name}.br`, app), new URL(`${name}.br`, dist));
    console.log(`${name}: ${plain.length} bytes, ${small.length} as Brotli`);
  }),
);
