// Library updates as every screen sees them: the running update's progress, the last report, the settings and the
// Updates badge. The shell watches it for as long as the app is open (one connection, shared with the downloads).
import { api } from "./api.js";
import { listen } from "./events.svelte.js";

/**
 * @typedef {{ trigger: string, category: number|null, started_at: number, total: number, done: number, new_chapters: number, errors: number, current: string[], cancelling: boolean }} Running
 * @typedef {{ series_id: number, title: string, new_chapters: number, queued: number }} Found
 * @typedef {{ series_id: number, title: string, reason: "completed"|"unread"|"not_started"|"not_expected", until: number|null }} Skipped
 * @typedef {{ series_id: number, title: string, source: string, source_name: string, error: string }} Failed
 * @typedef {{ trigger: string, category: number|null, started_at: number, finished_at: number|null, checked: number, total: number, new_chapters: number, queued: number, cancelled: boolean, found: Found[], skipped: Skipped[], errors: Failed[] }} Report
 * @typedef {{ interval_hours: number, include: number[], exclude: number[], skip_completed: boolean, skip_unread: boolean, skip_not_started: boolean, smart: boolean, auto_download: boolean, download_include: number[], download_exclude: number[], download_new_only: boolean, download_if_caught_up: boolean, download_limit: number, download_ahead: number, delete_after_read: number|null, delete_on_mark_read: boolean, delete_exclude: number[] }} Settings
 */

export const updates = $state({
  /** @type {Running|null} */
  running: null,
  /** @type {Report|null} */
  last: null,
  /** @type {Settings|null} */
  settings: null,
  /** @type {number|null} */
  next_run: null,
  /** Unread chapters that arrived since Updates was last looked at. */
  unseen: 0,
  /** Bumped when an update ends, so the Updates list reloads. */
  version: 0,
});

export async function reload() {
  try {
    const [s, u] = await Promise.all([api.updateStatus(), api.updates()]);
    updates.running = s.running;
    updates.last = s.last;
    updates.settings = s.settings;
    updates.next_run = s.next_run;
    updates.unseen = u.unseen;
  } catch {
    /* the next event tries again */
  }
}

/** @param {MessageEvent} e */
function onUpdate(e) {
  const p = JSON.parse(e.data);
  // A fallen-behind stream sends `{}`: fetch everything again.
  if (p.started_at == null) reload();
  else updates.running = p;
}

async function onDone() {
  // The new report first, so the old one does not show in between.
  await reload();
  updates.running = null;
  updates.version++;
}

/** Starts following updates; answers a function that stops. */
export function watch() {
  reload();
  return listen({ update: onUpdate, "update-done": onDone, open: reload });
}

/** Updates now (or one category). Answers an error message, if it could not start. @param {number} [category] */
export async function start(category) {
  try {
    const r = await api.startUpdate(category);
    // Show the update at once, not when its first event arrives.
    if (r?.running) updates.running = r.running;
    return "";
  } catch (e) {
    return /** @type {Error} */ (e).message;
  }
}

/** Why an update left a series alone, in words. @param {Skipped} s */
export function why(s) {
  switch (s.reason) {
    case "completed":
      return "Completed";
    case "unread":
      return "Has unread chapters";
    case "not_started":
      return "Not started";
    case "not_expected":
      return "No new chapter expected yet";
    default:
      return s.reason;
  }
}
