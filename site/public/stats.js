// The app's usage count (/api/usage), openings of the web app and the demo
// (/api/opens), the site's own download counter
// (/api/downloads, see worker.js for all three), then GitHub's per-file download
// counters for every Matty release. Each section shows the same shapes:
// headline tiles, a 30-day chart where there are days, breakdowns as bars,
// and every number as a table under a disclosure.
const fmt = (n) => n.toLocaleString("en");
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const $ = (sel) => document.querySelector(sel);
const sum = (rows, key) => rows.reduce((s, r) => s + r[key], 0);
const byNewest = (a, b) => b.localeCompare(a, "en", { numeric: true });
// The site's Content-Security-Policy blocks style attributes in markup, so a
// bar carries its length as data-size and gets it as --size from here.
const draw = (sel, html) => {
  const el = $(sel);
  el.innerHTML = html;
  for (const bar of el.querySelectorAll("[data-size]")) bar.style.setProperty("--size", `${bar.dataset.size}%`);
};
const DAY = 864e5;
const isoDay = (ms) => new Date(ms).toISOString().slice(0, 10);
const short = (day) => new Date(day + "T00:00:00Z").toLocaleDateString("en", { month: "short", day: "numeric", timeZone: "UTC" });

const table = (head, rows, foot) =>
  `<table><thead><tr>${head.map((h, i) => `<th${i ? ' class="n"' : ""}>${h}</th>`).join("")}</tr></thead>` +
  `<tbody>${rows.map((r) => `<tr>${r.map((c, i) => `<td${i ? ' class="n"' : ""}>${c}</td>`).join("")}</tr>`).join("")}</tbody>` +
  (foot ? `<tfoot><tr>${foot.map((c, i) => `<th${i ? ' class="n"' : ""}>${c}</th>`).join("")}</tr></tfoot>` : "") +
  `</table>`;

// Headline numbers: [label, value, note?].
const tiles = (items) => items.map(([label, value, note]) =>
  `<div><dt>${label}</dt><dd><b>${fmt(value)}</b>${note ? `<span>${note}</span>` : ""}</dd></div>`).join("");

// One bar per UTC day for the last 30 days, today on the right, empty days
// included so gaps read as gaps.
const dayChart = (counts, noun) => {
  const today = Date.parse(isoDay(Date.now()));
  const days = Array.from({ length: 30 }, (_, i) => isoDay(today - (29 - i) * DAY));
  const max = Math.max(1, ...days.map((d) => counts.get(d) || 0));
  const bars = days.map((d) => {
    const n = counts.get(d) || 0;
    const tip = `${short(d)}: ${fmt(n)} ${noun}`;
    return `<li data-size="${(n / max) * 100}" data-tip="${tip}" title="${tip}"${n ? "" : ' class="zero"'}><span></span></li>`;
  }).join("");
  return `<div class="day-chart" role="img" aria-label="${noun} each day for the last 30 days, up to ${fmt(max)} a day">` +
    `<span class="y">${fmt(max)}</span><ol>${bars}</ol>` +
    `<div class="x"><span>${short(days[0])}</span><span>${short(days[15])}</span><span>Today</span></div></div>`;
};

// A labelled bar per row, longest first unless `keepOrder`; widths share one scale.
const barList = (rows, keepOrder) => {
  const list = keepOrder ? rows : [...rows].sort((a, b) => b[1] - a[1]);
  if (!list.length) return `<p class="empty">Nothing yet.</p>`;
  const max = Math.max(1, ...list.map((r) => r[1]));
  return `<ul class="bar-list">${list.map(([label, n]) =>
    `<li><span class="label">${label}</span><span class="track"><span data-size="${(n / max) * 100}"></span></span><span class="n">${fmt(n)}</span></li>`).join("")}</ul>`;
};

const show = (name, error) => {
  const status = $(`[data-${name}-status]`);
  if (error) { status.textContent = error; return; }
  status.hidden = true;
  $(`[data-${name}]`).hidden = false;
};

// Rows are per day, platform, version and signed-in: `daily` installs used
// that day, of which `new` were new, `weekly` the first this week (Monday,
// UTC) and `monthly` the first this month.
(async () => {
  const OS = { macos: "macOS", windows: "Windows", linux: "Linux", web: "Web", ios: "iOS" };
  const os = (r) => OS[r.os] || esc(r.os);
  const monday = (day) => {
    const d = new Date(day + "T00:00:00Z");
    d.setUTCDate(d.getUTCDate() - ((d.getUTCDay() + 6) % 7));
    return d.toISOString().slice(0, 10);
  };
  try {
    const res = await fetch("/matty/api/usage");
    if (!res.ok) throw new Error(`the counter answered ${res.status}`);
    const rows = await res.json();
    if (!rows.length) return show("usage", "No counts yet.");
    const today = isoDay(Date.now());
    const yesterday = isoDay(Date.now() - DAY);
    const on = (day) => rows.filter((r) => r.day === day);
    const week = rows.filter((r) => monday(r.day) === monday(today));
    const month = rows.filter((r) => r.day.slice(0, 7) === today.slice(0, 7));
    $("[data-usage-tiles]").innerHTML = tiles([
      ["Yesterday", sum(on(yesterday), "daily"), `${fmt(sum(on(today), "daily"))} so far today`],
      ["This week", sum(week, "weekly")],
      ["This month", sum(month, "monthly"), `${fmt(sum(month.filter((r) => r.signed_in), "monthly"))} signed in`],
      ["New this month", sum(month, "new")],
    ]);

    const daily = new Map();
    for (const r of rows) daily.set(r.day, (daily.get(r.day) || 0) + r.daily);
    draw("[data-usage-chart]", dayChart(daily, "installs used"));

    const platforms = [...new Set(rows.map(os))].sort();
    draw("[data-usage-platforms]", barList(platforms.map((p) => [p, sum(month.filter((r) => os(r) === p), "monthly")])));

    const days = [...daily.keys()].sort().reverse();
    const latest = days.find((d) => d !== today) || today;
    $("[data-usage-version-day]").textContent = latest === today ? "today so far" : latest === yesterday ? "yesterday" : short(latest);
    const byVersion = new Map();
    for (const r of on(latest)) byVersion.set(r.version, (byVersion.get(r.version) || 0) + r.daily);
    draw("[data-usage-versions]", barList([...byVersion.keys()].sort(byNewest).map((v) => [esc(v), byVersion.get(v)]), true));

    const months = [...new Set(rows.map((r) => r.day.slice(0, 7)))].sort().reverse();
    $("[data-usage-tables]").innerHTML =
      `<h3>Each month</h3>` + table(
        ["Month", "Installs used", "Signed in", ...platforms, "New"],
        months.map((m) => {
          const these = rows.filter((r) => r.day.startsWith(m));
          return [m, fmt(sum(these, "monthly")), fmt(sum(these.filter((r) => r.signed_in), "monthly")),
            ...platforms.map((p) => fmt(sum(these.filter((r) => os(r) === p), "monthly"))),
            fmt(sum(these, "new"))];
        }),
      ) +
      `<h3>Each day</h3>` + table(
        ["Day", "Installs used", "Signed in", "New"],
        days.slice(0, 30).map((d) => [d, fmt(sum(on(d), "daily")), fmt(sum(on(d).filter((r) => r.signed_in), "daily")), fmt(sum(on(d), "new"))]),
      );
    show("usage");
  } catch (e) {
    show("usage", `Could not load the usage count (${e.message}).`);
  }
})();

(async () => {
  try {
    const res = await fetch("/matty/api/opens");
    if (!res.ok) throw new Error(`the counter answered ${res.status}`);
    const rows = await res.json();
    if (!rows.length) return show("web", "No openings counted yet.");
    const people = rows.filter((r) => !r.automated);
    const cutoff = isoDay(Date.now() - 29 * DAY);
    const recent = people.filter((r) => r.day >= cutoff);
    const of = (list, page) => sum(list.filter((r) => r.page === page), "count");
    $("[data-web-tiles]").innerHTML = tiles([
      ["Demo", of(recent, "demo"), "last 30 days"],
      ["Web app", of(recent, "app"), "last 30 days"],
      ["All openings", sum(people, "count"), `since ${short(rows[0].day)}`],
      ["Automated", sum(rows.filter((r) => r.automated), "count"), "not counted above"],
    ]);
    const byDay = new Map();
    for (const r of people) byDay.set(r.day, (byDay.get(r.day) || 0) + r.count);
    draw("[data-web-chart]", dayChart(byDay, "openings"));
    $("[data-web-tables]").innerHTML = table(
      ["Day", "Demo", "Web app"],
      [...byDay.keys()].sort().reverse().slice(0, 30).map((d) => {
        const these = people.filter((r) => r.day === d);
        return [d, fmt(of(these, "demo")), fmt(of(these, "app"))];
      }),
    );
    show("web");
  } catch (e) {
    show("web", `Could not load the web counts (${e.message}).`);
  }
})();

(async () => {
  const PLATFORM = {
    mac: "macOS", "mac-zip": "macOS", windows: "Windows", "windows-zip": "Windows",
    deb: "Linux", rpm: "Linux", appimage: "Linux", "linux-tar": "Linux",
  };
  const platforms = ["macOS", "Windows", "Linux"];
  try {
    const res = await fetch("/matty/api/downloads");
    if (!res.ok) throw new Error(`the counter answered ${res.status}`);
    const rows = await res.json();
    const people = rows.filter((r) => !r.automated && Object.hasOwn(PLATFORM, r.kind));
    if (!people.length) return show("site", "No downloads counted yet.");
    const automated = rows.filter((r) => r.automated).reduce((s, r) => s + r.count, 0);
    const since = rows[0].day;
    const cutoff = isoDay(Date.now() - 29 * DAY);

    const byDay = new Map();
    for (const r of people) byDay.set(r.day, (byDay.get(r.day) || 0) + r.count);
    const byVersion = new Map();
    for (const r of people) {
      const row = byVersion.get(r.version) || Object.fromEntries(platforms.map((p) => [p, 0]));
      row[PLATFORM[r.kind]] += r.count;
      byVersion.set(r.version, row);
    }
    const versions = [...byVersion.keys()].sort(byNewest);
    const versionTotal = (v) => platforms.reduce((s, p) => s + byVersion.get(v)[p], 0);
    const platformTotal = (p) => versions.reduce((s, v) => s + byVersion.get(v)[p], 0);

    $("[data-site-tiles]").innerHTML = tiles([
      ["By people", sum(people, "count"), `since ${short(since)}`],
      ["Last 30 days", sum(people.filter((r) => r.day >= cutoff), "count")],
      ["Automated", automated, "not counted above"],
    ]);
    draw("[data-site-chart]", dayChart(byDay, "downloads"));
    draw("[data-site-platforms]", barList(platforms.map((p) => [p, platformTotal(p)])));
    draw("[data-site-versions]", barList(versions.slice(0, 5).map((v) => [esc(v), versionTotal(v)]), true));
    $("[data-site-tables]").innerHTML =
      `<h3>Each version</h3>` + table(
        ["Version", ...platforms, "All"],
        versions.map((v) => [esc(v), ...platforms.map((p) => fmt(byVersion.get(v)[p])), fmt(versionTotal(v))]),
        ["All versions", ...platforms.map((p) => fmt(platformTotal(p))), fmt(sum(people, "count"))],
      ) +
      `<h3>Each day</h3>` + table(
        ["Day", "Downloads"],
        [...byDay.keys()].sort().reverse().slice(0, 30).map((d) => [d, fmt(byDay.get(d))]),
      );
    show("site");
  } catch (e) {
    show("site", `Could not load the site's counts (${e.message}).`);
  }
})();

(async () => {
  const kinds = [
    ["macOS", (n) => n.endsWith(".dmg")],
    ["Windows", (n) => n.endsWith(".msi") || n.endsWith("-windows-x86_64.zip")],
    ["Linux", (n) => /\.(deb|rpm|AppImage)$/.test(n) || n.endsWith("-linux-x86_64.tar.gz")],
    ["Mac updates", (n) => n.endsWith("-macos-universal.zip")],
  ];
  try {
    const releases = [];
    for (let page = 1; page <= 5; page++) {
      const r = await fetch(`https://api.github.com/repos/karyalabs/matty/releases?per_page=100&page=${page}`, { headers: { Accept: "application/vnd.github+json" } });
      if (!r.ok) throw new Error(`GitHub answered ${r.status}`);
      const batch = await r.json();
      releases.push(...batch.filter((x) => !x.draft));
      if (batch.length < 100) break;
    }
    if (!releases.length) return show("github", "No releases yet.");
    const rows = releases.map((rel) => {
      const counts = kinds.map(([, test]) => rel.assets.filter((a) => test(a.name)).reduce((s, a) => s + a.download_count, 0));
      return { tag: esc(rel.tag_name), url: esc(rel.html_url), date: rel.published_at ? rel.published_at.slice(0, 10) : "", counts };
    });
    const sums = kinds.map((_, i) => rows.reduce((s, r) => s + r.counts[i], 0));
    const installers = (counts) => counts[0] + counts[1] + counts[2];

    $("[data-github-tiles]").innerHTML = tiles([
      ["Installers", installers(sums), `across ${fmt(rows.length)} releases`],
      ["Latest release", installers(rows[0].counts), rows[0].tag],
      ["Mac updates", sums[3], "fetched by the updater"],
    ]);
    draw("[data-github-platforms]", barList(kinds.slice(0, 3).map(([k], i) => [k, sums[i]])));
    draw("[data-github-releases]", barList(rows.slice(0, 5).map((r) => [r.tag, installers(r.counts)]), true));
    $("[data-github-table]").innerHTML = table(
      ["Release", ...kinds.map(([k]) => k)],
      rows.map((r) => [`<a href="${r.url}">${r.tag}</a> <span class="fine">${r.date}</span>`, ...r.counts.map(fmt)]),
      ["All releases", ...sums.map(fmt)],
    );
    show("github");
  } catch (e) {
    show("github", `Could not load the counts (${e.message}). GitHub allows 60 requests an hour from one address; try again later.`);
  }
})();
