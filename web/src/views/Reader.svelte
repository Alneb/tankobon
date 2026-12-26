<script>
  // The reader. Paged (right to left, left to right, vertical) or a strip (webtoon, or pages with gaps).
  // - Turning: tap zones (Mihon's layouts, kept as data), swipes, keys (arrows follow the reading direction, N/P
  //   change chapter, M the menu, F full screen).
  // - Wide screens can show two pages side by side; phones can split a wide page into its two halves.
  // - Pages load in Mihon's order: this one, the next few, the one before, then the rest of the chapter one by one.
  // - Where you are is saved 2 s after you settle (at once on the last page and on leaving); the last page marks
  //   the chapter read.
  // - The reading mode belongs to the series; everything else is this browser's.
  import { api, pageUrl, chLabel, widthFor } from "../lib/api.js";
  import { base, ownReading } from "../lib/base.js";
  import { navigate } from "../lib/router.svelte.js";
  import Icon from "../lib/Icon.svelte";
  import Sheet from "../lib/Sheet.svelte";
  import { work, missing, viewOf, applyView } from "../lib/chapters.js";
  import { onDestroy } from "svelte";

  /** @type {{ chapter: number, start: string|null }} */
  let { chapter, start } = $props();

  const MODES = /** @type {const} */ (["rtl", "ltr", "vertical", "webtoon", "gaps"]);
  /** @type {Record<string, string>} */
  const MODE_NAMES = { rtl: "Right to left", ltr: "Left to right", vertical: "Vertical pages", webtoon: "Webtoon", gaps: "Continuous vertical" };
  /** @type {Record<string, string>} */
  const MODE_ICONS = { rtl: "back", ltr: "next", vertical: "down", webtoon: "strip", gaps: "strip" };
  const FITS = /** @type {const} */ (["screen", "width", "height", "original"]);
  /** @type {Record<string, string>} */
  const FIT_NAMES = { screen: "Fit screen", width: "Fit width", height: "Fit height", original: "Original size" };
  /** @type {Record<string, string>} */
  const LAYOUT_NAMES = { auto: "Default for the mode", rl: "Right and left", l: "L-shaped", kindle: "Kindle-ish", edge: "Edge", off: "Off (menu only)" };

  /**
   * Tap zones: [x, y, w, h] in fractions of the screen and what a tap there does. "left"/"right" follow the reading
   * direction; anything outside every zone opens the menu.
   * @type {Record<string, [number[], "prev"|"next"|"left"|"right"|"menu"][]>}
   */
  const ZONES = {
    rl: [[[0, 0, 0.33, 1], "left"], [[0.67, 0, 0.33, 1], "right"]],
    l: [[[0, 0, 1, 0.33], "prev"], [[0, 0.33, 0.33, 0.34], "prev"], [[0.67, 0.33, 0.33, 0.34], "next"], [[0, 0.67, 1, 0.33], "next"]],
    kindle: [[[0, 0, 1, 0.33], "menu"], [[0, 0.33, 0.33, 0.67], "prev"], [[0.33, 0.33, 0.67, 0.67], "next"]],
    edge: [[[0, 0, 0.33, 1], "next"], [[0.67, 0, 0.33, 1], "next"], [[0.33, 0.67, 0.34, 0.33], "prev"]],
    off: [],
  };

  const DEFAULTS = {
    mode: "rtl",
    fit: "screen",
    bg: "black",
    layout: "auto",
    invert: "none",
    spread: "auto",
    cover: true,
    split: false,
    pageNumber: true,
    brightness: 100,
    grayscale: false,
    crop: false,
    inverted: false,
    flash: 0,
    flashColor: "black",
    pad: 0,
    awake: true,
    swipe: true,
  };
  const KEY = "tankobon.reader";
  /** @type {typeof DEFAULTS} */
  let prefs = $state({ ...DEFAULTS, ...(() => { try { return JSON.parse(localStorage.getItem(KEY) ?? "{}"); } catch { return {}; } })() });
  $effect(() => localStorage.setItem(KEY, JSON.stringify(prefs)));

  /** @type {any} */
  let series = $state(null);
  /** @type {any[]} */
  let chapters = $state([]);
  let count = $state(0);
  /** The series' own mode, when it has one. */
  /** @type {string|null} */
  let seriesMode = $state(null);
  /** A guess from the page shapes, for a series without its own mode: long strips read best as a webtoon. */
  /** @type {string|null} */
  let guessed = $state(null);
  /** -1 is the page before the first (the previous chapter), `count` the one after the last (the next chapter). */
  let page = $state(0);
  /** For a split wide page: which half (0 is the one read first). */
  let half = $state(0);
  let menu = $state(false);
  let settings = $state(false);
  let chapterList = $state(false);
  let error = $state("");
  let ready = $state(false);
  let toast = $state("");
  let showZones = $state(false);
  let flashing = $state("");
  /** @type {Record<number, number>} */
  let retries = $state({});
  /** @type {Record<number, boolean>} */
  let failed = $state({});
  /** @type {Record<number, boolean>} */
  let loaded = $state({});
  /** Natural sizes of the pages seen so far: [width, height]. */
  /** @type {Record<number, [number, number]>} */
  let dims = $state({});
  let vw = $state(window.innerWidth);
  let vh = $state(window.innerHeight);
  let autoBg = $state("#000");

  const mode = $derived(seriesMode ?? guessed ?? prefs.mode);
  const paged = $derived(mode === "rtl" || mode === "ltr" || mode === "vertical");
  /** Margins cut on the server, in paged modes only (a strip's pages are meant to join up). */
  const cropping = $derived(prefs.crop && paged);
  const rtl = $derived(mode === "rtl");
  /** The chapters the reader moves through: reading order, minus what the series page's filters hide (Mihon's
   * "skip filtered chapters"), always keeping the open one. */
  const reading = $derived(series ? applyView(chapters, viewOf(series.chapter_view), { keep: chapter, order: false }) : chapters);
  const idx = $derived(chapters.findIndex((c) => c.id === chapter));
  const current = $derived(chapters[idx]);
  /**
   * The next or previous chapter in the same work, else simply the neighbouring one. Duplicates (the same number from
   * another group) are stepped over; among several of the next number, the current chapter's group wins (Mihon).
   * @param {number} dir
   */
  function neighbour(dir) {
    const at = reading.findIndex((c) => c.id === chapter);
    if (at < 0) return null;
    const w = work(current);
    const same = (/** @type {any} */ c) => current.number != null && c.number === current.number;
    /** @type {any[]} */
    const pool = [];
    for (let i = at + dir; i >= 0 && i < reading.length; i += dir) {
      const c = reading[i];
      if (work(c) !== w || same(c)) continue;
      if (pool.length && (c.number == null || c.number !== pool[0].number)) break;
      pool.push(c);
      if (c.number == null) break;
    }
    if (pool.length) return pool.find((c) => c.scanlator && c.scanlator === current.scanlator) ?? pool[0];
    for (let i = at + dir; i >= 0 && i < reading.length; i += dir) if (!same(reading[i])) return reading[i];
    return null;
  }
  const prev = $derived(chapters.length ? neighbour(-1) : null);
  const next = $derived(chapters.length ? neighbour(1) : null);

  async function load() {
    try {
      const p = await api.pages(chapter);
      count = p.count;
      const s = await api.series(p.series);
      series = s.series;
      chapters = s.chapters;
      try {
        const o = JSON.parse(series.reader_options ?? "null");
        if (o && MODES.includes(o.mode)) seriesMode = o.mode;
      } catch {
        /* no mode of its own */
      }
      const ch = chapters.find((c) => c.id === chapter);
      if (start === "last") page = Math.max(0, count - 1);
      else if (start != null && !Number.isNaN(Number(start))) page = Math.min(Math.max(0, Number(start) - 1), Math.max(0, count - 1));
      else page = ch && !ch.read ? Math.min(ch.last_page, Math.max(0, count - 1)) : 0;
      ready = true;
      if (!localStorage.getItem("tankobon.zonesSeen")) {
        localStorage.setItem("tankobon.zonesSeen", "1");
        flashZones();
      }
      pump();
    } catch (e) {
      error = /** @type {Error} */ (e).message;
    }
  }
  load();

  // Pages -------------------------------------------------------------------------------------------------------

  /** @param {number} n */
  const wide = (n) => !!dims[n] && dims[n][0] > dims[n][1] * 1.05;
  const spread = $derived(paged && mode !== "vertical" && (prefs.spread === "on" || (prefs.spread === "auto" && vw > vh * 1.15)));
  const split = $derived(paged && !spread && prefs.split);

  /**
   * What one turn shows: one page, two pages side by side, or half of a wide page.
   * @typedef {{ pages: number[], half?: number }} Unit
   */
  const units = $derived.by(() => {
    /** @type {Unit[]} */
    const out = [];
    if (spread) {
      let i = 0;
      if (prefs.cover && count > 0) out.push({ pages: [i++] });
      while (i < count) {
        if (wide(i) || i + 1 >= count || wide(i + 1)) out.push({ pages: [i++] });
        else {
          out.push({ pages: [i, i + 1] });
          i += 2;
        }
      }
    } else
      for (let n = 0; n < count; n++) {
        if (split && wide(n)) out.push({ pages: [n], half: 0 }, { pages: [n], half: 1 });
        else out.push({ pages: [n] });
      }
    return out;
  });
  const ui = $derived(units.findIndex((u) => u.pages.includes(page) && (u.half === undefined || u.half === half)));
  const unit = $derived(ui >= 0 ? units[ui] : null);
  /** The furthest page on screen: what counts as read. */
  const shownTo = $derived(unit ? unit.pages[unit.pages.length - 1] : page);

  /** @param {number} to */
  function goUnit(to) {
    if (to < 0) {
      page = -1;
      half = 0;
    } else if (to >= units.length) {
      page = count;
      half = 0;
    } else {
      page = units[to].pages[0];
      half = units[to].half ?? 0;
    }
  }

  // Loading ahead -------------------------------------------------------------------------------------------------

  /** Images being loaded or loaded, kept so the browser does not drop them. @type {Map<string, HTMLImageElement>} */
  const pre = new Map();
  let alive = true;

  /** @param {number} ch @param {number} n @returns {Promise<void>} */
  function preload(ch, n) {
    const k = `${ch}:${n}:${cropping}`;
    let im = pre.get(k);
    if (!im) {
      im = new Image();
      im.decoding = "async";
      const img = im;
      img.onload = () => {
        if (ch === chapter) dims[n] = [img.naturalWidth, img.naturalHeight];
      };
      img.src = pageUrl(ch, n, cropping);
      pre.set(k, img);
    }
    const img = im;
    if (img.complete) return Promise.resolve();
    return new Promise((res) => {
      img.addEventListener("load", () => res(), { once: true });
      img.addEventListener("error", () => res(), { once: true });
    });
  }

  /** The window around where you are, at once; then (one at a time) the rest of the chapter, forward first. */
  $effect(() => {
    if (!ready) return;
    const p = Math.max(0, Math.min(page, count - 1));
    for (const n of [p, p + 1, p + 2, p + 3, p - 1, p + 4, p + 5]) if (n >= 0 && n < count) preload(chapter, n);
    if (next && p >= count - 5) preload(next.id, 0);
  });
  async function pump() {
    const startAt = Math.max(0, page);
    const order = [...Array(count).keys()].filter((n) => n >= startAt).concat([...Array(startAt).keys()].reverse());
    for (const n of order) {
      if (!alive) return;
      await preload(chapter, n);
    }
  }

  // Guess webtoon from the first pages' shape, for a series with no mode of its own.
  $effect(() => {
    if (seriesMode || guessed || !dims[0] || count < 3) return;
    const tall = [0, 1, 2].filter((n) => dims[n] && dims[n][1] > dims[n][0] * 2.2).length;
    if (tall >= 2 || (dims[0][1] > dims[0][0] * 2.6 && !dims[1])) {
      guessed = "webtoon";
      say("Long pages: reading as a webtoon");
    }
  });

  // Saving where you are ------------------------------------------------------------------------------------------

  /** @type {ReturnType<typeof setTimeout>|undefined} */
  let saveTimer;
  let saved = -2;
  // Reading time: counted while the page is visible and you did something in the last 3 minutes, sent with saves.
  let activeMs = 0;
  let mark = performance.now();
  let lastInput = performance.now();
  function tick() {
    const now = performance.now();
    if (document.visibilityState === "visible" && now - lastInput < 180_000) activeMs += Math.min(now - mark, 180_000);
    mark = now;
  }
  const touched = () => {
    tick();
    lastInput = performance.now();
  };
  /** @param {boolean} [leaving] when the reader closes: send whatever time is left, even on the same page */
  function save(leaving = false) {
    clearTimeout(saveTimer);
    if (!ready || count === 0) return;
    tick();
    const p = Math.min(Math.max(paged ? shownTo : page, 0), count - 1);
    const finished = p >= count - 1;
    const seconds = Math.floor(activeMs / 1000);
    if (p === saved && seconds < (leaving ? 1 : 15)) return;
    saved = p;
    activeMs -= seconds * 1000;
    api.progress(chapter, p, finished, seconds).catch(() => {
      saved = -2;
      activeMs += seconds * 1000;
    });
  }
  addEventListener("visibilitychange", tick);
  addEventListener("pointerdown", touched);
  addEventListener("keydown", touched);
  addEventListener("wheel", touched, { passive: true });
  onDestroy(() => {
    removeEventListener("visibilitychange", tick);
    removeEventListener("pointerdown", touched);
    removeEventListener("keydown", touched);
    removeEventListener("wheel", touched);
  });
  $effect(() => {
    void page;
    void shownTo;
    if (!ready) return;
    clearTimeout(saveTimer);
    const last = (paged ? shownTo : page) >= count - 1;
    saveTimer = setTimeout(save, last ? 0 : 2000);
    if (page >= 0 && page < count) history.replaceState(null, "", `${base}/read/${chapter}?page=${page + 1}`);
  });
  onDestroy(() => {
    alive = false;
    save(true);
    releaseWake();
  });
  const leave = () => save(true);
  addEventListener("pagehide", leave);
  onDestroy(() => removeEventListener("pagehide", leave));

  // Turning -------------------------------------------------------------------------------------------------------

  let turns = 0;
  function turned() {
    turns++;
    if (prefs.flash > 0 && turns % prefs.flash === 0) {
      flashing = prefs.flashColor === "alternate" ? (turns / prefs.flash) % 2 ? "black" : "white" : prefs.flashColor;
      setTimeout(() => (flashing = ""), 120);
    }
  }
  function forward() {
    if (!paged) return scrollStrip(1);
    if (page >= count) {
      if (next) navigate(`/read/${next.id}`, { replace: true });
      else close();
      return;
    }
    goUnit(page < 0 ? 0 : ui + 1);
    turned();
  }
  function backward() {
    if (!paged) return scrollStrip(-1);
    if (page < 0) {
      if (prev) navigate(`/read/${prev.id}?page=last`, { replace: true });
      return;
    }
    if (page >= count) goUnit(units.length - 1);
    else if (ui === 0) {
      if (prev) page = -1;
      else return;
    } else goUnit(ui - 1);
    turned();
  }
  /** @param {"prev"|"next"|"left"|"right"|"menu"} a */
  function act(a) {
    if (a === "menu") return void (menu = !menu);
    menu = false;
    const ahead = a === "next" || (a === "left" && rtl) || (a === "right" && !rtl);
    if (ahead) forward();
    else backward();
  }
  /** @param {any} c */
  function openChapter(c) {
    if (c) navigate(`/read/${c.id}`, { replace: true });
  }
  function close() {
    save();
    navigate(series ? `/series/${series.id}` : "/library");
  }

  const layout = $derived(prefs.layout === "auto" ? (paged && mode !== "vertical" ? "rl" : "l") : prefs.layout);
  /** The zones of the layout, mirrored as asked. */
  const zones = $derived(
    (ZONES[layout] ?? []).map(([[x, y, w, h], a]) => {
      const fx = prefs.invert === "h" || prefs.invert === "both";
      const fy = prefs.invert === "v" || prefs.invert === "both";
      const swap = /** @type {Record<string, string>} */ ({ left: "right", right: "left" });
      const act = fx && swap[a] ? swap[a] : a;
      const ahead = act === "next" || (act === "left" && rtl) || (act === "right" && !rtl);
      return /** @type {[number[], any, boolean]} */ ([[fx ? 1 - x - w : x, fy ? 1 - y - h : y, w, h], act, ahead]);
    }),
  );

  let swiped = false;
  /** @param {MouseEvent} e */
  function tap(e) {
    if (swiped) {
      swiped = false;
      return;
    }
    if (/** @type {HTMLElement} */ (e.target).closest("button, a, input")) return;
    const x = e.clientX / window.innerWidth;
    const y = e.clientY / window.innerHeight;
    const z = zones.find(([[zx, zy, zw, zh]]) => x >= zx && x < zx + zw && y >= zy && y < zy + zh);
    act(z ? z[1] : "menu");
  }

  // Swipes: a quick horizontal drag turns the page (left/right as the direction says); vertical pages turn with a
  // vertical drag when the page does not scroll.
  /** @type {{ x: number, y: number, t: number }|null} */
  let down = null;
  /** @param {PointerEvent} e */
  function pdown(e) {
    down = e.isPrimary && e.pointerType !== "mouse" ? { x: e.clientX, y: e.clientY, t: e.timeStamp } : null;
  }
  /** @param {PointerEvent} e */
  function pup(e) {
    if (!down || !prefs.swipe || !paged) return;
    const dx = e.clientX - down.x;
    const dy = e.clientY - down.y;
    const quick = e.timeStamp - down.t < 700;
    down = null;
    if (!quick || window.visualViewport?.scale && window.visualViewport.scale > 1.01) return;
    if (Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy) * 1.4) {
      swiped = true;
      act(dx < 0 ? "right" : "left");
    } else if (mode === "vertical" && Math.abs(dy) > 60 && Math.abs(dy) > Math.abs(dx) * 1.4 && !scrollsY()) {
      swiped = true;
      act(dy < 0 ? "next" : "prev");
    }
  }

  /** @param {KeyboardEvent} e */
  function key(e) {
    if (settings || chapterList) return;
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement || e.metaKey || e.altKey) return;
    const k = e.key;
    if (k === "Escape") return menu ? void (menu = false) : close();
    if (k === "m" || k === "M") return void (menu = !menu);
    if (k === "f" || k === "F") return fullscreen();
    if (k === "n" || k === "N") return openChapter(next);
    if (k === "p" || k === "P") return openChapter(prev);
    if (!paged) {
      if (k === " " || k === "PageDown") (e.preventDefault(), scrollStrip(1));
      else if (k === "PageUp") (e.preventDefault(), scrollStrip(-1));
      return;
    }
    // Ctrl+arrow is always forward/back; a plain arrow follows the direction.
    const fwd = e.ctrlKey ? k === "ArrowRight" : k === (rtl ? "ArrowLeft" : "ArrowRight");
    const back = e.ctrlKey ? k === "ArrowLeft" : k === (rtl ? "ArrowRight" : "ArrowLeft");
    if (k === " " || k === "PageDown" || k === "ArrowDown" || fwd) {
      // A page taller than the screen scrolls first, then turns.
      if ((k === " " || k === "ArrowDown" || k === "PageDown") && scrollsY() && !atBottom()) return;
      e.preventDefault();
      forward();
    } else if (k === "PageUp" || k === "ArrowUp" || back) {
      if ((k === "ArrowUp" || k === "PageUp") && scrollsY() && !atTop()) return;
      e.preventDefault();
      backward();
    } else if (k === "Home") goUnit(0);
    else if (k === "End") goUnit(units.length - 1);
  }

  /** @type {HTMLElement|undefined} */
  let stage = $state();
  /** @type {HTMLElement|undefined} */
  let strip = $state();
  const scrollsY = () => !!stage && stage.scrollHeight > stage.clientHeight + 4;
  const atBottom = () => !!stage && stage.scrollTop + stage.clientHeight >= stage.scrollHeight - 4;
  const atTop = () => !!stage && stage.scrollTop <= 4;
  $effect(() => {
    void page;
    void half;
    stage?.scrollTo(0, 0);
  });
  /** @param {number} dir */
  function scrollStrip(dir) {
    strip?.scrollBy({ top: dir * strip.clientHeight * 0.8, behavior: "smooth" });
  }

  // Webtoon: the page across the middle of the screen is where you are.
  /** @param {number} n */
  function watch(n) {
    /** @param {HTMLElement} node */
    return (node) => {
      const io = new IntersectionObserver((es) => es.forEach((en) => en.isIntersecting && (page = n)), { rootMargin: "-50% 0px -50% 0px" });
      io.observe(node);
      return () => io.disconnect();
    };
  }
  let stripPlaced = false;
  $effect(() => {
    if (!ready || paged || !strip || stripPlaced) return;
    stripPlaced = true;
    const target = page;
    queueMicrotask(() => document.getElementById(`p${target}`)?.scrollIntoView());
  });
  /** @param {number} n */
  function jump(n) {
    if (paged) {
      const u = units.findIndex((x) => x.pages.includes(n));
      goUnit(u < 0 ? n : u);
    } else {
      page = n;
      document.getElementById(`p${n}`)?.scrollIntoView();
    }
  }

  // Settings that change how it reads -----------------------------------------------------------------------------

  /** @param {string} m */
  function setMode(m) {
    seriesMode = m;
    guessed = null;
    if (series) api.setReader(series.id, { mode: m }).catch(() => {});
    stripPlaced = false;
    say(MODE_NAMES[m]);
    flashZones();
  }
  function cycleMode() {
    setMode(MODES[(MODES.indexOf(/** @type {any} */ (mode)) + 1) % MODES.length]);
  }
  function cycleFit() {
    prefs.fit = FITS[(FITS.indexOf(/** @type {any} */ (prefs.fit)) + 1) % FITS.length];
    say(FIT_NAMES[prefs.fit]);
  }
  /** @type {ReturnType<typeof setTimeout>|undefined} */
  let toastTimer;
  /** @param {string} text */
  function say(text) {
    toast = text;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 1600);
  }
  /** @type {ReturnType<typeof setTimeout>|undefined} */
  let zonesTimer;
  function flashZones() {
    showZones = true;
    clearTimeout(zonesTimer);
    zonesTimer = setTimeout(() => (showZones = false), 2200);
  }

  let isFull = $state(!!document.fullscreenElement);
  function fullscreen() {
    if (document.fullscreenElement) document.exitFullscreen?.();
    else document.documentElement.requestFullscreen?.().catch(() => {});
  }

  // Keep the screen on while reading.
  /** @type {any} */
  let wake = null;
  async function holdWake() {
    try {
      if (prefs.awake && !wake && document.visibilityState === "visible") wake = await /** @type {any} */ (navigator).wakeLock?.request("screen");
      wake?.addEventListener?.("release", () => (wake = null));
    } catch {
      /* not allowed here */
    }
  }
  function releaseWake() {
    wake?.release?.().catch(() => {});
    wake = null;
  }
  $effect(() => {
    if (prefs.awake && ready) holdWake();
    else releaseWake();
  });

  // Background "auto": the colour around the page's edges.
  /** @param {HTMLImageElement} img */
  function sampleEdges(img) {
    if (prefs.bg !== "auto") return;
    try {
      const c = document.createElement("canvas");
      c.width = c.height = 16;
      const g = c.getContext("2d", { willReadFrequently: true });
      if (!g) return;
      g.drawImage(img, 0, 0, 16, 16);
      const d = g.getImageData(0, 0, 16, 16).data;
      let r = 0, gg = 0, b = 0, k = 0;
      for (let i = 0; i < 16; i++)
        for (const [x, y] of [[i, 0], [i, 15], [0, i], [15, i]]) {
          const o = (y * 16 + x) * 4;
          r += d[o];
          gg += d[o + 1];
          b += d[o + 2];
          k++;
        }
      const lum = (0.2126 * r + 0.7152 * gg + 0.0722 * b) / k;
      autoBg = lum > 140 ? "#fff" : "#000";
    } catch {
      /* a page from elsewhere: keep the colour */
    }
  }
  /** @param {Event} e @param {number} n */
  function onload(e, n) {
    const img = /** @type {HTMLImageElement} */ (e.target);
    loaded[n] = true;
    dims[n] = [img.naturalWidth, img.naturalHeight];
    if (n === page) sampleEdges(img);
  }

  const bg = $derived(prefs.bg === "auto" ? autoBg : prefs.bg === "white" ? "#fff" : prefs.bg === "gray" ? "#3a3a3d" : "#000");
  const fg = $derived(bg === "#fff" ? "#18181b" : "#e8e8ea");
  const filter = $derived(
    [prefs.brightness < 100 ? `brightness(${prefs.brightness}%)` : "", prefs.grayscale ? "grayscale(1)" : "", prefs.inverted ? "invert(1)" : ""].filter(Boolean).join(" ") || "none",
  );

  /** @param {number} n */
  const retry = (n) => (retries = { ...retries, [n]: (retries[n] ?? 0) + 1 });
  /** @param {number} n */
  const src = (n) => pageUrl(chapter, n, cropping) + (retries[n] ? `&retry=${retries[n]}` : "");
  /** The chapter's name when it says more than "Chapter 12" does. @param {any} c */
  const extra = (c) => (c && c.number != null && !/^(?:vol(?:ume)?\.?\s*[\d.]+\s*)?(?:ch(?:apter)?\.?|episode|ep\.?|#)?\s*0*[\d.]+$/i.test(c.name.trim()) ? c.name : "");
  const label = (/** @type {any} */ c) => (c ? (c.number != null ? `Chapter ${chLabel(c)}` : c.name) : "");
  const where = $derived(Math.min(Math.max(paged ? shownTo : page, 0), count - 1));
  const turnLabel = (/** @type {number} */ to) => (unit && unit.pages.length === 2 ? `${unit.pages[0] + 1}–${unit.pages[1] + 1}` : `${to + 1}`);
  const thumb = (/** @type {number} */ ch) => `${base}/api/chapters/${ch}/pages/0?w=${widthFor(160)}`;
</script>

<svelte:window onkeydown={key} onresize={() => ((vw = window.innerWidth), (vh = window.innerHeight))} />
<svelte:document onfullscreenchange={() => (isFull = !!document.fullscreenElement)} onvisibilitychange={() => document.visibilityState === "visible" && prefs.awake && holdWake()} />
<svelte:head><title>{current ? `${current.name} · ${series?.title ?? ""}` : "Reading"} · tankobon</title></svelte:head>

<div class={["reader", { menu }]} style:--bg={bg} style:--fg={fg} style:--filter={filter}>
  {#if error}
    <div class="msg"><h2>This chapter did not open</h2><p>{error}</p><button class="btn" onclick={close}>Back</button></div>
  {:else if !ready}
    <div class="msg" aria-busy="true"><span class="spin" aria-hidden="true"></span>Opening…</div>
  {:else if count === 0}
    <div class="msg"><h2>No pages</h2><p>This chapter has no images in it.</p><button class="btn" onclick={close}>Back</button></div>
  {:else if paged}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (the keyboard has its own keys, see key()) -->
    <div class={["stage", `fit-${prefs.fit}`, { spread: unit?.pages.length === 2 }]} bind:this={stage} onclick={tap} onpointerdown={pdown} onpointerup={pup}>
      {#if unit}
        <div class={["unit", { rtl }]}>
          {#each unit.pages as n (`${n}:${retries[n] ?? 0}`)}
            {#if failed[n]}
              <div class="msg inline"><p>Page {n + 1} did not load.</p><button class="btn" onclick={() => ((failed[n] = false), retry(n))}>Try again</button></div>
            {:else if unit.half !== undefined && dims[n]}
              <div class="half" style:aspect-ratio="{dims[n][0] / 2} / {dims[n][1]}" style:--ar={dims[n][0] / 2 / dims[n][1]}>
                <img src={src(n)} alt="Page {n + 1} of {count}, {(unit.half === 0) === rtl ? 'right' : 'left'} half" style:left={(unit.half === 0) === rtl ? "-100%" : "0"} onload={(e) => onload(e, n)} onerror={() => (failed[n] = true)} />
              </div>
            {:else}
              <img src={src(n)} alt="Page {n + 1} of {count}" onload={(e) => onload(e, n)} onerror={() => (failed[n] = true)} />
            {/if}
          {/each}
          {#if !unit.pages.every((n) => loaded[n] || failed[n])}<span class="spin over" aria-label="Loading"></span>{/if}
        </div>
      {:else}
        <div class="between">
          {@render transition(page < 0 ? "start" : "end", page < 0 ? prev : current, page < 0 ? current : next, page < 0 ? missing(prev, current) : missing(current, next))}
        </div>
      {/if}
    </div>
  {:else}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class={["strip", { gaps: mode === "gaps" }]} bind:this={strip} onclick={tap} style:--pad="{prefs.pad}%">
      {#each Array.from({ length: count }, (_, i) => i) as n (`${n}:${retries[n] ?? 0}`)}
        {#if failed[n]}
          <div class="msg inline tall"><p>Page {n + 1} did not load.</p><button class="btn" onclick={() => ((failed[n] = false), retry(n))}>Try again</button></div>
        {:else}
          <img id="p{n}" {@attach watch(n)} src={src(n)} alt="Page {n + 1} of {count}" loading={Math.abs(n - page) < 4 ? "eager" : "lazy"} decoding="async" class={{ waiting: !loaded[n] }} style:aspect-ratio={dims[n] ? `${dims[n][0]} / ${dims[n][1]}` : undefined} onload={(e) => onload(e, n)} onerror={() => (failed[n] = true)} />
        {/if}
      {/each}
      <div class="between end">{@render transition("end", current, next, missing(current, next))}</div>
    </div>
  {/if}

  {#if flashing}<div class="flash" style:background={flashing === "white" ? "#fff" : "#000"} aria-hidden="true"></div>{/if}

  {#if showZones && ready && count > 0}
    <div class="zones" aria-hidden="true">
      {#each zones as [[x, y, w, h], a, ahead], i (i)}
        <div class={["zone", a === "menu" ? "menu-z" : ahead ? "next-z" : "prev-z"]} style:left="{x * 100}%" style:top="{y * 100}%" style:width="{w * 100}%" style:height="{h * 100}%">
          <span>{a === "menu" ? "Menu" : ahead ? (paged ? "Next" : "Scroll down") : paged ? "Previous" : "Scroll up"}</span>
        </div>
      {/each}
    </div>
  {/if}

  {#if ready && count > 0}
    <header class="top">
      <button class="btn icon ghost" onclick={close} aria-label="Back to the series"><Icon name="back" /></button>
      <button class="where" onclick={() => (chapterList = true)} title="Chapters">
        <span class="t">{series?.title}</span>
        <span class="c">{current?.name}</span>
      </button>
      {#if !ownReading()}<button class={["btn", "icon", "ghost", { lit: current?.bookmarked }]} onclick={async () => { if (!current) return; const on = !current.bookmarked; current.bookmarked = on; try { await api.bookmark(current.id, on); say(on ? "Bookmarked" : "Bookmark removed"); } catch { current.bookmarked = !on; } }} aria-pressed={!!current?.bookmarked} aria-label="Bookmark this chapter" title="Bookmark this chapter"><Icon name="bookmark" /></button>{/if}
      <button class="btn icon ghost wideonly" onclick={fullscreen} aria-label={isFull ? "Leave full screen" : "Full screen"} title="Full screen (F)"><Icon name={isFull ? "shrink" : "expand"} /></button>
    </header>

    <footer class="bottom">
      <div class="nav">
        <button class="btn icon round" disabled={!(rtl ? next : prev)} onclick={() => openChapter(rtl ? next : prev)} aria-label={rtl ? "Next chapter" : "Previous chapter"} title={rtl ? "Next chapter (N)" : "Previous chapter (P)"}><Icon name="back" /></button>
        <div class="pill">
          <span class="mono n">{rtl ? count : where + 1}</span>
          <input class={["slider", { flip: rtl }]} type="range" min="0" max={count - 1} value={where} oninput={(e) => jump(Number(/** @type {HTMLInputElement} */ (e.target).value))} aria-label="Page" aria-valuetext="Page {where + 1} of {count}" />
          <span class="mono n">{rtl ? where + 1 : count}</span>
        </div>
        <button class="btn icon round" disabled={!(rtl ? prev : next)} onclick={() => openChapter(rtl ? prev : next)} aria-label={rtl ? "Previous chapter" : "Next chapter"} title={rtl ? "Previous chapter (P)" : "Next chapter (N)"}><Icon name="next" /></button>
      </div>
      <div class="quick">
        <button onclick={cycleMode} title="Reading mode"><Icon name={MODE_ICONS[mode]} /><span>{MODE_NAMES[mode]}</span></button>
        {#if paged}<button onclick={cycleFit} title="Page fit"><Icon name="fit" /><span>{FIT_NAMES[prefs.fit]}</span></button>{/if}
        <button onclick={() => (chapterList = true)} title="Chapters"><Icon name="list" /><span>Chapters</span></button>
        <button onclick={() => (settings = true)} title="Reader settings"><Icon name="settings" /><span>Settings</span></button>
      </div>
    </footer>

    {#if !menu && prefs.pageNumber && page >= 0 && page < count}
      <div class="pageno mono" aria-hidden="true">{turnLabel(page)} / {count}</div>
    {/if}
    <div class={["segments", { flip: rtl }]} aria-hidden="true">
      {#each Array.from({ length: Math.min(count, 120) }, (_, i) => i) as i (i)}
        <span class={{ done: count <= 120 ? i <= where : i <= (where / count) * 120 }}></span>
      {/each}
    </div>
  {/if}

  {#if toast}<div class="toast" role="status">{toast}</div>{/if}
</div>

{#snippet transition(/** @type {"start"|"end"} */ at, /** @type {any} */ from, /** @type {any} */ to, /** @type {number} */ gap)}
  <div class="trans">
    {#if at === "start" && !prev}
      <p class="label">Start of the series</p>
      <p class="big">{label(current)}</p>
      <p class="hint">There is no chapter before this one.</p>
    {:else}
      <div class="leg">
        <p class="label">{at === "end" ? "Finished" : "Previous"}</p>
        <p class="big">{label(from)}</p>
        {#if extra(from)}<p class="sub">{extra(from)}</p>{/if}
      </div>
      {#if gap}
        <p class="warn"><span aria-hidden="true">!</span> {gap} chapter{gap === 1 ? "" : "s"} missing between these</p>
      {/if}
      {#if to}
        <button class="leg nextch" onclick={(e) => { e.stopPropagation(); if (at === "end") openChapter(next); else page = 0; }}>
          <img src={thumb(to.id)} alt="" loading="lazy" />
          <span>
            <span class="label">{at === "end" ? "Next" : "Current"}</span>
            <span class="big">{label(to)}</span>
            {#if extra(to)}<span class="sub">{extra(to)}</span>{/if}
          </span>
        </button>
        <p class="hint">{paged ? (at === "end" ? "Turn the page to start it." : "Turn back once more to open it.") : ""}</p>
      {:else}
        <p class="hint">That was the last chapter.</p>
        <button class="btn" onclick={(e) => { e.stopPropagation(); close(); }}>Back to the series</button>
      {/if}
    {/if}
  </div>
{/snippet}

<Sheet bind:open={chapterList} title="Chapters">
  <ul class="chlist">
    {#each [...chapters].reverse() as c (c.id)}
      <li>
        <button class={{ on: c.id === chapter, read: c.read }} onclick={() => { chapterList = false; openChapter(c); }}>
          <span class="nm">{c.name}</span>
          <span class="label">{c.id === chapter ? "READING" : c.read ? "READ" : c.last_page > 0 ? `PAGE ${c.last_page + 1}` : ""}{c.bookmarked ? " · ★" : ""}</span>
        </button>
      </li>
    {/each}
  </ul>
</Sheet>

<Sheet bind:open={settings} title="Reader">
  <fieldset>
    <legend class="label">Reading mode <span class="for">for {series?.title ?? "this series"}</span></legend>
    <div class="chips">
      {#each MODES as m (m)}
        <button class={{ on: mode === m }} onclick={() => setMode(m)}><Icon name={MODE_ICONS[m]} size={16} />{MODE_NAMES[m]}</button>
      {/each}
    </div>
    <label class="row">New series start in
      <select bind:value={prefs.mode}>{#each MODES as m (m)}<option value={m}>{MODE_NAMES[m]}</option>{/each}</select>
    </label>
  </fieldset>
  {#if paged}
    <fieldset>
      <legend class="label">Pages</legend>
      <label class="row">Fit <select bind:value={prefs.fit}>{#each FITS as f (f)}<option value={f}>{FIT_NAMES[f]}</option>{/each}</select></label>
      {#if mode !== "vertical"}
        <label class="row">Two pages side by side
          <select bind:value={prefs.spread}><option value="auto">On wide screens</option><option value="on">Always</option><option value="off">Never</option></select>
        </label>
        <label class="check"><input type="checkbox" bind:checked={prefs.cover} />First page alone (the cover), when side by side</label>
        <label class="check"><input type="checkbox" bind:checked={prefs.split} />Split wide pages in two, when one at a time</label>
      {/if}
    </fieldset>
  {:else}
    <fieldset>
      <legend class="label">Strip</legend>
      <label class="row">Side margins <input type="range" min="0" max="25" step="5" bind:value={prefs.pad} /><span class="mono v">{prefs.pad}%</span></label>
    </fieldset>
  {/if}
  <fieldset>
    <legend class="label">Tapping</legend>
    <label class="row">Tap zones <select bind:value={prefs.layout} onchange={flashZones}>{#each Object.entries(LAYOUT_NAMES) as [v, n] (v)}<option value={v}>{n}</option>{/each}</select></label>
    <label class="row">Flip them <select bind:value={prefs.invert} onchange={flashZones}><option value="none">No</option><option value="h">Left and right</option><option value="v">Top and bottom</option><option value="both">Both</option></select></label>
    <div class="row"><span></span><button class="btn" onclick={() => { settings = false; flashZones(); }}>Show the zones</button></div>
    <label class="check"><input type="checkbox" bind:checked={prefs.swipe} />Swipe to turn pages</label>
  </fieldset>
  <fieldset>
    <legend class="label">Display</legend>
    <label class="row">Background <select bind:value={prefs.bg}><option value="black">Black</option><option value="gray">Gray</option><option value="white">White</option><option value="auto">Match the page</option></select></label>
    <label class="row">Brightness <input type="range" min="30" max="100" step="5" bind:value={prefs.brightness} /><span class="mono v">{prefs.brightness}%</span></label>
    <label class="check"><input type="checkbox" bind:checked={prefs.crop} />Crop page borders <span class="hint">paged modes</span></label>
    <label class="check"><input type="checkbox" bind:checked={prefs.grayscale} />Grayscale</label>
    <label class="check"><input type="checkbox" bind:checked={prefs.inverted} />Invert colours</label>
    <label class="check"><input type="checkbox" bind:checked={prefs.pageNumber} />Show the page number</label>
    <label class="check"><input type="checkbox" bind:checked={prefs.awake} />Keep the screen on</label>
  </fieldset>
  <fieldset>
    <legend class="label">E-ink</legend>
    <label class="row">Flash the screen <select bind:value={prefs.flash}><option value={0}>Never</option><option value={1}>Every page</option><option value={2}>Every 2 pages</option><option value={4}>Every 4 pages</option><option value={8}>Every 8 pages</option></select></label>
    {#if prefs.flash}<label class="row">With <select bind:value={prefs.flashColor}><option value="black">Black</option><option value="white">White</option><option value="alternate">Black, then white</option></select></label>{/if}
  </fieldset>
  <fieldset>
    <legend class="label">Keys</legend>
    <p class="keys"><kbd>←</kbd><kbd>→</kbd> turn (following the direction) · <kbd>Ctrl</kbd>+arrows always forward/back · <kbd>Space</kbd> next · <kbd>N</kbd>/<kbd>P</kbd> next/previous chapter · <kbd>M</kbd> menu · <kbd>F</kbd> full screen · <kbd>Esc</kbd> back</p>
  </fieldset>
  <div class="reset"><button class="btn" onclick={() => { prefs = { ...DEFAULTS, mode: prefs.mode }; say("Reader settings reset"); }}>Reset these settings</button></div>
</Sheet>

<style>
  .reader {
    position: fixed;
    inset: 0;
    background: var(--bg);
    color: var(--fg);
    overflow: hidden;
    transition: background 0.2s;
  }
  .msg {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    text-align: center;
    padding: 24px;
  }
  .msg.inline {
    position: static;
    margin: auto;
  }
  .msg.tall {
    min-height: 60vh;
  }
  .msg h2 {
    margin: 0;
    font-size: 18px;
  }
  .spin {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 2.5px solid color-mix(in srgb, var(--fg) 22%, transparent);
    border-top-color: var(--fg);
    animation: spin 0.8s linear infinite;
  }
  .spin.over {
    position: absolute;
    left: calc(50% - 14px);
    top: calc(50% - 14px);
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  /* Paged */
  .stage {
    position: absolute;
    inset: 0;
    overflow: auto;
    display: flex;
    user-select: none;
    -webkit-user-select: none;
    touch-action: pan-x pan-y pinch-zoom;
  }
  .unit {
    position: relative;
    margin: auto;
    display: flex;
    align-items: center;
    justify-content: center;
    min-width: 100%;
    min-height: 100%;
  }
  .unit.rtl {
    flex-direction: row-reverse;
  }
  .unit > img,
  .half {
    display: block;
    filter: var(--filter);
    -webkit-user-drag: none;
  }
  .fit-screen .unit > img {
    max-width: 100vw;
    max-height: 100dvh;
    object-fit: contain;
  }
  .fit-screen.spread .unit > img {
    max-width: 50vw;
  }
  .fit-width .unit {
    align-items: flex-start;
  }
  .fit-width .unit > img {
    width: min(100vw, 1400px);
    height: auto;
  }
  .fit-width.spread .unit > img {
    width: min(50vw, 900px);
  }
  .fit-height .unit > img {
    height: 100dvh;
    width: auto;
  }
  .fit-original .unit {
    align-items: flex-start;
  }
  .fit-original .unit > img {
    max-width: none;
  }
  .half {
    position: relative;
    overflow: hidden;
    width: min(100vw, calc(100dvh * var(--ar, 0.7)));
    max-width: 100vw;
    max-height: 100dvh;
  }
  .fit-width .half {
    width: min(100vw, 1400px);
    max-height: none;
  }
  .half img {
    position: absolute;
    top: 0;
    width: 200%;
    max-width: none;
    height: 100%;
    filter: none;
  }
  .fit-height .half {
    height: 100dvh;
    width: auto;
  }
  /* Strip */
  .strip {
    position: absolute;
    inset: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 0 var(--pad);
    overscroll-behavior: contain;
  }
  .strip img {
    display: block;
    width: 100%;
    max-width: 900px;
    height: auto;
    filter: var(--filter);
  }
  .strip img.waiting {
    min-height: 70vh;
    background: color-mix(in srgb, var(--fg) 6%, transparent);
  }
  .strip.gaps img {
    margin-bottom: 14px;
  }
  /* Between chapters */
  .between {
    margin: auto;
    padding: 32px 20px;
    width: 100%;
    display: flex;
    justify-content: center;
  }
  .between.end {
    min-height: 70vh;
    align-items: center;
  }
  .trans {
    width: min(440px, 100%);
    display: flex;
    flex-direction: column;
    gap: 14px;
    text-align: left;
  }
  .trans p {
    margin: 0;
  }
  .trans .label {
    color: color-mix(in srgb, var(--fg) 55%, transparent);
  }
  .big {
    display: block;
    font-size: 20px;
    font-weight: 600;
    line-height: 1.25;
    margin-top: 2px;
  }
  .sub {
    display: block;
    font-size: 14px;
    color: color-mix(in srgb, var(--fg) 70%, transparent);
  }
  .leg {
    padding: 14px 16px;
    border: 1px solid color-mix(in srgb, var(--fg) 18%, transparent);
    border-radius: 8px;
  }
  .nextch {
    display: flex;
    gap: 14px;
    align-items: center;
    background: color-mix(in srgb, var(--fg) 6%, transparent);
    color: inherit;
    text-align: left;
    cursor: pointer;
    font: inherit;
  }
  .nextch:hover {
    background: color-mix(in srgb, var(--fg) 11%, transparent);
  }
  .nextch img {
    width: 52px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: 3px;
    flex-shrink: 0;
    background: color-mix(in srgb, var(--fg) 10%, transparent);
  }
  .warn {
    padding: 10px 14px;
    border-radius: 8px;
    background: color-mix(in srgb, #e7a33e 18%, transparent);
    color: #e7a33e;
    font-size: 14px;
    font-weight: 500;
  }
  .warn span {
    font-family: var(--mono);
    margin-right: 4px;
  }
  .trans .hint {
    font-size: 13px;
    color: color-mix(in srgb, var(--fg) 55%, transparent);
  }
  /* Overlays */
  .flash {
    position: absolute;
    inset: 0;
    z-index: 30;
  }
  .zones {
    position: absolute;
    inset: 0;
    z-index: 8;
    pointer-events: none;
    animation: fade 2.2s ease forwards;
  }
  .zone {
    position: absolute;
    display: grid;
    place-items: center;
    border: 1px dashed rgb(255 255 255 / 0.5);
  }
  .zone span {
    font: 600 13px/1 var(--font);
    color: #fff;
    padding: 6px 10px;
    border-radius: 4px;
    background: rgb(0 0 0 / 0.55);
  }
  .next-z {
    background: rgb(76 140 255 / 0.32);
  }
  .prev-z {
    background: rgb(255 150 60 / 0.3);
  }
  .menu-z {
    background: rgb(160 160 170 / 0.25);
  }
  @keyframes fade {
    0%,
    75% {
      opacity: 1;
    }
    100% {
      opacity: 0;
    }
  }
  .toast {
    position: absolute;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    z-index: 25;
    padding: 10px 16px;
    border-radius: 8px;
    background: rgb(20 22 26 / 0.88);
    color: #f0f2f5;
    font-size: 14px;
    font-weight: 500;
    pointer-events: none;
    backdrop-filter: blur(6px);
  }
  .pageno {
    position: absolute;
    left: 50%;
    bottom: calc(10px + env(safe-area-inset-bottom));
    transform: translateX(-50%);
    z-index: 4;
    padding: 3px 9px;
    border-radius: 10px;
    font-size: 11px;
    background: rgb(0 0 0 / 0.55);
    color: #eee;
    pointer-events: none;
  }
  .segments {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 4;
    height: 3px;
    display: flex;
    gap: 1px;
    pointer-events: none;
  }
  .segments.flip {
    flex-direction: row-reverse;
  }
  .segments span {
    flex: 1;
    background: color-mix(in srgb, var(--fg) 14%, transparent);
  }
  .segments span.done {
    background: var(--accent);
  }
  .menu .segments,
  .menu .pageno {
    display: none;
  }
  /* The menu */
  .top,
  .bottom {
    position: absolute;
    left: 0;
    right: 0;
    z-index: 10;
    background: color-mix(in srgb, var(--panel) 90%, transparent);
    backdrop-filter: blur(14px) saturate(1.2);
    -webkit-backdrop-filter: blur(14px) saturate(1.2);
    color: var(--text);
    transition:
      transform 0.2s ease,
      opacity 0.2s ease;
    opacity: 0;
    pointer-events: none;
  }
  .top {
    top: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 10px;
    padding-top: calc(8px + env(safe-area-inset-top));
    border-bottom: 1px solid var(--rule-soft);
    transform: translateY(-100%);
  }
  .menu .top,
  .menu .bottom {
    transform: none;
    opacity: 1;
    pointer-events: auto;
  }
  .ghost {
    border: 0;
    background: none;
  }
  .ghost:hover {
    background: var(--hover);
  }
  .lit {
    color: var(--accent);
  }
  .where {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    padding: 4px 8px;
    border: 0;
    border-radius: var(--radius);
    background: none;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }
  .where:hover {
    background: var(--hover);
  }
  .where .t {
    max-width: 100%;
    font-weight: 600;
    color: var(--ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .where .c {
    max-width: 100%;
    font-size: 13px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .bottom {
    bottom: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px 6px;
    padding-bottom: calc(6px + env(safe-area-inset-bottom));
    border-top: 1px solid var(--rule-soft);
    transform: translateY(100%);
  }
  .nav {
    display: flex;
    align-items: center;
    gap: 10px;
    width: min(760px, 100%);
    margin: 0 auto;
  }
  .round {
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--hover);
    border-color: transparent;
  }
  .round:disabled {
    background: none;
    opacity: 0.35;
  }
  .pill {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 16px;
    border-radius: 22px;
    background: var(--hover);
  }
  .pill .n {
    font-size: 12px;
    min-width: 22px;
    text-align: center;
    color: var(--muted);
  }
  .slider {
    flex: 1;
    accent-color: var(--accent);
    min-width: 0;
  }
  .slider.flip {
    direction: rtl;
  }
  .quick {
    display: flex;
    justify-content: center;
    gap: 4px;
  }
  .quick button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    min-width: 84px;
    padding: 6px 10px;
    border: 0;
    border-radius: var(--radius);
    background: none;
    color: var(--muted);
    font-size: 11px;
    cursor: pointer;
  }
  .quick button:hover {
    background: var(--hover);
    color: var(--ink);
  }
  @media (max-width: 760px) {
    .wideonly {
      display: none;
    }
    .quick button {
      min-width: 0;
      flex: 1;
      padding: 6px 2px;
    }
    .quick span {
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      max-width: 88px;
    }
  }
  /* Panels */
  .chlist {
    list-style: none;
    margin: 0;
    padding: 4px 0;
  }
  .chlist button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 20px;
    border: 0;
    border-bottom: 1px solid var(--rule-soft);
    background: none;
    text-align: left;
    cursor: pointer;
    font-size: 14px;
    color: var(--ink);
  }
  .chlist button:hover {
    background: var(--hover);
  }
  .chlist button.read {
    color: var(--faint);
  }
  .chlist button.on {
    box-shadow: inset 3px 0 0 var(--accent);
    background: var(--hover);
  }
  .chlist .nm {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  fieldset {
    margin: 0;
    border: 0;
    padding: 16px 20px 10px;
    border-bottom: 1px solid var(--rule-soft);
  }
  legend {
    padding: 0;
    margin-bottom: 10px;
  }
  .for {
    text-transform: none;
    letter-spacing: 0;
    color: var(--faint);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 10px;
  }
  .chips button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 11px;
    border: 1px solid var(--rule-soft);
    border-radius: 18px;
    background: none;
    font-size: 13px;
    cursor: pointer;
  }
  .chips button.on {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--accent-ink);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 0;
    font-size: 14px;
  }
  .row select {
    max-width: 58%;
    padding: 6px 8px;
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    background: var(--panel);
  }
  .row input[type="range"] {
    flex: 1;
    max-width: 50%;
    accent-color: var(--accent);
  }
  .v {
    font-size: 12px;
    color: var(--muted);
    min-width: 36px;
    text-align: right;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 0;
    font-size: 14px;
    cursor: pointer;
  }
  .check input {
    width: 17px;
    height: 17px;
    margin: 0;
    accent-color: var(--accent);
    flex-shrink: 0;
  }
  .keys {
    margin: 0;
    font-size: 13px;
    line-height: 2;
    color: var(--muted);
  }
  kbd {
    font: 500 11px/1 var(--mono);
    padding: 3px 6px;
    margin: 0 2px;
    border: 1px solid var(--rule-soft);
    border-bottom-width: 2px;
    border-radius: 4px;
    color: var(--ink);
  }
  .reset {
    padding: 16px 20px 24px;
  }
</style>
