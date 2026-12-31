// Turns the user guide in site/guide/*.md into HTML pages (site/README.md).
//
// The Markdown is a small subset, enough for the guide: front matter with
// `title`, `pageTitle`, `description` and `order`; #, ## and ### headings; paragraphs; - and 1. lists;
// pipe tables; and inline **bold**, `code`, [links](/url) and [[Ctrl+K]]
// for keys. Anything else is an error, so a page never renders half-parsed.
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";

const escape = (text) =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

export const slugify = (text) =>
  text
    .toLowerCase()
    .replace(/<[^>]+>/g, "")
    .replace(/&[a-z]+;/g, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");

function keys(combo) {
  const html = combo
    .split(/\+(?=.)/)
    .map((key) => `<kbd>${escape(key)}</kbd>`)
    .join("+");
  return `<span class="keys">${html}</span>`;
}

export function inline(text) {
  const held = [];
  const hold = (html) => `\u0000${held.push(html) - 1}\u0000`;
  let out = text
    .replace(/``\s?(.+?)\s?``|`([^`]+)`/g, (_, double, single) => hold(`<code>${escape(double ?? single)}</code>`))
    .replace(/\[\[(.+?)\]\](?!\])/g, (_, combo) => hold(keys(combo.replace(/\\\\/g, "\\"))));
  out = escape(out)
    .replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>")
    .replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (_, label, href) => `<a href="${href}">${label}</a>`);
  if (/[*`]|\[\[|\]\(/.test(out.replace(/\u0000\d+\u0000/g, ""))) {
    throw new Error(`unparsed Markdown in: ${text}`);
  }
  return out.replace(/\u0000(\d+)\u0000/g, (_, index) => held[Number(index)]);
}

function row(line) {
  return line.replace(/^\||\|$/g, "").split(/(?<!\\)\|/).map((cell) => cell.trim());
}

export function render(markdown) {
  const lines = markdown.split("\n");
  const html = [];
  const headings = [];
  let index = 0;
  while (index < lines.length) {
    const line = lines[index];
    if (!line.trim()) {
      index++;
      continue;
    }
    const heading = /^(#{1,3}) (.+)$/.exec(line);
    if (heading) {
      const level = heading[1].length;
      const body = inline(heading[2]);
      const id = slugify(body);
      if (level === 2) headings.push({ id, title: body });
      html.push(level === 1 ? `<h1>${body}</h1>` : `<h${level} id="${id}">${body}</h${level}>`);
      index++;
      continue;
    }
    const list = /^(- |\d+\. )/.exec(line);
    if (list) {
      const tag = list[1] === "- " ? "ul" : "ol";
      const items = [];
      while (index < lines.length && /^(- |\d+\. )/.test(lines[index])) {
        items.push(`<li>${inline(lines[index].replace(/^(- |\d+\. )/, ""))}</li>`);
        index++;
      }
      html.push(`<${tag}>${items.join("")}</${tag}>`);
      continue;
    }
    if (line.startsWith("|")) {
      const head = row(line);
      if (!/^\|[\s|:-]+\|$/.test(lines[index + 1] ?? "")) throw new Error(`table without a rule: ${line}`);
      index += 2;
      const body = [];
      while (index < lines.length && lines[index].startsWith("|")) {
        body.push(`<tr>${row(lines[index]).map((cell) => `<td>${inline(cell)}</td>`).join("")}</tr>`);
        index++;
      }
      html.push(
        `<table><thead><tr>${head.map((cell) => `<th>${inline(cell)}</th>`).join("")}</tr></thead><tbody>${body.join("")}</tbody></table>`,
      );
      continue;
    }
    const paragraph = [];
    while (index < lines.length && lines[index].trim() && !/^(#{1,3} |- |\d+\. |\|)/.test(lines[index])) {
      paragraph.push(lines[index]);
      index++;
    }
    html.push(`<p>${inline(paragraph.join(" "))}</p>`);
  }
  return { html: html.join("\n"), headings };
}

function frontMatter(text, file) {
  const match = /^---\n([\s\S]*?)\n---\n/.exec(text);
  if (!match) throw new Error(`${file}: no front matter`);
  const fields = Object.fromEntries(
    match[1].split("\n").map((line) => {
      const [key, ...rest] = line.split(":");
      return [key.trim(), rest.join(":").trim()];
    }),
  );
  for (const key of ["title", "pageTitle", "description", "order"]) {
    if (!fields[key]) throw new Error(`${file}: front matter needs ${key}`);
  }
  return { ...fields, order: Number(fields.order), body: text.slice(match[0].length) };
}

const href = (page) => `/matty/guide/${page.slug ? page.slug + "/" : ""}`;
export const canonical = (page) => `https://karyalabs.dev${href(page)}`;

// The guide's pages in navigation order.
export async function pages(dir) {
  const list = [];
  for (const file of (await readdir(dir)).filter((name) => name.endsWith(".md"))) {
    const { body, ...metadata } = frontMatter(await readFile(join(dir, file), "utf8"), file);
    const slug = file === "index.md" ? "" : file.replace(/\.md$/, "");
    if (slug && !/^[a-z0-9-]+$/.test(slug)) throw new Error(`${file}: invalid guide slug`);
    try {
      list.push({ ...metadata, slug, ...render(body) });
    } catch (error) {
      throw new Error(`${file}: ${error.message}`);
    }
  }
  list.sort((a, b) => a.order - b.order);
  for (const key of ["pageTitle", "description"]) {
    if (new Set(list.map((page) => page[key])).size !== list.length) {
      throw new Error(`Guide pages must have unique ${key} values`);
    }
  }
  const known = new Set(list.map(href));
  for (const page of list) {
    for (const [, href] of page.html.matchAll(/href="(\/matty\/guide\/[^"#]*)/g)) {
      if (!known.has(href)) throw new Error(`${page.slug || "index"}: no guide page at ${href}`);
    }
  }
  return list;
}

// One page of the guide, in the site's template.
export function page(current, all) {
  const nav = all
    .map((page) => {
      const here = page === current ? ' aria-current="page"' : "";
      return `<li><a href="${href(page)}"${here}>${escape(page.title)}</a></li>`;
    })
    .join("");
  const onPage = current.headings.length
    ? `<nav class="guide-toc" aria-label="On this page"><p>On this page</p><ul>${current.headings
        .map((heading) => `<li><a href="#${heading.id}">${heading.title}</a></li>`)
        .join("")}</ul></nav>`
    : "";
  const position = all.indexOf(current);
  const next = all[position + 1];
  const previous = all[position - 1];
  const pager = [
    previous ? `<a class="prev" href="${href(previous)}"><small>Previous</small>${escape(previous.title)}</a>` : "<span></span>",
    next ? `<a class="next" href="${href(next)}"><small>Next</small>${escape(next.title)}</a>` : "<span></span>",
  ].join("");
  const title = escape(current.pageTitle);
  const description = escape(current.description);
  const url = canonical(current);
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title}</title>
<meta name="description" content="${description}">
<link rel="canonical" href="${url}">
<meta property="og:type" content="article">
<meta property="og:title" content="${title}">
<meta property="og:description" content="${description}">
<meta property="og:url" content="${url}">
<meta property="og:image" content="https://karyalabs.dev/matty/og.png">
<meta name="twitter:card" content="summary_large_image">
<meta name="color-scheme" content="light dark">
<link rel="icon" href="/matty/matty-icon.svg" type="image/svg+xml">
<link rel="stylesheet" href="/matty/styles.css?v={{BUILD}}">
</head>
<body>
<a class="skip" href="#content">Skip to content</a>
<header class="nav"><div class="wrap nav-row">
  <div class="brands">{{MAKER}}<a class="brand" href="/matty/"><img src="/matty/matty-icon.svg" width="28" height="28" alt=""><span>Matty</span></a></div>
  <nav aria-label="Main"><a href="/matty/guide/">Guide</a><a href="/matty/#download">Download</a><a class="gh" href="https://github.com/karyalabs/matty">GitHub</a></nav>
</div></header>
<div class="wrap guide">
<nav class="guide-nav" aria-label="Guide"><p>Matty guide</p><ul>${nav}</ul></nav>
<main id="content" class="guide-body">
${current.html}
<nav class="guide-pager" aria-label="More of the guide">${pager}</nav>
<p class="guide-help">Something missing or wrong? <a href="https://github.com/karyalabs/matty/issues/new?template=bug.yml">Tell us on GitHub</a>.</p>
</main>
${onPage}
</div>
<footer class="foot"><div class="wrap foot-row">
  <a class="karya" href="https://github.com/karyalabs" aria-label="Karya Labs">{{KARYA_LOCKUP}}</a>
  <nav aria-label="Footer"><a href="/matty/">Home</a><a href="/matty/guide/">Guide</a><a href="https://github.com/karyalabs/matty/releases">All releases</a><a href="/matty/privacy">Privacy</a></nav>
</div></footer>
</body>
</html>
`;
}
