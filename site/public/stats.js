// One chart for every count the site publishes: installs (/matty/api/usage),
// downloads (/matty/api/downloads) and openings on the web (/matty/api/opens);
// worker.js has all three. The tiles pick what is counted, and the toggles
// pick the running total or each day, one line or several, and how far back.
const DAY = 864e5;
const fmt = (n) => n.toLocaleString("en");
const isoDay = (ms) => new Date(ms).toISOString().slice(0, 10);
const time = (day) => Date.parse(day + "T00:00:00Z");
const date = (day, options) => new Date(time(day)).toLocaleDateString("en", { timeZone: "UTC", ...options });
const short = (day) => date(day, { month: "short", day: "numeric" });
const long = (day) => date(day, { month: "long", day: "numeric", year: "numeric" });
const add = (counts, key, n) => counts.set(key, (counts.get(key) || 0) + n);
const $ = (sel) => document.querySelector(sel);

const el = (name, attributes = {}, ...children) => {
  const node = document.createElement(name);
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, value);
  node.append(...children);
  return node;
};
const svg = (name, attributes, text) => {
  const node = document.createElementNS("http://www.w3.org/2000/svg", name);
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, value);
  if (text !== undefined) node.textContent = text;
  return node;
};

const OTHER = "Other";
const OLDER = "Older";
const PLATFORMS = ["macOS", "Windows", "Linux"];
const OS = { macos: "macOS", windows: "Windows", linux: "Linux" };
const KIND = {
  mac: "macOS", "mac-zip": "macOS", windows: "Windows", "windows-zip": "Windows",
  deb: "Linux", rpm: "Linux", appimage: "Linux", "linux-tar": "Linux",
};
const byPlatform = { label: "Platform", key: (p) => p.platform };
const byVersion = { label: "Version", key: (p) => p.version };
const minor = (version) => version.split(".").slice(0, 2).join(".");

// `points` turns the API's rows into { day, each, total, platform, version }:
// `each` counts towards that day, `total` towards the running total.
const METRICS = {
  usage: {
    name: "Installs",
    noun: ["install", "installs"],
    api: "/matty/api/usage",
    splits: { platform: byPlatform, version: byVersion },
    // A copy changes version as it updates, so its version only means
    // something on a given day.
    onlyEach: "version",
    // No copy has an ID. In the first month of counting each one sent
    // `monthly` once, whether new or already installed; after it, only a new
    // copy hasn't been counted before.
    points(rows) {
      const firstMonth = rows[0]?.day.slice(0, 7);
      return rows.map((r) => ({
        day: r.day, each: r.daily, total: r.day.startsWith(firstMonth) ? r.monthly : r.new,
        platform: OS[r.os] || OTHER, version: minor(r.version),
      }));
    },
    tile: (points, yesterday) => `${fmt(sum(points, "each", (p) => p.day === yesterday))} used yesterday`,
    each: "used",
    total: (n, since) => [`${n} used at least once since ${since}`,
      "Each copy of Matty is counted once. The line climbs fastest in the first days because copies people already had were being counted for the first time."],
  },
  downloads: {
    name: "Downloads",
    noun: ["download", "downloads"],
    api: "/matty/api/downloads",
    splits: { platform: byPlatform, version: byVersion },
    points: (rows) => rows.filter((r) => !r.automated && Object.hasOwn(KIND, r.kind)).map((r) => ({
      day: r.day, each: r.count, total: r.count, platform: KIND[r.kind], version: minor(r.version),
    })),
    each: "from this site",
    total: (n, since) => [`${n} from this site since ${since}`, ""],
  },
  web: {
    name: "Web visits",
    noun: ["visit", "visits"],
    api: "/matty/api/opens",
    splits: { page: { label: "Demo or app", key: (p) => p.page } },
    points: (rows) => rows.filter((r) => !r.automated).map((r) => ({
      day: r.day, each: r.count, total: r.count, page: r.page === "demo" ? "Demo" : "Web app",
    })),
    each: "to the web app and the demo",
    total: (n, since) => [`${n} to the web app and the demo since ${since}`,
      "Someone who opens the demo five times counts five times."],
  },
};
// Links from before the page was one chart.
const OLD_HASH = { site: "downloads", github: "downloads" };

const sum = (points, key, test = () => true) => points.reduce((s, p) => s + (test(p) ? p[key] : 0), 0);
const count = (metric, n) => `${fmt(n)} ${metric.noun[n === 1 ? 0 : 1]}`;

const fromHash = () => {
  const hash = location.hash.slice(1);
  const id = OLD_HASH[hash] || hash;
  return Object.hasOwn(METRICS, id) ? id : "usage";
};
const state = { metric: fromHash(), view: "total", split: "none", range: "all" };
const loaded = {}; // metric id → { points } or { error }

// The lines to draw: [{ name, tone, values }], one value per day. A tone is a
// colour that stays with its platform or version whichever lines are shown.
function series(points, metric, days) {
  const split = metric.splits[state.split];
  const nameOf = split ? split.key : () => metric.name;
  let names = [...new Set(points.map(nameOf))];
  let tone = () => 0;
  let group = nameOf;
  if (state.split === "platform") {
    names = [...PLATFORMS, OTHER].filter((n) => names.includes(n));
    tone = (name) => (name === OTHER ? "rest" : PLATFORMS.indexOf(name));
  } else if (state.split === "version") {
    const oldestFirst = names.sort((a, b) => a.localeCompare(b, "en", { numeric: true }));
    const newest = oldestFirst.slice(-3).reverse();
    tone = (name) => (name === OLDER ? "rest" : oldestFirst.indexOf(name) % 3);
    group = (p) => (newest.includes(p.version) ? p.version : OLDER);
    names = oldestFirst.length > 3 ? [...newest, OLDER] : newest;
  } else if (split) {
    names.sort();
    tone = (name) => names.indexOf(name);
  }
  return names.map((name) => {
    const counts = new Map();
    for (const p of points) if (group(p) === name) add(counts, p.day, p[state.view]);
    let running = 0;
    const values = days.map((d) => (state.view === "total" ? (running += counts.get(d) || 0) : counts.get(d) || 0));
    return { name, tone: tone(name), values };
  });
}

// Round steps, so the axis reads 0, 20, 40 and never 0, 17, 34.
function ticks(max) {
  const rough = Math.max(1, max) / 4;
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = Math.max(1, [1, 2, 5, 10].map((m) => m * power).find((s) => s >= rough));
  return Array.from({ length: Math.ceil(Math.max(1, max) / step) + 1 }, (_, i) => i * step);
}

let chart; // what is on screen, for the pointer and the arrow keys

function drawChart() {
  const root = $("[data-chart]");
  root.replaceChildren();
  if (!chart) return;
  const { days, lines } = chart;
  const width = root.clientWidth;
  const height = width < 560 ? 240 : 320;
  const marks = ticks(Math.max(...lines.flatMap((l) => l.values)));
  const top = marks.at(-1);
  const left = 12 + fmt(top).length * 8;
  const right = 12;
  const x = (i) => (days.length === 1 ? (left + width - right) / 2 : left + (i / (days.length - 1)) * (width - left - right));
  const y = (n) => 12 + (1 - n / top) * (height - 12 - 30);
  const plot = svg("svg", { width, height, viewBox: `0 0 ${width} ${height}`, role: "img", tabindex: 0, "aria-label": chart.label });

  for (const n of marks) {
    plot.append(svg("line", { class: n ? "grid-line" : "base-line", x1: left, x2: width - right, y1: y(n), y2: y(n) }));
    plot.append(svg("text", { x: left - 10, y: y(n) + 4, "text-anchor": "end" }, fmt(n)));
  }
  const last = days.length - 1;
  const every = Math.max(1, Math.ceil(last / Math.max(1, Math.floor((width - left) / 100))));
  for (let i = last; i >= 0; i -= every) {
    const anchor = i === last && last ? "end" : x(i) < left + 20 ? "start" : "middle";
    plot.append(svg("text", { x: x(i), y: height - 6, "text-anchor": anchor }, i === last ? "Today" : short(days[i])));
  }

  const path = (values, from, to) => values.slice(from, to + 1).map((n, i) => `${i ? "L" : "M"}${x(from + i)} ${y(n)}`).join("");
  if (lines.length === 1) {
    plot.append(svg("path", { class: "wash", d: `${path(lines[0].values, 0, last)}L${x(last)} ${y(0)}L${x(0)} ${y(0)}Z` }));
  }
  // Today isn't over, so a day-by-day line reaches it dashed.
  const solid = state.view === "each" && last ? last - 1 : last;
  for (const line of [...lines].reverse()) {
    // A version's line starts when the version does, not flat along zero.
    const start = Math.min(solid, Math.max(0, line.values.findIndex((n) => n > 0) - 1));
    plot.append(svg("path", { class: `line tone-${line.tone}`, d: path(line.values, start, solid) }));
    if (solid < last) plot.append(svg("path", { class: `line today tone-${line.tone}`, d: path(line.values, solid, last) }));
    plot.append(svg("circle", { class: `dot tone-${line.tone}`, cx: x(last), cy: y(line.values[last]), r: 4 }));
  }

  const hair = svg("line", { class: "hair", y1: 12, y2: y(0), visibility: "hidden" });
  const dots = lines.map((l) => svg("circle", { class: `dot tone-${l.tone}`, r: 5, visibility: "hidden" }));
  plot.append(hair, ...dots);
  const tip = el("div", { class: "chart-tip", hidden: "" });
  let at = null;
  const point = (i) => {
    at = i;
    for (const mark of [hair, ...dots]) mark.setAttribute("visibility", i === null ? "hidden" : "visible");
    tip.hidden = i === null;
    if (i === null) return;
    hair.setAttribute("x1", x(i));
    hair.setAttribute("x2", x(i));
    dots.forEach((dot, n) => { dot.setAttribute("cx", x(i)); dot.setAttribute("cy", y(lines[n].values[i])); });
    tip.replaceChildren(
      el("p", {}, i === last ? "Today so far" : date(days[i], { weekday: "short", month: "short", day: "numeric" })),
      ...lines.map((l) => el("div", {}, el("i", { class: `tone-${l.tone}` }), el("b", {}, fmt(l.values[i])), el("span", {}, l.name))),
    );
    const wide = tip.offsetWidth;
    const beside = x(i) + 14 + wide > width ? x(i) - 14 - wide : x(i) + 14;
    tip.style.setProperty("left", `${Math.max(0, beside)}px`);
  };
  const nearest = (event) => {
    const across = event.clientX - plot.getBoundingClientRect().left;
    point(Math.min(last, Math.max(0, Math.round(((across - left) / (width - left - right)) * last))));
  };
  plot.addEventListener("pointermove", nearest);
  plot.addEventListener("pointerdown", nearest);
  plot.addEventListener("pointerleave", () => point(null));
  plot.addEventListener("blur", () => point(null));
  plot.addEventListener("keydown", (event) => {
    const to = { ArrowLeft: (at ?? last + 1) - 1, ArrowRight: (at ?? last - 1) + 1, Home: 0, End: last }[event.key];
    if (event.key === "Escape") point(null);
    if (to === undefined) return;
    event.preventDefault();
    point(Math.min(last, Math.max(0, to)));
  });
  root.append(plot, tip);
}

const toggle = (name, options) => {
  const group = $(`[data-toggle="${name}"]`);
  group.hidden = options.length < 2;
  // Reused buttons keep the keyboard's focus.
  options.forEach(([value, label], i) => {
    const button = group.children[i] || group.appendChild(el("button", { type: "button" }));
    button.dataset.value = value;
    button.textContent = label;
    button.setAttribute("aria-pressed", String(state[name] === value));
  });
  while (group.children.length > options.length) group.lastChild.remove();
};

function render() {
  const metric = METRICS[state.metric];
  const now = Date.now();
  const today = isoDay(now);
  const yesterday = isoDay(now - DAY);
  const weekAgo = isoDay(now - 6 * DAY);

  for (const [id, m] of Object.entries(METRICS)) {
    const tile = $(`[data-metric="${id}"]`);
    tile.setAttribute("aria-pressed", String(id === state.metric));
    const { points, error } = loaded[id] || {};
    tile.querySelector("b").textContent = points ? fmt(sum(points, "total")) : error ? "–" : "…";
    tile.querySelector("small").textContent = !points ? "" : m.tile ? m.tile(points, yesterday)
      : `${fmt(sum(points, "each", (p) => p.day >= weekAgo))} in the last 7 days`;
  }

  const { points, error } = loaded[state.metric] || {};
  const ready = points?.length > 0;
  $("[data-panel]").hidden = !ready;
  const status = $("[data-status]");
  status.hidden = ready;
  status.textContent = error ? `Could not load this count (${error}).` : points ? "Nothing counted yet." : "Loading…";
  if (!ready) return;

  const first = points[0].day;
  const all = Array.from({ length: Math.max(0, Math.round((time(today) - time(first)) / DAY)) + 1 }, (_, i) => isoDay(time(first) + i * DAY));
  toggle("view", [["total", "Total"], ["each", "Each day"]]);
  toggle("split", [["none", "All"], ...Object.entries(metric.splits).map(([id, s]) => [id, s.label])]);
  toggle("range", all.length > 30 ? [["all", "All time"], ["30", "30 days"]] : []);

  const from = state.range === "30" ? Math.max(0, all.length - 30) : 0;
  const days = all.slice(from);
  const lines = series(points, metric, all).map((l) => ({ ...l, values: l.values.slice(from) }));

  const on = (day) => sum(points, "each", (p) => p.day === day);
  const [headline, note] = state.view === "total"
    ? metric.total(count(metric, sum(points, "total")), long(first))
    : [`${count(metric, on(yesterday))} ${metric.each} yesterday`, `${fmt(on(today))} so far today. Days are UTC.`];
  $("[data-headline]").textContent = headline;
  $("[data-note]").textContent = note;

  $("[data-legend]").replaceChildren(...(lines.length < 2 ? [] : lines.map((l) =>
    el("li", {}, el("i", { class: `tone-${l.tone}` }), l.name, el("b", {}, fmt(l.values.at(state.view === "each" && days.length > 1 ? -2 : -1)))))));
  $("[data-legend]").hidden = lines.length < 2;

  chart = { days, lines, label: `Line chart. ${headline}. Use the arrow keys to read each day, or the table below.` };
  drawChart();

  const row = (tag, cells) => el("tr", {}, ...cells.map((c, i) => el(tag, i ? { class: "n" } : {}, c)));
  $("[data-table]").replaceChildren(el("table", {},
    el("thead", {}, row("th", ["Day", ...lines.map((l) => l.name)])),
    el("tbody", {}, ...days.map((d, i) => row("td", [d, ...lines.map((l) => fmt(l.values[i]))])).reverse())));

  $("[data-github]").hidden = state.metric !== "downloads";
  if (state.metric === "downloads") github();
}

// GitHub's own counter has no days, so it can't be a line. It is read by the
// visitor's browser, once, and only when Downloads is looked at.
let asked = false;
async function github() {
  if (asked) return;
  asked = true;
  const installer = /\.(dmg|msi|deb|rpm|AppImage)$|-windows-x86_64\.zip$|-linux-x86_64\.tar\.gz$/;
  try {
    let total = 0;
    for (let page = 1; page <= 5; page++) {
      const res = await fetch(`https://api.github.com/repos/karyalabs/matty/releases?per_page=100&page=${page}`, { headers: { Accept: "application/vnd.github+json" } });
      if (!res.ok) return;
      const releases = await res.json();
      for (const release of releases) for (const file of release.assets) if (installer.test(file.name)) total += file.download_count;
      if (releases.length < 100) break;
    }
    $("[data-github]").textContent = `GitHub's own counter says ${fmt(total)}. It has no dates, and it includes bots and downloads that never came through this site.`;
  } catch {
    // The line is an extra; without it the page is still whole.
  }
}

function pick(name, value) {
  state[name] = value;
  const metric = METRICS[state.metric];
  if (name === "metric") history.replaceState(null, "", `#${value}`);
  if (!Object.hasOwn(metric.splits, state.split)) state.split = "none";
  if (metric.onlyEach === state.split && state.view === "total") {
    if (name === "split") state.view = "each";
    else state.split = "none";
  }
  render();
}

for (const tile of document.querySelectorAll("[data-metric]")) tile.addEventListener("click", () => pick("metric", tile.dataset.metric));
for (const group of document.querySelectorAll("[data-toggle]")) {
  group.addEventListener("click", (event) => {
    const button = event.target.closest("button");
    if (button) pick(group.dataset.toggle, button.dataset.value);
  });
}
addEventListener("hashchange", () => pick("metric", fromHash()));
let width = 0;
new ResizeObserver(([entry]) => {
  if (entry.contentRect.width === width) return;
  width = entry.contentRect.width;
  drawChart();
}).observe($("[data-chart]"));

render();
for (const [id, metric] of Object.entries(METRICS)) {
  fetch(metric.api)
    .then((res) => (res.ok ? res.json() : Promise.reject(new Error(`the counter answered ${res.status}`))))
    .then((rows) => { loaded[id] = { points: metric.points(rows) }; })
    .catch((e) => { loaded[id] = { error: e.message }; })
    .then(render);
}
