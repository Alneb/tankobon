// Guest links: the app opened at /s/<token>/ shows one shared series and talks only to /s/<token>/api (the proxy lets
// /s/ through without signing in, and nothing else). `base` is put in front of every API call and app path.

/** The link's token when this is a guest page, else null. */
export const guest = /^\/s\/([A-Za-z0-9]{1,64})(?:\/|$)/.exec(location.pathname)?.[1] ?? null;

/** "/s/<token>" for a guest, "" for the owner. */
export const base = guest ? `/s/${guest}` : "";
