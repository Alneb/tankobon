import { tick } from "svelte";
import { base, guest } from "./base.js";

// A small path router: the server answers every non-API path with the app, so real URLs work and can be shared.

/** @typedef {{ name: string, params: Record<string, string>, query: URLSearchParams }} Route */

/** @type {[string, RegExp, string[]][]} */
const ROUTES = [
  ["library", /^\/(?:library)?\/?$/, []],
  ["updates", /^\/updates\/?$/, []],
  ["history", /^\/history\/?$/, []],
  ["browse", /^\/browse\/?$/, []],
  ["global", /^\/browse\/search\/?$/, []],
  ["source", /^\/browse\/source\/(-?\d+)\/?$/, ["id"]],
  ["remote", /^\/browse\/source\/(-?\d+)\/series\/?$/, ["id"]],
  ["more", /^\/more\/?$/, []],
  ["categories", /^\/more\/categories\/?$/, []],
  ["downloads", /^\/more\/downloads\/?$/, []],
  ["update-settings", /^\/more\/updates\/?$/, []],
  ["shares", /^\/more\/shares\/?$/, []],
  ["prepare", /^\/more\/prepare\/?$/, []],
  ["prepare-review", /^\/more\/prepare\/review\/?$/, []],
  ["series", /^\/series\/(\d+)\/?$/, ["id"]],
  ["read", /^\/read\/(\d+)\/?$/, ["chapter"]],
];

/** @returns {Route} */
function parse() {
  const path = location.pathname.slice(base.length) || "/";
  const query0 = new URLSearchParams(location.search);
  // A guest link: its page, and the reader for its chapters; nothing else.
  if (guest) {
    const m = /^\/read\/(\d+)\/?$/.exec(path);
    return m ? { name: "read", params: { chapter: m[1] }, query: query0 } : { name: "guest", params: {}, query: query0 };
  }
  const query = new URLSearchParams(location.search);
  for (const [name, re, keys] of ROUTES) {
    const m = re.exec(path);
    if (m) return { name, params: Object.fromEntries(keys.map((k, i) => [k, m[i + 1]])), query };
  }
  return { name: "notfound", params: {}, query };
}

export const route = $state({ current: parse() });

/** @param {string} to @param {{ replace?: boolean }} [opts] */
export function navigate(to, opts = {}) {
  if (base && !to.startsWith(base + "/")) to = base + (to.startsWith("/") ? to : `/${to}`);
  if (opts.replace) history.replaceState(null, "", to);
  else {
    // Where you were, for coming back.
    history.replaceState({ y: window.scrollY }, "");
    history.pushState(null, "", to);
  }
  route.current = parse();
  if (!opts.replace) window.scrollTo(0, 0);
}

addEventListener("popstate", async (e) => {
  route.current = parse();
  const y = e.state?.y;
  if (y == null) return;
  await tick();
  window.scrollTo(0, y);
});

/** Turns same-app link clicks into navigation without a page load. @param {MouseEvent} e */
export function linkClick(e) {
  const a = /** @type {HTMLElement} */ (e.target).closest("a");
  if (!a || a.target || e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
  const url = new URL(a.href, location.href);
  if (url.origin !== location.origin || url.pathname.startsWith(`${base}/api/`) || a.hasAttribute("download")) return;
  e.preventDefault();
  navigate(url.pathname + url.search);
}
