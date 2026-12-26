<script>
  // Library: every series you keep, on category tabs, as covers or a list. Filters, sort and display live in one
  // panel (Mihon's library sheet). Right-click or long-press a series (or use Select) to act on several at once.
  import PageHead from "../lib/PageHead.svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { api, coverUrl, recall } from "../lib/api.js";
  import { navigate } from "../lib/router.svelte.js";
  import Icon from "../lib/Icon.svelte";
  import { viewer } from "../lib/base.js";
  import Cover from "../lib/Cover.svelte";
  import Sheet from "../lib/Sheet.svelte";
  import CategoryPicker from "../lib/CategoryPicker.svelte";

  /** @typedef {{ id: number, title: string, source: string, chapters: number, unread: number, new: number, last_read_at: number|null, latest_at: number|null, added_at: number|null, downloaded: number, bookmarks: number, started: boolean, status: string, categories: number[], next_chapter: number|null }} Item */
  /** @typedef {{ id: number, name: string, sort: string|null, count: number }} Cat */
  /** @typedef {"downloaded"|"unread"|"started"|"bookmarked"|"completed"} FilterKey */

  const KEY = "tankobon.library";
  const SORTS = /** @type {const} */ ([
    ["title", "Title"],
    ["read", "Last read"],
    ["update", "Latest chapter"],
    ["unread", "Unread count"],
    ["total", "Total chapters"],
    ["added", "Date added"],
    ["random", "Random"],
  ]);
  const FILTERS = /** @type {[FilterKey, string][]} */ ([
    ["downloaded", "Downloaded"],
    ["unread", "Unread"],
    ["started", "Started"],
    ["bookmarked", "Bookmarked"],
    ["completed", "Completed"],
  ]);
  const LAYOUTS = /** @type {const} */ ([
    ["comfortable", "Covers with titles"],
    ["compact", "Covers, titles on top"],
    ["covers", "Covers only"],
    ["list", "List"],
  ]);

  const saved = (() => {
    try {
      return JSON.parse(localStorage.getItem(KEY) ?? "{}");
    } catch {
      return {};
    }
  })();
  // Settings kept in this browser. Older saves had display "grid" and sort "title".
  let prefs = $state({
    layout: LAYOUTS.some(([v]) => v === saved.layout) ? saved.layout : saved.display === "list" ? "list" : "comfortable",
    size: ["s", "m", "l"].includes(saved.size) ? saved.size : "m",
    sort: typeof saved.sort === "string" && saved.sort.includes(":") ? saved.sort : "title:asc",
    seed: Number(saved.seed) || 1,
    /** @type {Partial<Record<FilterKey, 1|-1>>} */
    filters: saved.filters && typeof saved.filters === "object" ? saved.filters : {},
    badges: { unread: true, downloaded: false, local: false, ...saved.badges },
    continueButton: saved.continueButton ?? true,
    shelf: saved.shelf ?? true,
    tabCounts: saved.tabCounts ?? true,
    /** @type {number|null} */
    tab: typeof saved.tab === "number" ? saved.tab : null,
  });
  $effect(() => localStorage.setItem(KEY, JSON.stringify(prefs)));

  /** @type {Item[]|null} */
  let items = $state(recall("library")?.series ?? null);
  /** @type {Cat[]} */
  let cats = $state(recall("categories")?.categories ?? []);
  let error = $state("");
  let q = $state("");
  let searching = $state(false);
  let updating = $state(false);
  let note = $state("");
  let panel = $state(false);
  /** @type {"filter"|"sort"|"display"} */
  let panelTab = $state("filter");
  let picking = $state(false);
  const selected = new SvelteSet();

  async function load() {
    try {
      const [lib, c] = await Promise.all([api.library(), api.categories()]);
      items = lib.series;
      cats = c.categories;
      error = "";
    } catch (e) {
      error = String(/** @type {Error} */ (e).message ?? e);
    }
  }
  load();

  // Continue reading: the series read last, each opening where you are. An account that only reads has no History.
  /** @type {{ series_id: number, series: string, chapter: string, chapter_id: number, resume: number|null, read: boolean, last_page: number, page_count: number|null }[]} */
  let recent = $state(recall("history")?.chapters ?? []);
  if (!viewer.readonly) api.history().then((r) => (recent = r.chapters)).catch(() => {});
  const reading = $derived(recent.filter((r) => r.resume != null).slice(0, 12));
  const shelf = $derived(prefs.shelf && reading.length > 0 && !q && !activeFilters && !selecting);

  async function update() {
    updating = true;
    note = "";
    try {
      const r = await api.scan();
      note = r.new_chapters ? `${r.new_chapters} new chapter${r.new_chapters === 1 ? "" : "s"}` : "No new chapters";
      await load();
    } catch (e) {
      note = `Could not update: ${/** @type {Error} */ (e).message}`;
    } finally {
      updating = false;
    }
  }

  // Tabs: the Default shelf (series in no category) only when it has something, then the categories in order.
  const uncategorised = $derived(items?.filter((i) => i.categories.length === 0).length ?? 0);
  const tabs = $derived(cats.length === 0 ? [] : [...(uncategorised > 0 ? [{ id: 0, name: "Default", sort: null }] : []), ...cats]);
  const tab = $derived(tabs.find((t) => t.id === prefs.tab) ?? tabs[0] ?? null);
  const catOfTab = $derived(tab && tab.id !== 0 ? cats.find((c) => c.id === tab.id) ?? null : null);
  // A category keeps its own sort; the Default shelf (and a library without categories) uses this browser's.
  const sortValue = $derived((viewer.readonly ? null : catOfTab?.sort) ?? prefs.sort);
  const [sortKey, sortDir] = $derived(/** @type {[string, string]} */ (sortValue.split(":")));

  /** @param {string} key @param {string} dir */
  async function setSort(key, dir) {
    if (key === "random") prefs.seed = Math.floor(Math.random() * 2 ** 31) || 1;
    const v = `${key}:${dir}`;
    if (catOfTab && !viewer.readonly) {
      const c = catOfTab;
      c.sort = v;
      try {
        await api.updateCategory(c.id, { sort: v });
      } catch (e) {
        note = `Could not keep the sort: ${/** @type {Error} */ (e).message}`;
      }
    } else prefs.sort = v;
  }
  /** @param {string} key */
  function pickSort(key) {
    if (key === sortKey && key !== "random") setSort(key, sortDir === "asc" ? "desc" : "asc");
    else setSort(key, key === "title" ? "asc" : "desc");
  }

  /** @param {number} id */
  function shuffleRank(id) {
    let x = (id ^ prefs.seed) >>> 0;
    x = Math.imul(x ^ (x >>> 16), 0x45d9f3b) >>> 0;
    return Math.imul(x ^ (x >>> 16), 0x45d9f3b) >>> 0;
  }
  const byTitle = (/** @type {Item} */ a, /** @type {Item} */ b) => a.title.localeCompare(b.title, undefined, { numeric: true, sensitivity: "base" });
  /** Ascending order for each sort. @type {Record<string, (a: Item, b: Item) => number>} */
  const by = {
    title: byTitle,
    read: (a, b) => (a.last_read_at ?? 0) - (b.last_read_at ?? 0),
    update: (a, b) => (a.latest_at ?? 0) - (b.latest_at ?? 0),
    unread: (a, b) => a.unread - b.unread,
    total: (a, b) => a.chapters - b.chapters,
    added: (a, b) => (a.added_at ?? 0) - (b.added_at ?? 0),
    random: (a, b) => shuffleRank(a.id) - shuffleRank(b.id),
  };

  /** @param {Item} i @param {FilterKey} k */
  function has(i, k) {
    switch (k) {
      case "downloaded":
        return i.source === "0" || i.downloaded > 0;
      case "unread":
        return i.unread > 0;
      case "started":
        return i.started;
      case "bookmarked":
        return i.bookmarks > 0;
      case "completed":
        return i.status.toLowerCase() === "completed";
    }
  }
  const activeFilters = $derived(FILTERS.filter(([k]) => prefs.filters[k]).length);

  /** @param {Item[]} list */
  function filtered(list) {
    const needle = q.trim().toLowerCase();
    return list.filter((i) => {
      if (needle && !i.title.toLowerCase().includes(needle)) return false;
      for (const [k] of FILTERS) {
        const f = prefs.filters[k];
        if (f === 1 && !has(i, k)) return false;
        if (f === -1 && has(i, k)) return false;
      }
      return true;
    });
  }
  /** @param {{ id: number }} t */
  const inTab = (t) => (items ?? []).filter((i) => (t.id === 0 ? i.categories.length === 0 : i.categories.includes(t.id)));

  const shown = $derived.by(() => {
    if (!items) return [];
    const list = filtered(tab ? inTab(tab) : items);
    const cmp = by[sortKey] ?? by.title;
    const sign = sortDir === "desc" ? -1 : 1;
    return list.sort((a, b) => {
      // Series with nothing unread stay last when sorting by unread count, either way (as Mihon does).
      if (sortKey === "unread" && (a.unread === 0) !== (b.unread === 0)) return a.unread === 0 ? 1 : -1;
      return sign * cmp(a, b) || byTitle(a, b);
    });
  });
  const unread = $derived(items?.reduce((n, i) => n + i.unread, 0) ?? 0);

  /** @param {FilterKey} k */
  function cycle(k) {
    const v = prefs.filters[k];
    // off → only these → all but these → off
    if (!v) prefs.filters[k] = 1;
    else if (v === 1) prefs.filters[k] = -1;
    else delete prefs.filters[k];
  }

  // Selection --------------------------------------------------------------------------------------------------
  const selecting = $derived(selected.size > 0);
  /** @param {number} id */
  function toggle(id) {
    if (selected.has(id)) selected.delete(id);
    else selected.add(id);
  }
  /** @param {MouseEvent} e @param {Item} i */
  function open(e, i) {
    if (viewer.readonly) return;
    if (selecting || e.shiftKey) {
      e.preventDefault();
      toggle(i.id);
    }
  }
  /** @param {MouseEvent} e @param {Item} i */
  function context(e, i) {
    if (viewer.readonly) return;
    e.preventDefault();
    toggle(i.id);
  }
  const selectedItems = $derived((items ?? []).filter((i) => selected.has(i.id)));
  /** @param {boolean} read */
  async function markRead(read) {
    try {
      await api.markSeriesRead([...selected], read);
      selected.clear();
      await load();
    } catch (e) {
      note = `Could not mark: ${/** @type {Error} */ (e).message}`;
    }
  }

  /** @param {KeyboardEvent} e */
  function key(e) {
    if (e.key === "Escape" && selecting && !panel && !picking) selected.clear();
  }

  /** @param {Item} i */
  const begun = (i) => i.unread > 0 && i.unread < i.chapters;
  /** One short line: how much there is, or how much is left once you have begun. @param {Item} i */
  const meta = (i) => (i.chapters === 0 ? "No chapters" : i.unread === 0 ? "Read" : begun(i) ? `${i.unread} left` : `${i.chapters} ch.`);
  /** How much of it is read, 0 to 100. @param {Item} i */
  const done = (i) => (i.chapters ? (100 * (i.chapters - i.unread)) / i.chapters : 0);
</script>

<svelte:window onkeydown={key} />

<PageHead title="Library" sub={items ? `${items.length} series · ${unread} unread` : ""}>
  <label class={["field", "search", { open: searching || q }]}>
    <Icon name="search" size={15} />
    <span class="sr-only">Search the library</span>
    <input type="search" placeholder="Search the library" bind:value={q} />
  </label>
    <button class="btn icon phone" onclick={() => (searching = !searching)} aria-label="Search" aria-pressed={searching}><Icon name="search" /></button>
    <button class={["btn", "icon", { lit: activeFilters > 0 }]} onclick={() => (panel = true)} aria-label="Filter, sort and display" title="Filter, sort and display">
      <Icon name="filter" />
      {#if activeFilters}<span class="dot" aria-hidden="true"></span>{/if}
    </button>
    {#if !viewer.readonly}
    <button class="btn primary update" onclick={update} disabled={updating} aria-label="Update library">
      <Icon name="refresh" size={16} /><span class="txt">{updating ? "Updating…" : "Update library"}</span>
    </button>
    {/if}
  {#snippet tabs()}
    {@render categories()}
  {/snippet}
</PageHead>

{#snippet categories()}
{#if tabs.length}
  <nav class="tabs" aria-label="Categories">
    {#each tabs as t (t.id)}
      <button class={{ on: tab?.id === t.id }} aria-current={tab?.id === t.id ? "true" : undefined} onclick={() => (prefs.tab = t.id)}>
        {t.name}{#if prefs.tabCounts && items}<span class="n">{filtered(inTab(t)).length}</span>{/if}
      </button>
    {/each}
  </nav>
{/if}
{/snippet}
{#if note}<p class="note" role="status">{note}</p>{/if}

{#if error}
  <div class="empty"><h2>The library did not load</h2><p>{error}</p><button class="btn" onclick={load}>Try again</button></div>
{:else if items === null}
  <ul class={["grid", "comfortable", `size-${prefs.size}`]} aria-busy="true" aria-label="Loading the library">
    {#each { length: 18 }, n (n)}<li><span class="cover skel"></span></li>{/each}
  </ul>
{:else if items.length === 0}
  <div class="empty">
    <h2>Your library is empty</h2>
    {#if !viewer.readonly}<p>Put series folders (one folder per series, a CBZ per chapter) in the library folder, then choose Update library.</p>{/if}
  </div>
{:else if shown.length === 0}
  <div class="empty">
    {#if q}<p>Nothing here matches “{q}”.</p>{:else if activeFilters}<p>Nothing here passes the filters.</p><button class="btn" onclick={() => (prefs.filters = {})}>Clear filters</button>{:else}<p>No series in this category yet.{#if !viewer.readonly}{" "}Long-press or right-click series to put them here.{/if}</p>{/if}
  </div>
{:else if prefs.layout === "list"}
  {@render continueShelf()}
  <ul class="list">
    {#each shown as i (i.id)}
      <li>
        <a href="/series/{i.id}" class={{ sel: selected.has(i.id) }} onclick={(e) => open(e, i)} oncontextmenu={(e) => context(e, i)} aria-current={selected.has(i.id) ? "true" : undefined}>
          <span class="tiny"><Cover src={coverUrl(i.id, 48)} title={i.title} small /></span>
          <span class="title">{i.title}</span>
          <span class="label">{meta(i)}</span>
          {@render badges(i)}
        </a>
      </li>
    {/each}
  </ul>
{:else}
  {@render continueShelf()}
  <ul class={["grid", prefs.layout, `size-${prefs.size}`]}>
    {#each shown as i (i.id)}
      <li>
        <a href="/series/{i.id}" class={["card", { sel: selected.has(i.id) }]} onclick={(e) => open(e, i)} oncontextmenu={(e) => context(e, i)} aria-current={selected.has(i.id) ? "true" : undefined} title={prefs.layout === "covers" ? i.title : undefined}>
          <span class="cover">
            <Cover src={coverUrl(i.id)} title={i.title} />
            <span class="badges">{@render badges(i)}</span>
            {#if prefs.layout === "compact"}<span class={["over", { roomy: prefs.continueButton && i.next_chapter != null }]}><span>{i.title}</span></span>{/if}
            {#if begun(i)}<span class="far" aria-hidden="true"><span style:width="{done(i)}%"></span></span>{/if}
            {#if selected.has(i.id)}<span class="tick" aria-hidden="true"><Icon name="check" size={16} /></span>{/if}
          </span>
          {#if prefs.layout === "comfortable"}
            <span class="title">{i.title}</span>
            <span class="label meta">{meta(i)}</span>
          {:else if prefs.layout === "covers"}
            <span class="sr-only">{i.title}</span>
          {/if}
        </a>
        {#if prefs.continueButton && i.next_chapter != null && selected.size === 0}
          <!-- Over the cover's corner, but outside the link: a link cannot hold another. -->
          <span class="resume-wrap"><a class="resume" href="/read/{i.next_chapter}" aria-label="Continue reading {i.title}" title="Continue reading"><Icon name="play" size={16} /></a></span>
        {/if}
      </li>
    {/each}
  </ul>
{/if}

{#snippet continueShelf()}
  {#if shelf}
    <section class="shelf" aria-label="Continue reading">
      <h2 class="label">Continue reading</h2>
      <ul>
        {#each reading as r (r.series_id)}
          <li>
            <a href="/read/{r.resume}" title={r.read ? "Opens the next chapter" : r.chapter}>
              <span class="tiny"><Cover src={coverUrl(r.series_id, 48)} title={r.series} small lazy={false} /></span>
              <span class="what">
                <span class="s">{r.series}</span>
                <span class="c">{r.read ? "Next chapter" : r.chapter}</span>
                {#if !r.read && r.page_count}<span class="meter" aria-hidden="true"><span style:width="{(100 * (r.last_page + 1)) / r.page_count}%"></span></span>{/if}
              </span>
            </a>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
{/snippet}

{#snippet badges(/** @type {Item} */ i)}
  {#if prefs.badges.unread && i.unread > 0}<span class={["badge", { new: i.new > 0 }]} aria-label="{i.unread} unread">{i.unread}</span>{/if}
  {#if prefs.badges.downloaded && i.downloaded > 0}<span class="badge dl" aria-label="{i.downloaded} downloaded">{i.downloaded}</span>{/if}
  {#if prefs.badges.local && i.source === "0"}<span class="badge local">LOCAL</span>{/if}
{/snippet}

{#if selecting}
  <div class="selbar" role="toolbar" aria-label="Selected series">
    <span class="label">{selected.size} selected</span>
    <button class="btn" onclick={() => shown.forEach((i) => selected.add(i.id))}>Select all</button>
    <button class="btn" onclick={() => (picking = true)}><Icon name="tag" size={16} />Categories</button>
    <button class="btn" onclick={() => markRead(true)}><Icon name="check" size={16} />Mark read</button>
    <button class="btn" onclick={() => markRead(false)}>Mark unread</button>
    <button class="btn icon" onclick={() => selected.clear()} aria-label="Clear the selection"><Icon name="close" /></button>
  </div>
{/if}

<CategoryPicker
  bind:open={picking}
  series={selectedItems}
  onsaved={() => {
    selected.clear();
    load();
  }}
/>

<Sheet bind:open={panel} title="Library">
  <div class="ptabs" role="tablist">
    {#each [["filter", "Filter"], ["sort", "Sort"], ["display", "Display"]] as [v, label] (v)}
      <button role="tab" aria-selected={panelTab === v} class={{ on: panelTab === v }} onclick={() => (panelTab = /** @type {any} */ (v))}>{label}</button>
    {/each}
  </div>
  {#if panelTab === "filter"}
    <ul class="opts">
      {#each FILTERS as [k, label] (k)}
        <li>
          <button class="tri" onclick={() => cycle(k)} aria-label="{label}: {prefs.filters[k] === 1 ? 'only these' : prefs.filters[k] === -1 ? 'leave these out' : 'off'}">
            <span class={["box", { yes: prefs.filters[k] === 1, no: prefs.filters[k] === -1 }]} aria-hidden="true">{#if prefs.filters[k] === 1}<Icon name="check" size={14} />{:else if prefs.filters[k] === -1}<Icon name="close" size={14} />{/if}</span>
            {label}
            <span class="label hint">{prefs.filters[k] === 1 ? "only" : prefs.filters[k] === -1 ? "excluded" : ""}</span>
          </button>
        </li>
      {/each}
    </ul>
    <p class="help">Tap once to show only those series, twice to leave them out.</p>
    {#if activeFilters}<div class="pad"><button class="btn" onclick={() => (prefs.filters = {})}>Clear filters</button></div>{/if}
  {:else if panelTab === "sort"}
    {#if catOfTab}<p class="help">Sorting the “{catOfTab.name}” tab. Each category keeps its own sort.</p>{/if}
    <ul class="opts">
      {#each SORTS as [k, label] (k)}
        <li>
          <button class={["sortopt", { on: sortKey === k }]} onclick={() => pickSort(k)}>
            <span class="arrow" aria-hidden="true">{#if sortKey === k}{#if k === "random"}<Icon name="shuffle" size={15} />{:else}<Icon name={sortDir === "asc" ? "up" : "down"} size={15} />{/if}{/if}</span>
            {label}
            {#if sortKey === k && k !== "random"}<span class="label hint">{sortDir === "asc" ? "ascending" : "descending"}</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
  {:else}
    <fieldset>
      <legend class="label">Layout</legend>
      {#each LAYOUTS as [v, label] (v)}
        <label class="radio"><input type="radio" name="layout" value={v} bind:group={prefs.layout} />{label}</label>
      {/each}
    </fieldset>
    {#if prefs.layout !== "list"}
      <fieldset>
        <legend class="label">Cover size</legend>
        <div class="seg">
          {#each [["s", "Small"], ["m", "Medium"], ["l", "Large"]] as [v, label] (v)}
            <label class={{ on: prefs.size === v }}><input type="radio" name="size" value={v} bind:group={prefs.size} />{label}</label>
          {/each}
        </div>
      </fieldset>
    {/if}
    <fieldset>
      <legend class="label">Badges</legend>
      <label class="radio"><input type="checkbox" bind:checked={prefs.badges.unread} />Unread chapters</label>
      <label class="radio"><input type="checkbox" bind:checked={prefs.badges.downloaded} />Downloaded chapters</label>
      <label class="radio"><input type="checkbox" bind:checked={prefs.badges.local} />Local series</label>
    </fieldset>
    {#if prefs.layout !== "list"}
      <fieldset>
        <legend class="label">Covers</legend>
        <label class="radio"><input type="checkbox" bind:checked={prefs.continueButton} />Continue-reading button</label>
      </fieldset>
    {/if}
    {#if !viewer.readonly}
      <fieldset>
        <legend class="label">Continue reading</legend>
        <label class="radio"><input type="checkbox" bind:checked={prefs.shelf} />Show what you read last above the series</label>
      </fieldset>
    {/if}
    <fieldset>
      <legend class="label">Tabs</legend>
      <label class="radio"><input type="checkbox" bind:checked={prefs.tabCounts} />Show how many series each tab has</label>
      {#if !viewer.readonly}<p class="help inline"><a href="/more/categories" onclick={() => (panel = false)}>Edit categories</a></p>{/if}
    </fieldset>
  {/if}
</Sheet>

<style>
  .search {
    width: 240px;
  }
  .phone {
    display: none;
  }
  .lit {
    position: relative;
    color: var(--accent);
    border-color: var(--accent);
  }
  .dot {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
  }
  .tabs {
    display: flex;
    gap: 4px;
    overflow-x: auto;
    padding: 0 20px;
    border-bottom: 1px solid var(--rule-soft);
    scrollbar-width: none;
  }
  .tabs button {
    flex-shrink: 0;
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
  .tabs button:hover {
    color: var(--ink);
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
  .note {
    margin: 0;
    padding: 8px 28px;
    border-bottom: 1px solid var(--rule-soft);
    font-size: 13px;
    color: var(--muted);
  }
  .grid {
    list-style: none;
    margin: 0;
    padding: 24px 28px 96px;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--cw), 1fr));
    gap: 22px 18px;
    --cw: 150px;
  }
  .grid.size-s {
    --cw: 116px;
  }
  .grid.size-l {
    --cw: 200px;
  }
  .grid.compact,
  .grid.covers {
    gap: 12px;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    text-decoration: none;
    border-radius: var(--radius-cover);
  }
  .cover {
    position: relative;
    display: block;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-cover);
    overflow: hidden;
    background: var(--hover);
    box-shadow: var(--cover-shadow);
  }
  .card:hover .cover :global(img) {
    transform: scale(1.03);
  }
  .card:hover .title {
    text-decoration: underline;
    text-decoration-color: var(--faint);
    text-underline-offset: 3px;
  }
  .cover.skel {
    box-shadow: none;
  }
  /* How far you are, along the cover's foot; only on series you have begun. */
  .far {
    position: absolute;
    inset: auto 0 0 0;
    height: 4px;
    background: rgb(0 0 0 / 0.55);
  }
  .far > span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .tiny {
    display: block;
    flex-shrink: 0;
    width: 40px;
    aspect-ratio: 2 / 3;
    border-radius: 2px;
    overflow: hidden;
    background: var(--hover);
  }
  .shelf {
    padding: 20px 0 0;
  }
  .shelf h2 {
    margin: 0;
    padding: 0 28px 10px;
  }
  .shelf ul {
    list-style: none;
    display: flex;
    gap: 12px;
    margin: 0;
    padding: 0 28px 4px;
    overflow-x: auto;
    scroll-padding: 0 28px;
    scroll-snap-type: x proximity;
    scrollbar-width: none;
  }
  .shelf li {
    flex: 0 0 264px;
    min-width: 0;
    scroll-snap-align: start;
  }
  .shelf a {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 100%;
    padding: 8px;
    border: 1px solid var(--rule-soft);
    border-radius: 6px;
    text-decoration: none;
    transition: background 0.12s, border-color 0.12s;
  }
  .shelf a:hover {
    background: var(--hover);
    border-color: var(--faint);
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .s,
  .c {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .s {
    font-size: 14px;
    font-weight: 500;
    color: var(--ink);
  }
  .c {
    font-size: 12px;
    color: var(--muted);
  }
  .what .meter {
    margin-top: 4px;
  }
  .card.sel .cover {
    outline: 3px solid var(--accent);
    outline-offset: 2px;
  }
  .card.sel .cover :global(img) {
    opacity: 0.7;
  }
  .tick {
    position: absolute;
    top: 8px;
    right: 8px;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    background: var(--accent);
    color: var(--accent-ink);
  }
  /* The continue button sits in the cover's corner; the wrapper is the cover's box (2:3) and lets clicks through. */
  .grid li {
    position: relative;
  }
  .resume-wrap {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    aspect-ratio: 2 / 3;
    pointer-events: none;
  }
  .resume {
    position: absolute;
    right: 8px;
    bottom: 8px;
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: rgb(12 14 18 / 0.72);
    color: #fff;
    backdrop-filter: blur(6px);
    pointer-events: auto;
    transition: transform 0.12s, opacity 0.12s;
  }
  .resume :global(path) {
    fill: currentColor;
  }
  .resume:hover {
    background: var(--accent);
    color: var(--accent-ink);
    transform: scale(1.08);
  }
  /* With a mouse it appears over the cover you point at, so the art stays clear; touch always has it. */
  @media (hover: hover) {
    .resume {
      opacity: 0;
    }
    .grid li:hover .resume,
    .resume:focus-visible {
      opacity: 1;
    }
  }
  .size-s .resume {
    width: 28px;
    height: 28px;
    right: 6px;
    bottom: 6px;
  }
  .badges {
    position: absolute;
    top: 8px;
    left: 8px;
    display: flex;
    gap: 4px;
  }
  .badge {
    font: 500 11px/1 var(--mono);
    padding: 4px 6px;
    border-radius: 3px;
    background: rgb(12 14 18 / 0.78);
    color: #fff;
  }
  .badge.new {
    background: var(--accent);
    color: var(--accent-ink);
  }
  .badge.dl {
    color: #86d1a0;
  }
  .badge.local {
    font-size: 10px;
    letter-spacing: 0.06em;
  }
  .over {
    position: absolute;
    inset: auto 0 0 0;
    padding: 28px 8px 8px;
    background: linear-gradient(transparent, rgb(0 0 0 / 0.78));
    color: #fff;
    font-size: 13px;
    line-height: 1.25;
  }
  .over > span {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  /* Room for the continue button in the corner. */
  .over.roomy {
    padding-right: 46px;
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
  .meta {
    margin-top: -4px;
    color: var(--faint);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 8px 0 96px;
  }
  .list a {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px 28px;
    text-decoration: none;
    border-bottom: 1px solid var(--rule-soft);
  }
  .list a:hover {
    background: var(--hover);
  }
  .list a.sel {
    background: var(--hover);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .list .title {
    flex: 1;
    -webkit-line-clamp: 1;
    line-clamp: 1;
  }
  .selbar {
    position: fixed;
    left: 50%;
    bottom: 24px;
    transform: translateX(calc(-50% + 104px));
    z-index: 20;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    padding: 8px 8px 8px 16px;
    border: 1px solid var(--rule);
    border-radius: 8px;
    background: var(--panel);
    box-shadow: 0 8px 28px rgb(0 0 0 / 0.18);
  }
  .selbar .label {
    margin-right: 4px;
    color: var(--ink);
  }
  @media (max-width: 760px) {
    .btn.phone,
    .btn.icon,
    .btn.update {
      border-color: transparent;
      background: none;
    }
    .btn.update {
      color: var(--accent);
    }
    .shelf {
      padding-top: 14px;
    }
    .shelf h2 {
      padding: 0 16px 8px;
    }
    .shelf ul {
      gap: 8px;
      padding: 0 12px 2px;
      scroll-padding: 0 12px;
    }
    .shelf li {
      flex-basis: 232px;
    }
    .over.roomy {
      padding-right: 40px;
    }
    .resume {
      width: 30px;
      height: 30px;
      right: 6px;
      bottom: 8px;
    }
    .phone {
      display: inline-flex;
    }
    .update {
      width: 40px;
      padding: 8px;
    }
    .update .txt {
      display: none;
    }
    .search {
      display: none;
      order: 10;
      width: 100%;
    }
    .search.open {
      display: flex;
    }
    .tabs {
      padding: 0 8px;
    }
    .note {
      padding: 8px 16px;
    }
    .grid {
      padding: 14px 12px 120px;
      gap: 14px 10px;
      --cw: 104px;
    }
    .grid.size-s {
      --cw: 84px;
    }
    .grid.size-l {
      --cw: 150px;
    }
    .list a {
      padding: 8px 16px;
    }
    .selbar {
      left: 8px;
      right: 8px;
      bottom: calc(72px + env(safe-area-inset-bottom));
      transform: none;
    }
  }
</style>
