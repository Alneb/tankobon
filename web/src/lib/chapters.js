// Chapter helpers shared by the series page and the reader.

/**
 * The work a chapter belongs to, for series that hold several in one folder ("NOiSE - Chapter 003 …" next to
 * "Chapter 003 …"): the text before "Chapter"/"Ch."/"Episode" when it ends in " - ". Empty for the main work.
 * @param {{ name?: string }|null|undefined} c
 */
export const work = (c) => /^(.*?)\s+-\s+(?:chapter|ch\.?|episode|ep\.?)\s*\d/i.exec(c?.name ?? "")?.[1]?.toLowerCase() ?? "";

/**
 * Whole chapters missing between two of the same work (Mihon counts whole numbers only). A jump of 50 or more is
 * two numberings (a reboot, a side story numbered apart), not a hole.
 * @param {{ name?: string, number?: number|null }|null|undefined} a @param {{ name?: string, number?: number|null }|null|undefined} b
 */
export function missing(a, b) {
  if (!a || !b || a.number == null || b.number == null || work(a) !== work(b)) return 0;
  const gap = Math.abs(Math.floor(b.number) - Math.floor(a.number)) - 1;
  return gap > 0 && gap < 50 ? gap : 0;
}

/**
 * How a series' chapter list is shown (Mihon's per-series chapter flags). Filters are 1 = only these, -1 = leave
 * these out, 0 = all. `excluded` hides scanlators everywhere the list is used, the reader included.
 * @typedef {{ sort: "source"|"number"|"date", desc: boolean, downloaded: number, unread: number, bookmarked: number, excluded: string[], title: "name"|"number" }} ChapterView
 */

/** @type {ChapterView} */
const BUILT_IN = { sort: "source", desc: true, downloaded: 0, unread: 0, bookmarked: 0, excluded: [], title: "name" };
const DEFAULT_KEY = "tankobon.chapterView";

/** The view new series start with: the one last saved as default, else Mihon's (source order, newest first). */
export function defaultView() {
  try {
    const saved = JSON.parse(localStorage.getItem(DEFAULT_KEY) ?? "null");
    if (saved) return clean({ ...saved, excluded: [] });
  } catch {
    /* fall through */
  }
  // The single setting the first versions kept.
  return { ...BUILT_IN, desc: localStorage.getItem("tankobon.chapterOrder") !== "asc" };
}

/** @param {ChapterView} v */
export const saveDefault = (v) => localStorage.setItem(DEFAULT_KEY, JSON.stringify({ ...v, excluded: [] }));

/** A series' saved view (its `chapter_view` JSON), else the default. @param {string|null|undefined} json */
export function viewOf(json) {
  try {
    const v = JSON.parse(json ?? "null");
    if (v && typeof v === "object") return clean({ ...defaultView(), ...v });
  } catch {
    /* not ours */
  }
  return defaultView();
}

/** @param {any} v @returns {ChapterView} */
function clean(v) {
  const tri = (/** @type {any} */ x) => (x === 1 || x === -1 ? x : 0);
  return {
    sort: ["source", "number", "date"].includes(v.sort) ? v.sort : "source",
    desc: v.desc !== false,
    downloaded: tri(v.downloaded),
    unread: tri(v.unread),
    bookmarked: tri(v.bookmarked),
    excluded: Array.isArray(v.excluded) ? v.excluded.filter((/** @type {any} */ s) => typeof s === "string") : [],
    title: v.title === "number" ? "number" : "name",
  };
}

/** Whether a view hides anything. @param {ChapterView} v */
export const filtering = (v) => !!(v.downloaded || v.unread || v.bookmarked || v.excluded.length);

/**
 * The scanlators of a chapter; a chapter may name several ("Group A & Group B" stays one name, as sources send it).
 * @param {{ scanlator?: string|null }} c
 */
const scanlator = (c) => c.scanlator?.trim() || "";

/** Every scanlator in a list, most chapters first. @param {{ scanlator?: string|null }[]} chapters */
export function scanlators(chapters) {
  /** @type {Map<string, number>} */
  const n = new Map();
  for (const c of chapters) if (scanlator(c)) n.set(scanlator(c), (n.get(scanlator(c)) ?? 0) + 1);
  return [...n].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([name, count]) => ({ name, count }));
}

/**
 * Chapters as the view says, from a list in reading order (first chapter first).
 * @template {{ id: number, number?: number|null, scanlator?: string|null, uploaded_at?: number|null, fetched_at: number, downloaded: boolean, read: boolean, bookmarked: boolean }} C
 * @param {C[]} chapters @param {ChapterView} v @param {{ keep?: number, order?: boolean }} [opts] keep: an id never filtered out (the open chapter); order: false keeps reading order
 * @returns {C[]}
 */
export function applyView(chapters, v, opts = {}) {
  const tri = (/** @type {number} */ f, /** @type {boolean} */ has) => f === 0 || (f === 1) === has;
  const out = chapters.filter(
    (c) =>
      c.id === opts.keep ||
      (tri(v.downloaded, c.downloaded) && tri(v.unread, !c.read) && tri(v.bookmarked, c.bookmarked) && !v.excluded.includes(scanlator(c))),
  );
  if (opts.order === false) return out;
  const at = new Map(chapters.map((c, i) => [c.id, i]));
  const pos = (/** @type {C} */ c) => at.get(c.id) ?? 0;
  /** @type {(a: C, b: C) => number} */
  const by =
    v.sort === "number"
      ? (a, b) => (a.number ?? -1) - (b.number ?? -1) || pos(a) - pos(b)
      : v.sort === "date"
        ? (a, b) => (a.uploaded_at ?? a.fetched_at) - (b.uploaded_at ?? b.fetched_at) || pos(a) - pos(b)
        : (a, b) => pos(a) - pos(b);
  out.sort(by);
  if (v.desc) out.reverse();
  return out;
}
