// Points the hero's download button at this computer's build. Nothing here is
// sent anywhere: the guess stays in the page.
(() => {
  // karyalabs.dev/matty/ was the web app before the app moved to /matty/app/.
  // A link with the app's own options (?demo=0, ?preview=1 and so on) still
  // means the app, so it goes there.
  if (/[?&](demo|preview|backend|threads|sw)=/.test(location.search)) {
    location.replace("/matty/app/" + location.search + location.hash);
    return;
  }
  // The only local preference is an explicit opt-out. Never store a visitor ID.
  function updateCounting() {
    let excluded = location.hash === "#exclude-me";
    try {
      if (excluded) localStorage.setItem("matty.excludeDownloads", "1");
      if (location.hash === "#include-me") localStorage.removeItem("matty.excludeDownloads");
      excluded = localStorage.getItem("matty.excludeDownloads") === "1";
    } catch { /* Storage can be disabled. Still honor the current fragment. */ }
    for (const link of document.querySelectorAll('a[href^="/matty/download/"]')) {
      const url = new URL(link.href);
      if (excluded) url.searchParams.set("count", "0");
      else url.searchParams.delete("count");
      link.href = url.href;
    }
  }
  // Run after the hero button gets its platform-specific target.
  queueMicrotask(updateCounting);
  addEventListener("hashchange", updateCounting);
  addEventListener("pageshow", updateCounting);

  const ua = navigator.userAgent;
  const platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
  let os = null;
  if (/iPhone|iPad|iPod|Android/i.test(ua)) os = "web";
  else if (/Mac/i.test(platform) || /Macintosh/.test(ua)) os = "mac";
  else if (/Win/i.test(platform) || /Windows/.test(ua)) os = "windows";
  else if (/Linux|X11|CrOS/i.test(platform + ua)) os = /CrOS/.test(ua) ? "web" : "linux";

  const nav = document.querySelector(".nav");
  const onScroll = () => nav && nav.classList.toggle("scrolled", window.scrollY > 4);
  addEventListener("scroll", onScroll, { passive: true });
  onScroll();

  // Once a download is on its way, ask for a star, once per visit to the page.
  // The click itself is left alone, and nothing is stored or sent.
  const thanks = document.querySelector("[data-thanks-card]");
  if (thanks) {
    let asked = false;
    document.addEventListener("click", (event) => {
      const link = event.target.closest('a[href*="/matty/download/"]');
      if (!link || asked || link.pathname.endsWith("/checksums")) return;
      asked = true;
      setTimeout(() => { thanks.hidden = false; }, 800);
    });
    thanks.addEventListener("click", (event) => {
      if (event.target.closest("a, button")) thanks.hidden = true;
    });
  }

  // The speed race: each bar takes the time that was measured, or ten times
  // that. The numbers are in the page, so nothing is lost without this.
  const race = document.querySelector("[data-race]");
  if (race) {
    const lanes = [...race.querySelectorAll("[data-ms]")].map((bar) => ({
      bar, ms: Number(bar.dataset.ms), label: bar.closest(".lane").querySelector("[data-ms-label]"),
    }));
    let frame = 0;
    const run = (slow) => {
      cancelAnimationFrame(frame);
      const start = performance.now();
      const tick = (now) => {
        const t = Math.max(0, (now - start) / slow);
        for (const { bar, ms, label } of lanes) {
          bar.style.transform = `scaleX(${Math.min(1, t / ms)})`;
          label.textContent = String(Math.round(Math.min(t, ms)));
        }
        if (lanes.some(({ ms }) => t < ms)) frame = requestAnimationFrame(tick);
      };
      frame = requestAnimationFrame(tick);
    };
    race.querySelector("[data-race-go]").hidden = false;
    for (const b of race.querySelectorAll("[data-slow]")) b.addEventListener("click", () => run(Number(b.dataset.slow)));
    const seen = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      seen.disconnect();
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches) run(1);
    }, { threshold: 0.7 });
    seen.observe(race);
  }

  // The 3D blocks: 1,024 of them build the logo, then run down the page as a
  // plaited thread and knit each screenshot. The code is shared by the Karya
  // Labs sites and served from karyalabs.dev/stage/ (karyalabs/karyalabs.dev,
  // src/stage). It loads once the page is idle, and not with reduced motion,
  // data saving, or neither WebGPU nor WebGL 2; without it every picture is
  // simply there.
  const motion = document.querySelector("[data-motion]");
  if (motion && !matchMedia("(prefers-reduced-motion: reduce)").matches && ("gpu" in navigator || "WebGL2RenderingContext" in window)) {
    const KEY = "karya-motion";
    const meter = document.querySelector("[data-meter]");
    let stage = null;
    const wanted = () => { try { return localStorage.getItem(KEY) !== "off"; } catch { return true; } };
    // Blocks on their way from the hub or gpuicn, which don't wait.
    const coming = () => { try { return !!sessionStorage.getItem("karya-blocks"); } catch { return false; } };
    const show = (on) => {
      motion.hidden = false;
      motion.setAttribute("aria-pressed", String(on));
      motion.querySelector("span").textContent = on ? "Motion on" : "Motion off";
      meter.hidden = !on;
    };
    const start = async () => {
      try { stage = (await import("/stage/1/stage.js")).start(); } catch { return; }
      show(true);
    };
    if (!wanted()) show(false);
    else if (coming()) start();
    else if (!navigator.connection?.saveData) {
      const soon = () => (window.requestIdleCallback ? requestIdleCallback(start, { timeout: 1200 }) : setTimeout(start, 200));
      if (document.readyState === "complete") soon();
      else addEventListener("load", soon, { once: true });
    }
    motion.addEventListener("click", () => {
      try { localStorage.setItem(KEY, stage ? "off" : "on"); } catch { /* The choice lasts for this page. */ }
      if (stage) { stage.stop(); stage = null; show(false); } else start();
    });
    let shown = 0;
    document.addEventListener("stage:frame", ({ detail: s }) => {
      const now = performance.now();
      if (now - shown < 180 && !s.asleep) return;
      shown = now;
      const text = `${s.blocks.toLocaleString("en")} blocks on ${s.engine}, ${s.script.toFixed(1)} ms of script a frame. ${s.asleep ? "Asleep until you move." : "Drawing."}`;
      if (meter.textContent !== text) meter.textContent = text;
    });
  }

  if (!os) return;
  const button = document.querySelector("[data-primary]");
  const label = document.querySelector("[data-primary-label]");
  const note = document.querySelector("[data-primary-note]");
  const card = document.querySelector(`.platform[data-os="${os}"]`);
  if (card) card.classList.add("detected");
  const choices = {
    mac: ["/matty/download/mac", "Download for macOS", "macOS 13 or later, Apple silicon and Intel."],
    windows: ["/matty/download/windows", "Download for Windows (preview)", "A preview for Windows on x86_64. It installs without an administrator prompt."],
    linux: ["/matty/download/deb", "Download .deb for Linux", "Debian and Ubuntu. Fedora, AppImage and more are below."],
    web: ["/matty/app/", "Open Matty in your browser", "Matty runs on desktops and in the browser."],
  };
  const [href, text, sub] = choices[os];
  if (button && label) {
    button.href = href;
    button.classList.toggle("web", os === "web");
    label.textContent = text;
  }
  if (note) {
    note.innerHTML = "";
    note.append(sub + " ");
    const other = document.createElement("a");
    other.href = "#download";
    other.textContent = "Other platforms";
    note.append(other);
  }
})();
