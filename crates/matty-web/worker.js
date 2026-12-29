// Matty's web app is served straight from dist/ (wrangler.jsonc). Two kinds
// of request come here instead:
//
// - The app's own files (matty-web*). `compress.mjs` packs each one with
//   Brotli at its best setting before a deploy, which Cloudflare has no time
//   for as it answers: the app is 6.5 MB that way instead of 9.2.
// - Requests that match no file in dist/. The old address, matty.jha.sh,
//   showed the demo, so every path there goes to the demo's home; its own
//   files moved under /matty/, so nothing there still matches.
const TYPES = {
  wasm: "application/wasm",
  js: "text/javascript; charset=utf-8",
  ttf: "font/ttf",
  patch: "application/octet-stream",
};

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.hostname === "matty.jha.sh") {
      return Response.redirect(`https://demo.karyalabs.dev/matty/${url.search}`, 301);
    }
    const type = TYPES[url.pathname.match(/\/matty-web[^/]*\.(wasm|js|ttf|patch)$/)?.[1]];
    if (type) {
      return (await packed(request, env, url, type)) ?? env.ASSETS.fetch(request);
    }
    return new Response("Not found", { status: 404 });
  },
};

// The Brotli copy of the file at `url`; null when the browser doesn't take
// Brotli or the deploy has no copy, and the plain file does.
async function packed(request, env, url, type) {
  // Cloudflare rewrites Accept-Encoding; this is what the browser sent.
  const accepted = request.cf?.clientAcceptEncoding ?? request.headers.get("accept-encoding") ?? "";
  if (!/\bbr\b/.test(accepted) || request.headers.has("range")) return null;
  const copy = await env.ASSETS.fetch(new Request(`${url.origin}${url.pathname}.br`, request));
  if (copy.status === 304) return copy;
  if (copy.status !== 200) return null;
  // _headers has already put its headers on the copy.
  const headers = new Headers(copy.headers);
  headers.set("Content-Type", type);
  headers.set("Content-Encoding", "br");
  headers.set("Vary", "Accept-Encoding");
  // Cloudflare may repack an answer on its way out; this one is as small as
  // it gets.
  headers.append("Cache-Control", "no-transform");
  // "manual": the body is Brotli already.
  return new Response(copy.body, { headers, encodeBody: "manual" });
}
