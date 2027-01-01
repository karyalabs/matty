// Serves a folder that scripts/web built, for web-bench.mjs and web-ime.mjs.
import { createServer } from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import { extname, join, resolve } from 'node:path';

const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.svg': 'image/svg+xml', '.ttf': 'font/ttf' };

/** The server and the demo's address, with COOP/COEP and `headers` on every answer. */
export async function serve(dist, headers = {}) {
  const root = resolve(dist);
  const server = createServer(async (req, res) => {
    let path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
    if (path.endsWith('/')) path += 'index.html';
    try {
      const body = await readFile(join(root, path));
      res.writeHead(200, { 'Content-Type': types[extname(path)] || 'application/octet-stream', 'Cross-Origin-Opener-Policy': 'same-origin', 'Cross-Origin-Embedder-Policy': 'require-corp', ...headers });
      res.end(body);
    } catch { res.writeHead(404); res.end(); }
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  // scripts/web builds the app into dist/matty/app and copies it to dist/matty for the demo.
  const sub = await stat(join(root, 'matty', 'index.html')).then(() => 'matty/', () => '');
  return { server, base: `http://127.0.0.1:${server.address().port}/${sub}` };
}
