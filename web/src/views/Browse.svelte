<script>
  // Browse (Mihon's): Sources, the places to find series, and Extensions, what provides them. Sources are grouped
  // by language (only the languages you browse; MangaDex alone has 60), with pinned and last used on top.
  import { api } from "../lib/api.js";
  import { route, navigate } from "../lib/router.svelte.js";
  import { langName, byLang, shownLangs, setShownLangs, isShown } from "../lib/langs.js";
  import Icon from "../lib/Icon.svelte";
  import Sheet from "../lib/Sheet.svelte";

  /** @typedef {{ id: string, pkg: string, name: string, lang: string, supports_latest: boolean, pinned: boolean, last_used_at: number|null, nsfw: boolean, icon_url: string|null }} Source */
  /** @typedef {{ pkg: string, name: string, version_name: string, lib: string, nsfw: boolean, icon_url: string, langs: string[], sources: number, repo: string }} Available */
  /** @typedef {{ extension: { pkg: string, name: string, version_name: string, nsfw: boolean, icon_url: string|null }, update: string|null }} Installed */

  const tab = $derived(route.current.query.get("tab") === "extensions" ? "extensions" : "sources");

  /** @type {{ bridge: boolean, sources: Source[] }|null} */
  let srcs = $state(null);
  /** @type {{ bridge: boolean, repos: { url: string, name: string|null, error: string|null }[], installed: Installed[], available: Available[] }|null} */
  let exts = $state(null);
  let error = $state("");
  let shown = $state(shownLangs());
  let adult = $state(localStorage.getItem("tankobon.adult") !== "0");
  $effect(() => localStorage.setItem("tankobon.adult", adult ? "1" : "0"));
  let langPanel = $state(false);
  let repoPanel = $state(false);
  let repoText = $state("");
  let q = $state("");
  /** The words for a search across all sources. */
  let gq = $state("");
  /** Package → what is happening to it ("install", "remove"), or an error. */
  /** @type {Record<string, string>} */
  let busy = $state({});
  /** @type {Record<string, string>} */
  let failed = $state({});
  let refreshing = $state(false);

  async function loadSources() {
    try {
      srcs = await api.sources();
    } catch (e) {
      error = String(/** @type {Error} */ (e).message);
    }
  }
  /** @param {boolean} [refresh] */
  async function loadExtensions(refresh = false) {
    refreshing = refresh;
    try {
      exts = await api.extensions(refresh);
    } catch (e) {
      error = String(/** @type {Error} */ (e).message);
    } finally {
      refreshing = false;
    }
  }
  $effect(() => {
    if (tab === "sources") loadSources();
    else loadExtensions();
  });

  const visible = $derived((srcs?.sources ?? []).filter((s) => isShown(shown, s.lang) && (adult || !s.nsfw)));
  const pinned = $derived(visible.filter((s) => s.pinned));
  const lastUsed = $derived(
    visible
      .filter((s) => !s.pinned && s.last_used_at)
      .sort((a, b) => (b.last_used_at ?? 0) - (a.last_used_at ?? 0))
      .slice(0, 1),
  );
  const byLanguage = $derived.by(() => {
    /** @type {Map<string, Source[]>} */
    const m = new Map();
    for (const s of visible) {
      if (s.pinned) continue;
      if (!m.has(s.lang)) m.set(s.lang, []);
      m.get(s.lang)?.push(s);
    }
    return [...m.entries()].sort(([a], [b]) => byLang(a, b));
  });
  const allLangs = $derived([...new Set((srcs?.sources ?? []).map((s) => s.lang))].sort(byLang));
  const hiddenCount = $derived((srcs?.sources.length ?? 0) - visible.length);

  /** @param {Source} s */
  async function pin(s) {
    s.pinned = !s.pinned;
    try {
      await api.pinSource(s.id, s.pinned);
    } catch {
      s.pinned = !s.pinned;
    }
  }

  /** @param {string} lang @param {boolean} on */
  function toggleLang(lang, on) {
    shown = on ? [...shown, lang] : shown.filter((l) => l !== lang);
    setShownLangs(shown);
  }

  // Extensions ---------------------------------------------------------------------------------------------------
  const needle = $derived(q.trim().toLowerCase());
  /** @param {{ name: string, pkg: string }} e */
  const matches = (e) => !needle || e.name.toLowerCase().includes(needle) || e.pkg.toLowerCase().includes(needle);
  const updates = $derived((exts?.installed ?? []).filter((i) => i.update && matches(i.extension)));
  const installed = $derived((exts?.installed ?? []).filter((i) => !i.update && matches(i.extension)));
  /** An extension's language: its one language, or "all" for a multi-language one. @param {Available} a */
  const extLang = (a) => (a.langs.length === 1 ? a.langs[0] : "all");
  const available = $derived.by(() => {
    /** @type {Map<string, Available[]>} */
    const m = new Map();
    for (const a of exts?.available ?? []) {
      const l = extLang(a);
      if (!matches(a) || !isShown(shown, l) || (a.nsfw && !adult)) continue;
      if (!m.has(l)) m.set(l, []);
      m.get(l)?.push(a);
    }
    for (const list of m.values()) list.sort((a, b) => a.name.localeCompare(b.name));
    return [...m.entries()].sort(([a], [b]) => byLang(a, b));
  });

  /** @param {string} pkg */
  async function install(pkg) {
    busy[pkg] = "install";
    delete failed[pkg];
    try {
      await api.install(pkg);
      await loadExtensions();
    } catch (e) {
      failed[pkg] = String(/** @type {Error} */ (e).message);
    } finally {
      delete busy[pkg];
    }
  }
  /** @param {string} pkg */
  async function uninstall(pkg) {
    busy[pkg] = "remove";
    try {
      await api.uninstall(pkg);
      await loadExtensions();
    } catch (e) {
      failed[pkg] = String(/** @type {Error} */ (e).message);
    } finally {
      delete busy[pkg];
    }
  }
  async function updateAll() {
    for (const u of updates) await install(u.extension.pkg);
  }

  async function openRepos() {
    const r = await api.repos();
    repoText = r.urls.join("\n");
    repoPanel = true;
  }
  async function saveRepos() {
    try {
      await api.setRepos(repoText.split(/\s+/).filter(Boolean));
      repoPanel = false;
      await loadExtensions(true);
    } catch (e) {
      error = String(/** @type {Error} */ (e).message);
    }
  }
</script>

<header>
  <h1>Browse</h1>
  <div class="tools">
    {#if tab === "extensions"}
      <input class="field search" type="search" placeholder="Search extensions" bind:value={q} aria-label="Search extensions" />
      <button class="btn icon" onclick={() => loadExtensions(true)} disabled={refreshing} aria-label="Check the repositories again" title="Check the repositories again"><Icon name="refresh" /></button>
      <button class="btn" onclick={openRepos}>Repositories</button>
    {/if}
    {#if tab === "sources"}
      <form class="global" role="search" onsubmit={(e) => { e.preventDefault(); if (gq.trim()) navigate(`/browse/search?q=${encodeURIComponent(gq.trim())}`); }}>
        <input class="field search" type="search" placeholder="Search all sources" bind:value={gq} aria-label="Search all sources" />
      </form>
    {/if}
    <button class="btn" onclick={() => (langPanel = true)}>Show</button>
  </div>
</header>
<nav class="tabs" aria-label="Browse">
  <button class={{ on: tab === "sources" }} aria-current={tab === "sources" ? "page" : undefined} onclick={() => navigate("/browse", { replace: true })}>Sources</button>
  <button class={{ on: tab === "extensions" }} aria-current={tab === "extensions" ? "page" : undefined} onclick={() => navigate("/browse?tab=extensions", { replace: true })}>
    Extensions{#if exts && exts.installed.some((i) => i.update)}<span class="n up">{exts.installed.filter((i) => i.update).length}</span>{/if}
  </button>
</nav>

{#if error}<p class="note err">{error}</p>{/if}

{#if tab === "sources"}
  {#snippet row(/** @type {Source} */ s)}
    <li>
      <a href="/browse/source/{s.id}" class="src">
        {#if s.icon_url}<img src="/api/extensions/{encodeURIComponent(s.pkg)}/icon" alt="" loading="lazy" />{:else}<span class="ph" aria-hidden="true"><Icon name="browse" size={18} /></span>{/if}
        <span class="name">{s.name}</span>
        <span class="label">{s.lang}</span>
        {#if s.nsfw}<span class="label adult" title="Has adult series">18+</span>{/if}
      </a>
      {#if s.supports_latest}<a class="btn small" href="/browse/source/{s.id}?list=latest">Latest</a>{/if}
      <button class={["btn icon small", { lit: s.pinned }]} onclick={() => pin(s)} aria-pressed={s.pinned} aria-label={s.pinned ? `Unpin ${s.name}` : `Pin ${s.name}`} title={s.pinned ? "Unpin" : "Pin to the top"}><Icon name={s.pinned ? "bookmarked" : "bookmark"} size={16} /></button>
    </li>
  {/snippet}
  <ul class="rows">
    <li>
      <a href="/library" class="src">
        <span class="ph" aria-hidden="true"><Icon name="library" size={18} /></span>
        <span class="name">Local</span>
        <span class="label">The library folder</span>
      </a>
    </li>
  </ul>
  {#if !srcs}
    <p class="note">Loading…</p>
  {:else if !srcs.bridge}
    <div class="empty">
      <h2>Online sources are off</h2>
      <p>This server runs without the extension helper. Start tankobon with <code>--bridge</code> pointing at it to browse online sources.</p>
    </div>
  {:else if srcs.sources.length === 0}
    <div class="empty">
      <h2>No online sources yet</h2>
      <p>Sources come from extensions, the same ones Mihon and Suwayomi use. <a href="/browse?tab=extensions">Install one</a>.</p>
    </div>
  {:else}
    {#if pinned.length}
      <h2 class="label group">Pinned</h2>
      <ul class="rows">{#each pinned as s (s.id)}{@render row(s)}{/each}</ul>
    {/if}
    {#if lastUsed.length}
      <h2 class="label group">Last used</h2>
      <ul class="rows">{#each lastUsed as s (s.id)}{@render row(s)}{/each}</ul>
    {/if}
    {#each byLanguage as [lang, list] (lang)}
      <h2 class="label group">{langName(lang)}</h2>
      <ul class="rows">{#each list as s (s.id)}{@render row(s)}{/each}</ul>
    {/each}
    {#if hiddenCount}
      <p class="note">{hiddenCount} sources are hidden (other languages{adult ? "" : ", 18+"}). <button class="link" onclick={() => (langPanel = true)}>Change</button></p>
    {/if}
  {/if}
{:else}
  {#snippet ext(/** @type {{ pkg: string, name: string, version_name: string, nsfw: boolean, icon_url: string|null }} */ e, /** @type {string} */ detail, /** @type {"install"|"update"|"remove"} */ action)}
    <li class="ext">
      {#if e.icon_url}<img src="/api/extensions/{encodeURIComponent(e.pkg)}/icon" alt="" loading="lazy" />{:else}<span class="ph" aria-hidden="true"><Icon name="browse" size={18} /></span>{/if}
      <span class="what">
        <span class="name">{e.name}{#if e.nsfw}<span class="label adult">18+</span>{/if}</span>
        <span class="label">{detail}</span>
        {#if failed[e.pkg]}<span class="fail">{failed[e.pkg]}</span>{/if}
      </span>
      {#if busy[e.pkg]}
        <span class="label working">{busy[e.pkg] === "remove" ? "Removing…" : "Installing…"}</span>
      {:else if action === "remove"}
        <button class="btn small" onclick={() => uninstall(e.pkg)}>Uninstall</button>
      {:else}
        <button class={["btn small", { primary: action === "update" }]} onclick={() => install(e.pkg)}>{action === "update" ? "Update" : "Install"}</button>
      {/if}
    </li>
  {/snippet}
  {#if !exts}
    <p class="note">Checking the repositories…</p>
  {:else if !exts.bridge}
    <div class="empty">
      <h2>Online sources are off</h2>
      <p>Extensions run in tankobon's extension helper, which this server was started without (<code>--bridge</code>).</p>
    </div>
  {:else}
    {#each exts.repos.filter((r) => r.error) as r (r.url)}<p class="note err">{r.url}: {r.error}</p>{/each}
    {#if updates.length}
      <h2 class="label group">Updates <button class="btn small" onclick={updateAll}>Update all</button></h2>
      <ul class="rows">{#each updates as u (u.extension.pkg)}{@render ext(u.extension, `${u.extension.version_name} → ${u.update}`, "update")}{/each}</ul>
    {/if}
    {#if installed.length}
      <h2 class="label group">Installed</h2>
      <ul class="rows">{#each installed as i (i.extension.pkg)}{@render ext(i.extension, i.extension.version_name, "remove")}{/each}</ul>
    {/if}
    {#if exts.repos.length === 0}
      <div class="empty">
        <h2>No repositories</h2>
        <p>tankobon comes with none. Add the address of a repository's <code>index.pb</code> (the ones Mihon uses) to see what you can install.</p>
        <p><button class="btn primary" onclick={openRepos}>Add a repository</button></p>
      </div>
    {:else}
      {#each available as [lang, list] (lang)}
        <h2 class="label group">{langName(lang)}</h2>
        <ul class="rows">{#each list as a (a.pkg)}{@render ext(a, `${a.version_name}${a.sources > 1 ? ` · ${a.sources} sources` : ""}`, "install")}{/each}</ul>
      {/each}
      {#if !available.length && !installed.length && !updates.length}<p class="note">Nothing matches.</p>{/if}
    {/if}
  {/if}
{/if}

<Sheet bind:open={langPanel} title="Show">
  <fieldset>
    <legend class="label">Content</legend>
    <label class="radio"><input type="checkbox" bind:checked={adult} />Extensions and sources marked 18+</label>
  </fieldset>
  <p class="help">Sources and extensions in the languages you pick. Multi-language ones always show.</p>
  <ul class="opts">
    {#each (tab === "sources" ? allLangs : [...new Set((exts?.available ?? []).map(extLang))].sort(byLang)).filter((l) => l !== "all" && l !== "multi") as l (l)}
      <li><label class="radio"><input type="checkbox" checked={shown.includes(l)} onchange={(e) => toggleLang(l, /** @type {HTMLInputElement} */ (e.target).checked)} />{langName(l)} <span class="label hint">{l}</span></label></li>
    {/each}
  </ul>
</Sheet>

<Sheet bind:open={repoPanel} title="Repositories">
  <p class="help">One address a line: a repository's <code>index.pb</code>, the same addresses Mihon takes. Extensions run code from the repository on this server: add only ones you trust.</p>
  <div class="pad"><textarea class="field repos" rows="5" bind:value={repoText} placeholder="https://…/index.pb" aria-label="Repository addresses"></textarea></div>
  {#snippet footer()}<button class="btn primary" onclick={saveRepos}>Save</button>{/snippet}
</Sheet>

<style>
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 16px;
    padding: 18px 28px;
    border-bottom: 1px solid var(--rule);
  }
  h1 {
    margin: 0;
    font-size: 24px;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--ink);
  }
  .tools {
    margin-left: auto;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .search {
    width: 220px;
  }
  .global {
    display: contents;
  }
  .tabs {
    display: flex;
    gap: 4px;
    padding: 0 20px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .tabs button {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 11px 10px 9px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: none;
    color: var(--muted);
    font-size: 14px;
    cursor: pointer;
  }
  .tabs button.on {
    color: var(--ink);
    border-bottom-color: var(--accent);
    font-weight: 500;
  }
  .n {
    font: 500 11px/1 var(--mono);
    padding: 3px 5px;
    border-radius: 3px;
    background: var(--hover);
    color: var(--muted);
  }
  .n.up {
    background: var(--accent);
    color: var(--accent-ink);
  }
  .group {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 0;
    padding: 18px 28px 6px;
    color: var(--faint);
  }
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .rows li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-right: 20px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .rows li:hover {
    background: var(--hover);
  }
  .src {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 8px 10px 28px;
    text-decoration: none;
  }
  img,
  .ph {
    width: 32px;
    height: 32px;
    flex-shrink: 0;
    border-radius: 7px;
    background: var(--hover);
    object-fit: cover;
  }
  .ph {
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  .name {
    font-weight: 500;
    color: var(--ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .label {
    color: var(--faint);
  }
  .adult {
    margin-left: 6px;
    padding: 2px 4px;
    border: 1px solid var(--rule);
    border-radius: 3px;
    color: var(--muted);
  }
  .btn.small {
    padding: 5px 10px;
    font-size: 13px;
  }
  .btn.icon.small {
    padding: 5px;
  }
  .lit {
    color: var(--accent);
    border-color: var(--accent);
  }
  .ext {
    padding: 10px 20px 10px 28px;
    gap: 14px;
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .fail {
    font-size: 13px;
    color: var(--warn, #b3261e);
  }
  .working {
    color: var(--accent);
  }
  .note {
    margin: 0;
    padding: 12px 28px;
    font-size: 13px;
    color: var(--muted);
  }
  .note.err {
    color: var(--warn, #b3261e);
  }
  .link {
    border: 0;
    background: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  code {
    font-family: var(--mono);
    font-size: 0.92em;
  }
  .repos {
    width: 100%;
    font-family: var(--mono);
    font-size: 13px;
    resize: vertical;
  }
  @media (max-width: 760px) {
    header {
      padding: 14px 16px;
    }
    .tools {
      margin-left: 0;
      width: 100%;
    }
    .search {
      flex: 1;
      width: auto;
    }
    .group {
      padding-left: 16px;
    }
    .src {
      padding-left: 16px;
    }
    .ext {
      padding-left: 16px;
      padding-right: 12px;
    }
    .note {
      padding: 12px 16px;
    }
  }
</style>
