// The download queue as every screen sees it: fetched once, then kept current by the server's events
// (`/api/events`) for as long as some screen watches it.
import { api } from "./api.js";
import { listen } from "./events.svelte.js";

/** @typedef {{ chapter_id: number, series_id: number, series_title: string, chapter_name: string, source: string, state: "queued"|"downloading"|"error", error: string|null, done: number|null, total: number|null }} QueueItem */

export const queue = $state({
  /** @type {QueueItem[]} */
  items: [],
  paused: false,
  /** Bumped whenever the list changes, so screens can reload what depends on it (downloaded marks). */
  version: 0,
  loaded: false,
});

/** @type {(() => void)|null} */
let stop = null;
let watchers = 0;

export async function reload() {
  try {
    const r = await api.downloads();
    queue.items = r.items;
    queue.paused = r.paused;
    queue.loaded = true;
    queue.version++;
  } catch {
    /* the next event tries again */
  }
}

/** @param {MessageEvent} e */
function onProgress(e) {
  /** @type {{ running: { chapter_id: number, done: number, total: number }[] }} */
  const { running } = JSON.parse(e.data);
  for (const p of running) {
    const it = queue.items.find((i) => i.chapter_id === p.chapter_id);
    if (it) {
      it.state = "downloading";
      it.done = p.done;
      it.total = p.total;
    }
  }
}

/** Starts following the queue; answers a function that stops. Call from an `$effect`. */
export function watch() {
  watchers++;
  stop ??= listen({ queue: reload, progress: onProgress, open: reload });
  reload();
  return () => {
    watchers--;
    if (watchers === 0 && stop) {
      stop();
      stop = null;
    }
  };
}

/** The queue entry of a chapter, if it has one. @param {number} chapter */
export const entry = (chapter) => queue.items.find((i) => i.chapter_id === chapter);
