// The server's events (`/api/events`): one connection, opened while some screen listens and closed after the last
// one stops. After a dropped connection the browser reconnects, and listeners hear `open` to fetch what they missed.

/** @type {EventSource|null} */
let source = null;
/** @type {Map<string, Set<(e: MessageEvent) => void>>} */
const listeners = new Map();

/** @param {string} kind */
function attach(kind) {
  source?.addEventListener(kind, (e) => {
    for (const f of listeners.get(kind) ?? []) f(/** @type {MessageEvent} */ (e));
  });
}

/**
 * Listens to events of the given kinds (`queue`, `progress`, `update`, `update-done`, `open`); answers a function that
 * stops listening. Call from an `$effect` or a store's own watch.
 * @param {Record<string, (e: MessageEvent) => void>} handlers
 */
export function listen(handlers) {
  for (const [kind, f] of Object.entries(handlers)) {
    let set = listeners.get(kind);
    if (!set) {
      set = new Set();
      listeners.set(kind, set);
      attach(kind);
    }
    set.add(f);
  }
  if (!source) {
    source = new EventSource("/api/events");
    for (const kind of listeners.keys()) attach(kind);
  }
  return () => {
    for (const [kind, f] of Object.entries(handlers)) listeners.get(kind)?.delete(f);
    if ([...listeners.values()].every((s) => s.size === 0) && source) {
      source.close();
      source = null;
      listeners.clear();
    }
  };
}
