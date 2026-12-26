// Prepare's rules without a screen: chapter numbers, a volume's marks (which pages begin a chapter), and what the
// review sends to the server. Every edit answers a new value; tests/prepare.test.js runs them in node.

/** @typedef {{ starts: number[], first?: number, nums?: string[] }} Breaks */
/** @typedef {{ key: string, known: boolean, start: number, pages: number }} Chapter */
/** @typedef {{ name: string, path: string, number: number|null, method: string, chapters: Chapter[], pages: string[] }} Volume */
/** A page that begins a chapter; `num` "" counts on from the one before. @typedef {{ page: number, num: string, title: string }} Mark */
/** @typedef {{ page: number, key: string, title: string, front: boolean, counted: boolean }} Row */
/** @typedef {{ num: number|null, title: string, printed: number|null, index: number|null, snapped: boolean }} Entry */
/** @typedef {{ page: number, offset: number, entries: Entry[], rejected: string[] }} Contents */
/** @typedef {{ suggestions: { index: number, score: number, reason: string }[], blank: number[], contents: Contents|null, note: string|null }} Analysis */
/** What the owner decided about one source. @typedef {{ series: string, find: string, replace: string, breaks: Record<string, Breaks>, titles: Record<string, string>, exclude: Record<string, string[]> }} Work */

/** "012", "12.5" or "12x5" as the server writes it ("12", "12.5"); null when it is no chapter number. @param {string} s */
export function key(s) {
  const m = /^\s*(\d{1,6})(?:[x.](\d{1,3}))?\s*$/.exec(s);
  return m ? `${Number(m[1])}${m[2] && Number(m[2]) ? `.${Number(m[2])}` : ""}` : null;
}

/** @param {string} k */
const whole = (k) => Number(k.split(".")[0]);

/** @param {Mark[]} marks */
const sorted = (marks) => [...new Map(marks.map((m) => [m.page, m])).values()].sort((a, b) => a.page - b.page);

/**
 * The marks a volume opens with: those set before, else what the server found. A number that was only counted stays
 * open, so that a start added before it moves it on.
 * @param {Volume} v @param {Breaks|undefined} breaks @param {Record<string, string>} titles @returns {Mark[]}
 */
export function marksOf(v, breaks, titles) {
  const marks = breaks
    ? breaks.starts.map((page, i) => ({ page, num: breaks.nums?.[i] || (i ? "" : String(breaks.first ?? 1)), title: "" }))
    : v.method === "whole" && !v.chapters[0]?.known
    ? [] // nobody set a start yet: the first one marked is the first chapter, not the second
    : v.chapters.map((c, i) => ({ page: c.start, num: c.known || !i ? c.key : "", title: "" }));
  const found = new Map(rows(marks).map((r) => [r.page, titles[r.key] ?? ""]));
  return sorted(marks.map((m) => ({ ...m, title: found.get(m.page) ?? "" })));
}

/**
 * The chapters the marks make, in page order, numbered. Pages before the first mark (cover, contents) are a chapter just
 * below it, as the server makes them. @param {Mark[]} marks @returns {Row[]}
 */
export function rows(marks) {
  let next = 1;
  /** @type {Row[]} */
  const out = sorted(marks).map((m) => {
    const own = key(m.num);
    const k = own ?? String(next);
    next = whole(k) + 1;
    return { page: m.page, key: k, title: m.title, front: false, counted: own === null };
  });
  if (!out.length) return [{ page: 0, key: "1", title: "", front: false, counted: true }];
  if (out[0].page > 0) out.unshift({ page: 0, key: `${Math.max(0, whole(out[0].key) - 1)}.5`, title: "Extras", front: true, counted: true });
  return out;
}

/** What the server is told: the first number, then only the numbers that were set. @param {Mark[]} marks @returns {Breaks} */
export function toBreaks(marks) {
  const r = rows(marks).filter((x) => !x.front);
  return { starts: r.map((x) => x.page), first: whole(r[0].key), nums: r.map((x, i) => (i && x.counted ? "" : x.key)) };
}

/** Marks a page, or takes its mark away. @param {Mark[]} marks @param {number} page */
export const toggle = (marks, page) =>
  marks.some((m) => m.page === page) ? marks.filter((m) => m.page !== page) : sorted([...marks, { page, num: "", title: "" }]);

/** @param {Mark[]} marks @param {number} page @param {Partial<Mark>} change */
export const edit = (marks, page, change) => sorted(marks.map((m) => (m.page === page ? { ...m, ...change } : m)));

/** A mark at each page, with those already there kept. @param {Mark[]} marks @param {number[]} pages */
export const add = (marks, pages) => sorted([...pages.map((page) => ({ page, num: "", title: "" })), ...marks]);

/** A chapter every `n` pages, instead of what was marked. @param {number} n @param {number} count */
export const every = (n, count) =>
  Array.from({ length: Math.ceil(count / Math.max(2, n)) }, (_, i) => ({ page: i * Math.max(2, n), num: "", title: "" }));

/** Numbers the chapters on from `first`, in page order; "x.5" stays between its neighbours. @param {Mark[]} marks @param {number} first */
export function numberFrom(marks, first) {
  const real = rows(marks).filter((r) => !r.front);
  const by = first - whole(real[0].key);
  return marks.map((m) => {
    const k = real.find((r) => r.page === m.page)?.key ?? "1";
    const [n, sub] = k.split(".");
    return { ...m, num: `${Math.max(0, Number(n) + by)}${sub ? `.${sub}` : ""}` };
  });
}

/** Every number as it is now, so that a new mark moves none. @param {Mark[]} marks */
const pinned = (marks) => {
  const k = new Map(rows(marks).map((r) => [r.page, r.key]));
  return marks.map((m) => ({ ...m, num: k.get(m.page) ?? m.num }));
};

/** Moves a start, with its number and title. Refused where another chapter starts. @param {Mark[]} marks @param {number} from @param {number} to @param {number} count */
export function move(marks, from, to, count) {
  const page = Math.round(to);
  if (!(page >= 0 && page < count) || marks.some((m) => m.page === page)) return marks;
  return sorted(marks.map((m) => (m.page === from ? { ...m, page } : m)));
}

/** Turns a chapter into an extra just after the one before it (12.5), or back. @param {Mark[]} marks @param {number} page */
export function toggleExtra(marks, page) {
  const all = rows(marks);
  const i = all.findIndex((r) => r.page === page);
  const own = whole(all[i].key);
  if (all[i].key.includes(".")) return edit(marks, page, { num: i ? "" : String(own + 1) });
  const before = i ? whole(all[i - 1].key) : Math.max(0, own - 1);
  return edit(marks, page, { num: `${before}.5`, title: all[i].title || "Extras" });
}

/** A page for a new start half-way to the next one. @param {Mark[]} marks @param {number} page @param {number} count */
export function between(marks, page, count) {
  const next = marks.find((m) => m.page > page)?.page ?? count;
  const mid = Math.floor((page + next) / 2);
  return mid > page && mid < next ? mid : null;
}

/** `n` chapters of about the same length, instead of what was marked. @param {number} n @param {number} count */
export const split = (n, count) =>
  sorted(Array.from({ length: Math.min(n, count) }, (_, i) => ({ page: Math.round((i * count) / Math.min(n, count)), num: "", title: "" })));

/** Another volume's rhythm; this one's first number stays. @param {Mark[]} marks @param {Breaks} other @param {number} count */
export function copied(marks, other, count) {
  const first = rows(marks).find((r) => !r.front);
  return sorted(other.starts.filter((p) => p < count).map((page, i) => ({ page, num: i ? "" : (first?.key ?? "1"), title: "" })));
}

/** The contents page's entries with another offset between printed pages and files. @param {Entry[]} entries @param {number} offset @param {number} count */
export const shifted = (entries, offset, count) =>
  entries.map((e) => {
    if (e.printed === null) return e;
    const i = e.printed - 1 + offset;
    return { ...e, index: i >= 0 && i < count ? i : null };
  });

/**
 * The offset that puts the most entries exactly on a marked start; on a tie, the one nearest `guess`. Null with fewer
 * than two, since one mark agrees with anything. @param {Entry[]} entries @param {Mark[]} marks @param {number} guess
 */
export function fit(entries, marks, guess) {
  /** @type {Map<number, number>} */
  const votes = new Map();
  for (const e of entries) if (e.printed !== null) for (const m of marks) votes.set(m.page - e.printed + 1, (votes.get(m.page - e.printed + 1) ?? 0) + 1);
  const best = [...votes].sort((a, b) => b[1] - a[1] || Math.abs(a[0] - guess) - Math.abs(b[0] - guess))[0];
  return best && best[1] >= 2 ? { offset: best[0], hits: best[1] } : null;
}

/**
 * The marks a contents page gives, instead of what was marked. Its unnumbered lines (an epilogue, an extra) go half-way
 * after the chapter before them. @param {Entry[]} entries @returns {Mark[]}
 */
export function fromContents(entries) {
  let last = 0;
  return sorted(
    entries.flatMap((e) => {
      if (e.num !== null) last = e.num;
      return e.index === null ? [] : [{ page: e.index, num: e.num !== null ? String(e.num) : `${last}.5`, title: e.title.trim() }];
    }),
  );
}

/**
 * The contents page added to what is marked: a chapter that is there moves to the page the contents give, a new one is
 * added, everything else stays. @param {Mark[]} marks @param {Entry[]} entries
 */
export function merged(marks, entries) {
  const found = fromContents(entries);
  // One mark that nobody set (a volume without clues) is no work to keep.
  const kept = marks.length === 1 && marks[0].page === 0 ? [] : pinned(marks);
  const at = new Map(found.map((m) => [m.num, m]));
  const pages = new Set(found.map((m) => m.page));
  const titles = new Map(kept.map((m) => [m.num, m.title]));
  return sorted([...kept.filter((m) => !at.has(m.num) && !pages.has(m.page)), ...found.map((m) => ({ ...m, title: m.title || titles.get(m.num) || "" }))]);
}

/** A line of the contents page that was not understood, as an entry to correct. @param {string} line @returns {Entry} */
export function rescued(line) {
  const m = /(\d{1,4})\s*[.:\-–—)]?\s*(.*?)[\s.·…_-]*(\d{1,3})?\s*$/.exec(line);
  const title = (m ? m[2] : line).trim();
  return { num: m ? Number(m[1]) : null, title, printed: m?.[3] ? Number(m[3]) : null, index: null, snapped: false };
}

/** One chapter's number changed in the review. Those after it that were only counted follow. @param {Volume} v @param {Breaks|undefined} breaks @param {number} i @param {string} num @returns {Mark[]|null} */
export function renumber(v, breaks, i, num) {
  const k = key(num);
  if (k === null || k === v.chapters[i].key) return null;
  const marks = marksOf(v, breaks, {});
  const page = v.chapters[i].start;
  // The pages before the first mark are numbered after it: giving them a number of their own makes them a mark.
  return marks.some((m) => m.page === page) ? edit(marks, page, { num: k }) : sorted([...pinned(marks), { page, num: k, title: "" }]);
}

/**
 * Titles go with their pages when numbers change. @param {Record<string, string>} titles @param {Row[]} before
 * @param {Row[]} after @param {Set<string>} elsewhere numbers other volumes use @returns {Record<string, string>}
 */
export function retitled(titles, before, after, elsewhere) {
  const out = { ...titles };
  const now = new Map(after.map((r) => [r.page, r.key]));
  const moved = before.filter((r) => now.has(r.page) && now.get(r.page) !== r.key && titles[r.key]);
  for (const r of moved) if (!elsewhere.has(r.key)) delete out[r.key];
  for (const r of moved) out[/** @type {string} */ (now.get(r.page))] = titles[r.key];
  return out;
}

/** The titles as the marker leaves them: it showed every one of this volume, so an empty one was emptied.
 * @param {Record<string, string>} titles @param {string[]} before @param {Mark[]} marks @param {Set<string>} elsewhere */
export function titledBy(titles, before, marks, elsewhere) {
  const out = { ...titles };
  for (const k of before) if (!elsewhere.has(k)) delete out[k];
  for (const r of rows(marks)) {
    const t = r.front ? titles[r.key]?.trim() || r.title : r.title.trim();
    if (t) out[r.key] = t;
  }
  return out;
}

/** What was left out stays left out under its new number. @param {string[]} left @param {{ page: number, key: string }[]} before @param {{ page: number, key: string }[]} after */
export function leftOut(left, before, after) {
  const pages = new Set(before.filter((r) => left.includes(r.key)).map((r) => r.page));
  return after.filter((r) => pages.has(r.page)).map((r) => r.key);
}

/** The first title found for each chapter; the sources are in order of trust. @param {{ titles: Record<string, string> }[]} found */
export const firstOf = (found) => Object.assign({}, ...[...found].reverse().map((f) => f.titles));

/** Find and replace in titles. Throws when the pattern is no pattern. @param {Record<string, string>} titles @param {string[]} keys @param {string} find @param {string} by @param {boolean} pattern */
export function replaced(titles, keys, find, by, pattern) {
  const re = pattern ? new RegExp(find, "g") : null;
  /** @type {Record<string, string>} */
  const out = {};
  for (const k of keys) {
    const t = titles[k];
    if (!t || !find) continue;
    const n = (re ? t.replace(re, by) : t.replaceAll(find, by)).replace(/\s+/g, " ").trim();
    if (n !== t) out[k] = n;
  }
  return out;
}

/** Leaves out, or takes back, every chapter between two rows. @param {string[]} left @param {string[]} keys @param {number} from @param {number} to @param {boolean} take */
export function range(left, keys, from, to, take) {
  const some = new Set(keys.slice(Math.min(from, to), Math.max(from, to) + 1));
  const rest = left.filter((k) => !some.has(k));
  return take ? rest : [...rest, ...some];
}

/** `Chapter 012.5 (V03) - Title.cbz`, as the server will name it. @param {string} k @param {number|null} volume @param {string} title */
export function fileName(k, volume, title) {
  const [n, sub] = k.split(".");
  const t = title.trim().replace(/[/\\:*?"<>|]/g, "_");
  return `Chapter ${n.padStart(3, "0")}${sub ? `.${sub}` : ""}${volume === null ? "" : ` (V${String(volume).padStart(2, "0")})`}${t ? ` - ${t}` : ""}.cbz`;
}

/** Chapters that would have one name: "volume|key" of each that is there twice. @param {Volume[]} volumes @param {Record<string, string[]>} exclude */
export function twice(volumes, exclude) {
  const seen = new Set();
  const out = new Set();
  for (const v of volumes)
    for (const c of v.chapters) {
      if (exclude[v.name]?.includes(c.key)) continue;
      const id = `${v.number}|${c.key}`;
      if (seen.has(id)) out.add(id);
      seen.add(id);
    }
  return out;
}

/** 0-based pages as people read them: [0,1,2,8] → "1–3, 9". @param {number[]} pages */
export function ranges(pages) {
  /** @type {[number, number][]} */
  const runs = [];
  for (const p of pages) {
    const last = runs.at(-1);
    if (last && p === last[1] + 1) last[1] = p;
    else runs.push([p, p]);
  }
  return runs.map(([a, b]) => (a === b ? `${a + 1}` : `${a + 1}–${b + 1}`)).join(", ");
}

/** @param {string} path @param {string} name */
export const join = (path, name) => [path, name].filter(Boolean).join("/");

/** @param {number} bytes */
export const size = (bytes) =>
  bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : bytes >= 1e6 ? `${Math.round(bytes / 1e6)} MB` : `${Math.max(1, Math.round(bytes / 1e3))} kB`;

export const DEFAULTS = { auto: true, distance: 1, effort: 9, jpeg: "modular", png_distance: /** @type {number|null} */ (null), png_modular: false, progressive: false, faster_decoding: 0, workers: 1 };

/** @template T @param {string} name @param {T} otherwise @returns {T} */
function load(name, otherwise) {
  try {
    return { ...otherwise, ...JSON.parse(localStorage.getItem(name) ?? "{}") };
  } catch {
    return otherwise;
  }
}
/** @param {string} name @param {unknown} value */
function save(name, value) {
  try {
    localStorage.setItem(name, JSON.stringify(value));
  } catch {
    /* a private window: it is kept until the page closes */
  }
}

// The review is kept in this browser by source, so closing the page loses no hand-made list.
/** @param {string} path @returns {Work} */
export const loadWork = (path) => load(`tankobon.prepare.work.${path}`, { series: "", find: "", replace: "", breaks: {}, titles: {}, exclude: {} });
/** @param {string} path @param {Work} work */
export const saveWork = (path, work) => save(`tankobon.prepare.work.${path}`, work);
export const loadConversion = () => load("tankobon.prepare.conversion", DEFAULTS);
/** @param {typeof DEFAULTS} c */
export const saveConversion = (c) => save("tankobon.prepare.conversion", c);
/** Whether titles are looked up as a folder is opened. */
export const lookingUp = () => load("tankobon.prepare.lookup", { on: true }).on;
/** @param {boolean} on */
export const setLookingUp = (on) => save("tankobon.prepare.lookup", { on });
