// The server's own API (docs/API.md).
import { base, guest, ownReading } from "./base.js";

/** @param {string} path @param {RequestInit} [init] */
async function call(path, init) {
  const r = await fetch(base + path, init);
  if (!r.ok) {
    let msg = `${r.status} ${r.statusText}`;
    try {
      msg = (await r.json()).error ?? msg;
    } catch {
      /* not JSON */
    }
    throw new Error(msg);
  }
  return r.status === 204 ? null : r.json();
}

/** @param {string} path @param {string} method @param {unknown} body @param {boolean} [keepalive] */
function send(path, method, body, keepalive = false) {
  return call(path, { method, headers: { "content-type": "application/json" }, body: JSON.stringify(body), keepalive });
}

/** The last answers of the pages you go back and forth between, so they are drawn at once and then brought up to date. */
const kept = new Map();
/** @template T @param {string} key @param {Promise<T>} answer @returns {Promise<T>} */
function keep(key, answer) {
  return answer.then((r) => {
    kept.delete(key);
    kept.set(key, r);
    // A long series is a few hundred kB: the latest few are enough.
    if (kept.size > 16) kept.delete(kept.keys().next().value);
    return r;
  });
}
/** What was answered last ("library", "series/12"…), or undefined. @param {string} key @returns {any} */
export const recall = (key) => kept.get(key);

/** A guest's reading, kept in their browser: `{ [chapter]: { page, read } }`. */
const GUEST_KEY = `tankobon.guest.${guest ?? "me"}`;
/** @returns {Record<string, { page: number, read: boolean }>} */
export function guestReading() {
  try {
    return JSON.parse(localStorage.getItem(GUEST_KEY) ?? "{}") ?? {};
  } catch {
    return {};
  }
}
/** @param {number|string} id @param {number} page @param {boolean} finished */
function guestProgress(id, page, finished) {
  const all = guestReading();
  const was = all[id];
  all[id] = { page, read: finished || !!was?.read };
  localStorage.setItem(GUEST_KEY, JSON.stringify(all));
  return Promise.resolve(null);
}
/** A guest sees their own reading on the chapters the server sent. @param {any} s */
function withGuestReading(s) {
  const mine = guestReading();
  for (const c of s.chapters) {
    const m = mine[c.id];
    if (m) Object.assign(c, { read: m.read, last_page: m.read ? 0 : m.page });
  }
  return s;
}

export const api = {
  // Online sources (docs/API.md). Source ids are strings: 64-bit numbers JavaScript cannot hold exactly.
  /** @param {boolean} [refresh] */
  extensions: (refresh = false) => call(`/api/extensions${refresh ? "?refresh=true" : ""}`),
  repos: () => call("/api/extensions/repos"),
  /** @param {string[]} urls */
  setRepos: (urls) => send("/api/extensions/repos", "PUT", { urls }),
  /** @param {string} pkg */
  install: (pkg) => call(`/api/extensions/${encodeURIComponent(pkg)}`, { method: "POST" }),
  /** @param {string} pkg */
  uninstall: (pkg) => call(`/api/extensions/${encodeURIComponent(pkg)}`, { method: "DELETE" }),
  sources: () => call("/api/sources"),
  /** @param {string} id @param {boolean} on */
  pinSource: (id, on) => send(`/api/sources/${id}/pin`, "PUT", { on }),
  /** @param {string} id @param {"popular"|"latest"} kind @param {number} page */
  browse: (id, kind, page) => call(`/api/sources/${id}/browse?kind=${kind}&page=${page}`),
  /** @param {string} id @param {string} query @param {number} page @param {unknown} [filters] @param {boolean} [global] */
  search: (id, query, page, filters, global = false) => send(`/api/sources/${id}/search`, "POST", { query, page, filters, global }),
  /** @param {string} id */
  filters: (id) => call(`/api/sources/${id}/filters`),
  /** @param {string} id @param {object} manga */
  remoteSeries: (id, manga, fresh = false) => send(`/api/sources/${id}/series`, "POST", { manga, fresh }),
  /** Keeps a browsed series (in the library when `add`); answers `{ series_id, new_chapters }`. @param {string} id @param {object} manga */
  keepSeries: (id, manga, add = true) => send(`/api/sources/${id}/library`, "POST", { manga, add }),
  /** @param {number} id @param {boolean} on */
  setInLibrary: (id, on) => send(`/api/series/${id}/library`, "PUT", { on }),
  /** Asks the series' source again (or scans the folder); answers `{ new_chapters, ... }`. @param {number} id */
  /** Moves (or copies) a library series to `manga` on `source`; answers `{ series_id, read, bookmarked, kept_old, deleted }`.
   * @param {number} id @param {string} source @param {object} manga @param {{ chapters: boolean, categories: boolean, copy: boolean, remove_downloads: boolean }} opts */
  migrate: (id, source, manga, opts) => send(`/api/series/${id}/migrate`, "POST", { source, manga, ...opts }),
  refreshSeries: (id) => send(`/api/series/${id}/refresh`, "POST", {}),

  // Downloads (docs/API.md): the queue, and downloaded chapters' files.
  downloads: () => call("/api/downloads"),
  /** Queues chapters, or a series' chapters (`which`: "unread" or "all"). @param {{ chapters?: number[], series?: number, which?: string }} what */
  download: (what) => send("/api/downloads", "POST", what),
  /** Takes chapters out of the queue; with none, every failed one. @param {number[]} [chapters] */
  dequeue: (chapters) => send("/api/downloads", "DELETE", { chapters }),
  /** @param {number} chapter @param {boolean} top @param {boolean} [series] */
  moveDownload: (chapter, top, series = false) => send("/api/downloads/move", "POST", { chapter, top, series }),
  /** @param {boolean} paused */
  pauseDownloads: (paused) => send("/api/downloads/pause", "POST", { paused }),
  /** Deletes downloaded chapters' files (they can still be read online). @param {number[]} chapters */
  deleteDownloads: (chapters) => send("/api/downloads/files", "DELETE", { chapters }),

  /** What this account may do: `{ access: "full" | "read" }`. */
  me: () => call("/api/me"),
  about: () => call("/api/about"),
  library: () => keep("library", call("/api/library")),
  scan: () => call("/api/library/scan", { method: "POST" }),
  updates: () => keep("updates", call("/api/updates")),
  /** Updates was looked at: the badge counts from now. */
  seenUpdates: () => call("/api/updates/seen", { method: "POST" }),
  updateStatus: () => call("/api/library/update"),
  /** @param {number} [category] only this category's series */
  startUpdate: (category) => send("/api/library/update", "POST", category == null ? {} : { category }),
  cancelUpdate: () => call("/api/library/update", { method: "DELETE" }),
  /** @param {object} settings */
  setUpdateSettings: (settings) => send("/api/library/update/settings", "PUT", settings),
  /** @param {number} id @param {boolean|null} on null: as its categories say */
  setAutoDownload: (id, on) => send(`/api/series/${id}/auto-download`, "PUT", { on }),
  /** @param {number} id @param {number|null} days null: measured from its releases */
  setFetchInterval: (id, days) => send(`/api/series/${id}/interval`, "PUT", { days }),
  history: () => keep("history", call("/api/history")),
  /** @param {number|string} id */
  series: (id) => keep(`series/${id}`, ownReading() ? call(`/api/series/${id}`).then(withGuestReading) : call(`/api/series/${id}`)),
  /** @param {number|string} id @param {object} opts */
  setReader: (id, opts) => (ownReading() ? Promise.resolve(null) : send(`/api/series/${id}/reader`, "PUT", opts)),
  /** @param {number} id @param {object} view */
  setChapterView: (id, view) => ownReading() ? Promise.resolve(null) : send(`/api/series/${id}/chapter-view`, "PUT", view),
  /** @param {number|string} id */
  pages: (id) => call(`/api/chapters/${id}/pages`),
  /** @param {number|string} id @param {number} page @param {boolean} finished */
  progress: (id, page, finished, seconds = 0) =>
    ownReading() ? guestProgress(id, page, finished) :
    // keepalive: the last save happens as the reader closes, and must outlive the page.
    send(`/api/chapters/${id}/progress`, "PUT", { page, finished, seconds, incognito: incognito() }, true),
  /** @param {number} seriesId */
  forgetHistory: (seriesId) => send(`/api/history/${seriesId}`, "DELETE"),
  clearHistory: () => send("/api/history", "DELETE"),
  /** @param {number[]} ids @param {boolean} read */
  markRead: (ids, read) => send("/api/chapters/read", "POST", { ids, read }),
  /** @param {number[]} series @param {boolean} read */
  markSeriesRead: (series, read) => send("/api/series/read", "POST", { series, read }),
  categories: () => keep("categories", call("/api/categories")),
  /** @param {string} name @returns {Promise<{id: number}>} */
  createCategory: (name) => send("/api/categories", "POST", { name }),
  /** @param {number} id @param {{ name?: string, sort?: string|null }} patch */
  updateCategory: (id, patch) => send(`/api/categories/${id}`, "PATCH", patch),
  /** @param {number} id */
  deleteCategory: (id) => call(`/api/categories/${id}`, { method: "DELETE" }),
  /** @param {number[]} ids */
  reorderCategories: (ids) => send("/api/categories/order", "PUT", { ids }),
  /** @param {number[]} series @param {number[]} add @param {number[]} remove */
  setSeriesCategories: (series, add, remove) => send("/api/series/categories", "POST", { series, add, remove }),
  /** @param {number|string} id @param {boolean} on */
  bookmark: (id, on) => (ownReading() ? Promise.resolve(null) : send(`/api/chapters/${id}/bookmark`, "PUT", { on })),

  // Guest links (docs/API.md): the owner's side.
  prepare: () => call("/api/prepare"),
  /** @param {string} path */
  prepareFolder: (path) => call(`/api/prepare/folder?path=${encodeURIComponent(path)}`),
  /** @param {"scan"|"plan"|"titles"|"titles/read"|"analysis"|"contents"|"jobs"} what @param {object} body */
  prepareAsk: (what, body) => send(`/api/prepare/${what}`, "POST", body),
  /** Where chapters may start in a volume. Takes minutes for a large one; null when `stop` said to give up waiting.
   * @param {string} path @param {boolean} refresh @param {() => boolean} stop @returns {Promise<import("../prepare/model.js").Analysis|null>} */
  async analyse(path, refresh, stop) {
    let r = await api.prepareAsk("analysis", { path, refresh });
    while (r.pending && !stop()) {
      await new Promise((ok) => setTimeout(ok, 1500));
      if (!stop()) r = await api.prepareAsk("analysis", { path });
    }
    return r.analysis ?? null;
  },
  /** @param {number} id @param {"pause"|"resume"|"restart"} what */
  prepareJob: (id, what) => call(`/api/prepare/jobs/${id}/${what}`, { method: "POST" }),
  /** @param {number} id */
  deletePrepareJob: (id) => call(`/api/prepare/jobs/${id}`, { method: "DELETE" }),
  /** @param {number} id @param {"log"|"options"} what */
  prepareJobInfo: (id, what) => call(`/api/prepare/jobs/${id}/${what}`),
  /** @param {number} [series] */
  shares: (series) => call(`/api/shares${series == null ? "" : `?series=${series}`}`),
  /** @param {number} series @param {{ password?: string, download: boolean, expires_in: number|null }} opts */
  createShare: (series, opts) => send(`/api/series/${series}/shares`, "POST", opts),
  /** @param {string} token @param {{ password?: string|null, download?: boolean, expires_in?: number|null }} patch */
  updateShare: (token, patch) => send(`/api/shares/${token}`, "PATCH", patch),
  /** @param {string} token */
  deleteShare: (token) => call(`/api/shares/${token}`, { method: "DELETE" }),

  // The guest's side (only under /s/<token>/).
  shareInfo: () => call("/api/share"),
  /** @param {string} password */
  unlock: (password) => send("/api/unlock", "POST", { password }),
};

/** A chapter's file (a guest's only when the link allows downloads). @param {number} id */
export const chapterFileUrl = (id) => `${base}/api/chapters/${id}/file`;
/** A guest link's whole series as one zip. */
export const seriesZipUrl = () => `${base}/api/download`;

/** A width bucket for page and cover requests: fewer distinct sizes, more cache hits. @param {number} css */
export function widthFor(css) {
  const px = Math.ceil(css * (window.devicePixelRatio || 1));
  return Math.min(2400, Math.max(200, Math.ceil(px / 200) * 200));
}

/** A browsed series' cover, through its source. @param {string} source @param {string|null|undefined} url @param {number} [css] */
export const thumbUrl = (source, url, css = 180) =>
  url ? `${base}/api/sources/${source}/thumb?w=${Math.min(800, widthFor(css))}&url=${encodeURIComponent(url)}` : "";

/** Raised when covers are picked differently, so that browsers let go of the ones they keep. */
const COVERS = 2;
/** @param {number|string} id @param {number} [css] */
export const coverUrl = (id, css = 220) => `${base}/api/series/${id}/cover?w=${widthFor(css)}&v=${COVERS}`;

/** @param {number|string} chapter @param {number} n @param {boolean} [crop] cut plain margins on the server */
export const pageUrl = (chapter, n, crop = false) =>
  `${base}/api/chapters/${chapter}/pages/${n}?w=${widthFor(Math.min(window.innerWidth, 1600))}${crop ? "&crop=1" : ""}`;

/** "12.5" or "12", for "ch. 12.5". @param {number|null|undefined} n */
export const chNum = (n) => (n == null ? "" : String(n));

/** Incognito (Mihon): reading keeps your place but leaves History alone. Per browser. */
export const incognito = () => localStorage.getItem("tankobon.incognito") === "1";
/** @param {boolean} on */
export function setIncognito(on) {
  localStorage.setItem("tankobon.incognito", on ? "1" : "0");
  dispatchEvent(new Event("tankobon-incognito"));
}

/** A chapter's number as people write it ("2a"), else its number. @param {{ number?: number|null, number_label?: string|null }} c */
export const chLabel = (c) => c.number_label ?? chNum(c.number);

/** A short date: today's time, else "3 Dec", else "3 Dec 2024". @param {number|null|undefined} secs */
export function when(secs) {
  if (!secs) return "";
  const d = new Date(secs * 1000);
  const now = new Date();
  if (d.toDateString() === now.toDateString()) return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const opts = /** @type {Intl.DateTimeFormatOptions} */ ({ day: "numeric", month: "short" });
  if (d.getFullYear() !== now.getFullYear()) opts.year = "numeric";
  return d.toLocaleDateString([], opts);
}

/**
 * A source's description as plain text: sources (MangaDex among them) write Markdown, which would show as `**` and
 * `[text](url)`. Keeps the words and line breaks; drops emphasis marks, link targets, rules and heading marks.
 * @param {string} md
 */
export function plain(md) {
  return md
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/(\*\*|__)(.+?)\1/g, "$2")
    .replace(/^\s{0,3}(#{1,6}\s+|[-*_]{3,}\s*$|>\s?)/gm, "")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}
