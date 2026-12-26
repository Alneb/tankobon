// Search across sources (Mihon's global search): page 1 of each source, five sources at a time. The results live
// here, not in the page, so going into a series and back shows them again, and searching the same words again
// asks only the sources that had not answered.

import { api } from "./api.js";

const AT_ONCE = 5;

/** @typedef {{ url: string, title: string, thumbnail_url: string|null }} Manga */
/** @typedef {{ status: "waiting"|"asking"|"done"|"failed", mangas: Manga[], library: Record<string, number>, error: string }} Result */

/** @type {{ query: string, results: Record<string, Result>, running: boolean }} */
export const search = $state({ query: "", results: {}, running: false });

let generation = 0;

/** Asks `sources` (ids) for `query`. Sources that already answered this query keep their answer.
 * @param {string} query @param {string[]} sources */
export async function run(query, sources) {
  if (query !== search.query) {
    search.query = query;
    search.results = {};
  }
  const gen = ++generation;
  const todo = sources.filter((id) => search.results[id]?.status !== "done");
  for (const id of todo) search.results[id] = { status: "waiting", mangas: [], library: {}, error: "" };
  if (!query || !todo.length) return;
  search.running = true;
  const queue = [...todo];
  /** Takes sources off the queue until it is empty. */
  async function worker() {
    for (let id = queue.shift(); id !== undefined; id = queue.shift()) {
      if (gen !== generation) return;
      search.results[id].status = "asking";
      try {
        const r = await api.search(id, query, 1, undefined, true);
        if (gen !== generation) return;
        // Sources repeat a series in one page now and then; keep the first.
        const seen = new Set();
        const mangas = r.mangas.filter((/** @type {Manga} */ m) => !seen.has(m.url) && seen.add(m.url));
        search.results[id] = { status: "done", mangas, library: r.library ?? {}, error: "" };
      } catch (e) {
        if (gen !== generation) return;
        search.results[id] = { status: "failed", mangas: [], library: {}, error: String(/** @type {Error} */ (e).message) };
      }
    }
  }
  await Promise.all(Array.from({ length: AT_ONCE }, worker));
  if (gen === generation) search.running = false;
}

/** Stops asking: sources not yet asked stay "waiting" and are asked by the next run. */
export function stop() {
  generation++;
  search.running = false;
  for (const r of Object.values(search.results)) if (r.status === "asking") r.status = "waiting";
}
