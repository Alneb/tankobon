<script>
  // One source (Mihon's browse-source screen): Popular or Latest, or a search with the source's own filters, as a
  // grid of covers that grows as you scroll. Opening a series keeps what the source said about it for its page.
  import { onMount } from "svelte";
  import { api, thumbUrl } from "../lib/api.js";
  import { route, navigate } from "../lib/router.svelte.js";
  import { langName } from "../lib/langs.js";
  import { remember } from "../lib/remote.js";
  import Icon from "../lib/Icon.svelte";
  import Sheet from "../lib/Sheet.svelte";
  import FilterList from "../lib/FilterList.svelte";

  /** @type {{ id: string }} */
  let { id } = $props();

  /** @typedef {{ url: string, title: string, thumbnail_url: string|null }} Manga */

  /** @type {any} */
  let source = $state(null);
  /** @type {"popular"|"latest"|"search"} */
  let kind = $state(route.current.query.get("q") ? "search" : route.current.query.get("list") === "latest" ? "latest" : "popular");
  let query = $state(route.current.query.get("q") ?? "");
  let typed = $state(route.current.query.get("q") ?? "");
  /** @type {Manga[]} */
  let mangas = $state([]);
  /** Results already in the library: url → series id. @type {Record<string, number>} */
  let library = $state({});
  let page = $state(0);
  let hasNext = $state(true);
  let loading = $state(false);
  let error = $state("");
  /** @type {any[]|null} */
  let filters = $state(null);
  let filterPanel = $state(false);
  let filtering = $state(false);
  /** @type {HTMLElement|undefined} */
  let sentinel = $state();
  // Each load belongs to one list; a stale reply (an older list's) is dropped.
  let generation = 0;

  $effect(() => {
    api.sources().then((r) => (source = r.sources.find((/** @type {any} */ s) => s.id === id) ?? null));
  });

  function reset() {
    generation++;
    mangas = [];
    library = {};
    page = 0;
    hasNext = true;
    error = "";
    more();
  }

  async function more() {
    if (loading || !hasNext) return;
    loading = true;
    const gen = generation;
    try {
      const next = page + 1;
      const r =
        kind === "search" || filtering
          ? await api.search(id, query, next, filtering && filters ? changes(filters) : undefined)
          : await api.browse(id, kind, next);
      if (gen !== generation) return;
      // Sources repeat series across pages now and then; keep the first.
      const seen = new Set(mangas.map((m) => m.url));
      mangas = [...mangas, ...r.mangas.filter((/** @type {Manga} */ m) => !seen.has(m.url))];
      library = { ...library, ...r.library };
      page = next;
      hasNext = r.has_next_page && r.mangas.length > 0;
    } catch (e) {
      if (gen === generation) error = String(/** @type {Error} */ (e).message);
    } finally {
      if (gen === generation) loading = false;
    }
    // A tall screen can show the end of the grid right away: keep going while it is in view.
    if (gen === generation && !error && hasNext && sentinel && sentinel.getBoundingClientRect().top < innerHeight + 800) {
      requestAnimationFrame(() => more());
    }
  }

  onMount(reset);

  // Load the next page when the end of the grid comes into view.
  $effect(() => {
    if (!sentinel) return;
    const io = new IntersectionObserver((es) => es.some((e) => e.isIntersecting) && !error && more(), { rootMargin: "800px" });
    io.observe(sentinel);
    return () => io.disconnect();
  });

  /** @param {"popular"|"latest"} k */
  function pick(k) {
    kind = k;
    query = typed = "";
    filtering = false;
    navigate(`/browse/source/${id}${k === "latest" ? "?list=latest" : ""}`, { replace: true });
    reset();
  }

  /** @param {SubmitEvent} e */
  function submit(e) {
    e.preventDefault();
    query = typed.trim();
    kind = query || filtering ? "search" : "popular";
    navigate(`/browse/source/${id}${query ? `?q=${encodeURIComponent(query)}` : ""}`, { replace: true });
    reset();
  }

  async function openFilters() {
    filterPanel = true;
    if (!filters) {
      try {
        filters = await api.filters(id);
      } catch (e) {
        error = String(/** @type {Error} */ (e).message);
      }
    }
  }
  function applyFilters() {
    filtering = true;
    kind = "search";
    filterPanel = false;
    reset();
  }
  async function resetFilters() {
    filters = await api.filters(id);
    filtering = false;
    kind = query ? "search" : "popular";
    filterPanel = false;
    reset();
  }

  /** The filters' states by position, as the sidecar takes them. @param {any[]} list @returns {any[]} */
  function changes(list) {
    return list
      .map((f, index) => (f.type === "header" || f.type === "separator" ? null : { index, state: f.type === "group" ? changes(f.state) : f.state }))
      .filter(Boolean);
  }

  /** @param {Manga} m */
  function open(m) {
    remember(id, m);
    navigate(`/browse/source/${id}/series?url=${encodeURIComponent(m.url)}`);
  }
</script>

<header>
  <a class="btn icon" href="/browse" aria-label="Back to Browse"><Icon name="back" /></a>
  <div class="t">
    <h1>{source?.name ?? "Source"}</h1>
    {#if source}<span class="label">{langName(source.lang)}</span>{/if}
  </div>
  <form class="find" onsubmit={submit} role="search">
    <input class="field" type="search" placeholder="Search {source?.name ?? 'this source'}" bind:value={typed} aria-label="Search this source" />
  </form>
</header>
<nav class="tabs" aria-label="Lists">
  <button class={{ on: kind === "popular" }} onclick={() => pick("popular")}>Popular</button>
  {#if source?.supports_latest}<button class={{ on: kind === "latest" }} onclick={() => pick("latest")}>Latest</button>{/if}
  {#if kind === "search"}<button class="on" disabled>{query ? `“${query}”` : "Filtered"}</button>{/if}
  <button class={["filter", { lit: filtering }]} onclick={openFilters}><Icon name="filter" size={16} />Filter{#if filtering}<span class="dot" aria-label="on"></span>{/if}</button>
</nav>

{#if mangas.length}
  <ul class="grid">
    {#each mangas as m (m.url)}
      <li>
        <a href={library[m.url] ? `/series/${library[m.url]}` : `/browse/source/${id}/series?url=${encodeURIComponent(m.url)}`} class={["card", { in: library[m.url] }]} onclick={(e) => { if (library[m.url]) return; e.preventDefault(); open(m); }}>
          <span class="cover">
            {#if m.thumbnail_url}<img src={thumbUrl(id, m.thumbnail_url)} alt="" loading="lazy" />{/if}
            {#if library[m.url]}<span class="mark label">In library</span>{/if}
          </span>
          <span class="title">{m.title}</span>
        </a>
      </li>
    {/each}
  </ul>
{/if}
{#if error}
  <div class="empty">
    <h2>{mangas.length ? "Could not load more" : "The source did not answer"}</h2>
    <p>{error}</p>
    <p><button class="btn" onclick={() => { error = ""; more(); }}>Try again</button></p>
  </div>
{:else if loading}
  <p class="note">Loading…</p>
{:else if !mangas.length && !hasNext}
  <div class="empty"><h2>Nothing found</h2><p>{kind === "search" ? "Try other words or fewer filters." : "This list is empty."}</p></div>
{/if}
<div bind:this={sentinel} class="sentinel" aria-hidden="true"></div>

<Sheet bind:open={filterPanel} title="Filter">
  {#if filters}
    {#if filters.length}<FilterList list={filters} />{:else}<p class="help">This source has no filters.</p>{/if}
  {:else}
    <p class="help">Loading the source's filters…</p>
  {/if}
  {#snippet footer()}
    <button class="btn" onclick={resetFilters}>Reset</button>
    <button class="btn primary" onclick={applyFilters} disabled={!filters}>Apply</button>
  {/snippet}
</Sheet>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px 28px 14px 20px;
    border-bottom: 1px solid var(--rule);
  }
  .t {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  h1 {
    margin: 0;
    font-size: 22px;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .label {
    color: var(--faint);
  }
  .find {
    margin-left: auto;
  }
  .find input {
    width: 260px;
  }
  .tabs {
    display: flex;
    gap: 4px;
    padding: 0 20px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .tabs button {
    position: relative;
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
    max-width: 260px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tabs button.on {
    color: var(--ink);
    border-bottom-color: var(--accent);
    font-weight: 500;
  }
  .tabs button:disabled {
    cursor: default;
  }
  .tabs .filter {
    margin-left: auto;
  }
  .tabs .lit {
    color: var(--accent);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
  }
  .grid {
    list-style: none;
    margin: 0;
    padding: 24px 28px 24px;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 22px 18px;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    text-decoration: none;
  }
  .cover {
    display: block;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-cover);
    overflow: hidden;
    background: var(--hover);
    box-shadow: var(--cover-shadow);
  }
  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    transition: transform 0.2s;
  }
  .card:hover .cover img {
    transform: scale(1.03);
  }
  .cover {
    position: relative;
  }
  .in img {
    opacity: 0.45;
  }
  .mark {
    position: absolute;
    left: 6px;
    top: 6px;
    padding: 3px 6px;
    border-radius: 4px;
    background: var(--accent);
    color: var(--accent-ink);
    font-size: 9.5px;
    letter-spacing: 0.04em;
  }
  .title {
    font-size: 14px;
    line-height: 1.3;
    color: var(--ink);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .note {
    margin: 0;
    padding: 16px 28px;
    color: var(--muted);
    font-size: 13px;
  }
  .sentinel {
    height: 1px;
    margin-bottom: 96px;
  }
  @media (max-width: 760px) {
    header {
      flex-wrap: wrap;
      padding: 12px 16px;
    }
    .find {
      margin-left: 0;
      width: 100%;
    }
    .find input {
      width: 100%;
    }
    .tabs {
      padding: 0 8px;
    }
    .grid {
      padding: 16px;
      grid-template-columns: repeat(auto-fill, minmax(104px, 1fr));
      gap: 16px 12px;
    }
  }
</style>
