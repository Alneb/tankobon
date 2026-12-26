// Prepare's rules without a screen: chapter numbers, a volume's marks (which pages begin a chapter), and what the
// review sends to the server. Every edit answers a new value; tests/prepare.test.js runs them in node.

/** @typedef {{ starts: number[], first?: number, nums?: string[] }} Breaks */
/** @typedef {{ key: string, known: boolean, start: number, pages: number }} Chapter */
/** @typedef {{ name: string, path: string, number: number|null, method: string, chapters: Chapter[], pages: string[] }} Volume */
/** A page that begins a chapter; `num` "" counts on from the one before. @typedef {{ page: number, num: string, title: string }} Mark */
/** @typedef {{ page: number, key: string, title: string, front: boolean, counted: boolean }} Row */
/** @typedef {{ num: number|null, title: string, printed: number|null, index: number|null, snapped: boolean }} Entry */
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

/** The marks a volume opens with: what the server found in it. @param {Volume} v @param {Record<string, string>} titles @returns {Mark[]} */
export const marksOf = (v, titles) => sorted(v.chapters.map((c) => ({ page: c.start, num: c.key, title: titles[c.key] ?? "" })));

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

/** @param {Mark[]} marks @returns {Breaks} */
export function toBreaks(marks) {
  const r = rows(marks).filter((x) => !x.front);
  return { starts: r.map((x) => x.page), first: whole(r[0].key), nums: r.map((x) => x.key) };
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

/** The contents page's entries with another offset between printed pages and files. @param {Entry[]} entries @param {number} offset @param {number} count */
export const shifted = (entries, offset, count) =>
  entries.map((e) => {
    if (e.printed === null) return e;
    const i = e.printed - 1 + offset;
    return { ...e, index: i >= 0 && i < count ? i : null };
  });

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

/** One chapter's number changed in the review: its volume's marks are from then on set by hand. @param {Volume} v @param {number} i @param {string} num @returns {Breaks|null} */
export function renumber(v, i, num) {
  const k = key(num);
  if (k === null || k === v.chapters[i].key) return null;
  return toBreaks(marksOf({ ...v, chapters: v.chapters.map((c, j) => (j === i ? { ...c, key: k } : c)) }, {}));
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

export const DEFAULTS = { auto: true, distance: 1, effort: 9, jpeg: "modular", png_distance: /** @type {number|null} */ (null), progressive: false, faster_decoding: 0, workers: 1 };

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
