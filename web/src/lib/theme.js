// The theme follows the system unless you pick one in More (kept in this browser only).
const KEY = "tankobon.theme";

/** @returns {"system" | "light" | "dark"} */
export function getTheme() {
  const t = localStorage.getItem(KEY);
  return t === "light" || t === "dark" ? t : "system";
}

/** @param {"system" | "light" | "dark"} [t] */
export function applyTheme(t) {
  if (t) {
    if (t === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, t);
  }
  const v = getTheme();
  if (v === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = v;
}
