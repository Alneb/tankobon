// Prepare's queue as its screens see it: fetched, then kept current by the server's events while one is open.
import { api } from "../lib/api.js";
import { listen } from "../lib/events.svelte.js";

/** @typedef {{ id: number, path: string, series: string, state: "queued"|"running"|"paused"|"done"|"failed", result: string|null, percent?: number, phase?: string, stopping?: boolean, outcome?: { chapters: number, kept: number, bytes_before: number, bytes_after: number, recipes: Record<string, number>, failed: number } }} Job */

export const prepare = $state({
  loaded: false,
  error: "",
  /** Whether the server has a raw folder. */
  ready: false,
  tools: { cjxl: false, bsdtar: false, tesseract: false },
  cpus: 1,
  /** @type {Job[]} */
  jobs: [],
});

export async function reload() {
  try {
    Object.assign(prepare, await api.prepare(), { loaded: true, error: "" });
  } catch (e) {
    Object.assign(prepare, { loaded: true, error: /** @type {Error} */ (e).message });
  }
}

/** Follows the queue; answers a function that stops. Call from an `$effect`. */
export function watch() {
  reload();
  return listen({
    "prepare-jobs": reload,
    open: reload,
    prepare: (e) => {
      const p = JSON.parse(e.data);
      const job = prepare.jobs.find((j) => j.id === p.id);
      if (job) Object.assign(job, { state: "running", percent: p.percent, phase: p.phase });
      else reload();
    },
  });
}
