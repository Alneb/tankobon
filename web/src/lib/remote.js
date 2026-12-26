// What a source said about a series while browsing, kept for the series page (which the source is asked again
// anyway: this only fills the page while it loads, and survives a reload of it).

const KEY = "tankobon.remote";
const MAX = 200;

/** @param {string} source @param {{ url: string }} manga */
export function remember(source, manga) {
  const all = read();
  all[`${source}\n${manga.url}`] = manga;
  const keys = Object.keys(all);
  for (const k of keys.slice(0, Math.max(0, keys.length - MAX))) delete all[k];
  try {
    sessionStorage.setItem(KEY, JSON.stringify(all));
  } catch {
    /* full: the page asks the source */
  }
}

/** @param {string} source @param {string} url @returns {any|null} */
export function recall(source, url) {
  return read()[`${source}\n${url}`] ?? null;
}

/** @returns {Record<string, any>} */
function read() {
  try {
    return JSON.parse(sessionStorage.getItem(KEY) ?? "{}");
  } catch {
    return {};
  }
}
