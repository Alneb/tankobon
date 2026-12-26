// Source languages: names for codes ("pt-BR" → "Portuguese (Brazil)"), and which ones you browse (Mihon's language
// filter: an extension like MangaDex has 60 sources, one a language; you want a few). Kept per browser.

const KEY = "tankobon.langs";
const names = (() => {
  try {
    return new Intl.DisplayNames(["en"], { type: "language" });
  } catch {
    return null;
  }
})();

/** @param {string} code */
export function langName(code) {
  if (code === "all" || code === "multi") return "All languages";
  if (code === "other" || !code) return "Other";
  try {
    return names?.of(code) ?? code;
  } catch {
    return code;
  }
}

/** Sort order: "all" first, then by name. @param {string} a @param {string} b */
export const byLang = (a, b) => (a === "all" ? -1 : b === "all" ? 1 : langName(a).localeCompare(langName(b)));

/** The languages you browse: saved, else this browser's languages plus English and "all". @returns {string[]} */
export function shownLangs() {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (Array.isArray(saved)) return saved;
  } catch {
    /* unreadable: defaults */
  }
  const mine = (navigator.languages ?? [navigator.language]).flatMap((l) => [l, l.split("-")[0]]);
  return [...new Set(["all", "multi", "en", ...mine])];
}

/** @param {string[]} langs */
export function setShownLangs(langs) {
  localStorage.setItem(KEY, JSON.stringify(langs));
}

/** Whether a source of this language is shown. @param {string[]} shown @param {string} lang */
export function isShown(shown, lang) {
  return shown.includes(lang) || shown.includes(lang.split("-")[0]) || lang === "all" || lang === "multi";
}
