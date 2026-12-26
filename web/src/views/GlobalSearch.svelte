<script>
  // Search every source at once (Mihon's global search). One row per source, its first page of results as a
  // strip of covers; series already in the library are marked and open their library page.
  // With `?migrate=<series id>` it is Mihon's migration: picking a result moves that series there (or copies it).
  import { onMount, untrack } from "svelte";
  import { api, thumbUrl } from "../lib/api.js";
  import { route, navigate } from "../lib/router.svelte.js";
  import { langName, shownLangs, isShown } from "../lib/langs.js";
  import { remember } from "../lib/remote.js";
  import { search, run, stop } from "../lib/globalsearch.svelte.js";
  import Icon from "../lib/Icon.svelte";
  import Sheet from "../lib/Sheet.svelte";

  /** @typedef {{ id: string, pkg: string, name: string, lang: string, pinned: boolean, nsfw: boolean, icon_url: string|null }} Source */
  /** @typedef {{ url: string, title: string, thumbnail_url: string|null }} Manga */

  const query = route.current.query.get("q")?.trim() ?? "";
  const migrateId = Number(route.current.query.get("migrate")) || null;
  /** The series being moved. @type {{ id: number, title: string, source: string, url: string }|null} */
  let from = $state(null);
  let fromDownloads = $state(0);
  /** The result picked as its new home. @type {{ source: Source, manga: Manga }|null} */
  let target = $state(null);
  let sheet = $state(false);
  let opts = $state({ chapters: true, categories: true, remove_downloads: false });
  let moving = $state("");
  let moveError = $state("");
  let typed = $state(query);
  /** @type {Source[]|null} */
  let sources = $state(null);
  let bridge = $state(true);
  let error = $state("");
  let pinnedOnly = $state(localStorage.getItem("tankobon.search.pinned") !== "0");
  let withResults = $state(localStorage.getItem("tankobon.search.results") === "1");
  $effect(() => localStorage.setItem("tankobon.search.pinned", pinnedOnly ? "1" : "0"));
  $effect(() => localStorage.setItem("tankobon.search.results", withResults ? "1" : "0"));

  const adult = localStorage.getItem("tankobon.adult") !== "0";
  const shown = shownLangs();
  const visible = $derived((sources ?? []).filter((s) => isShown(shown, s.lang) && (adult || !s.nsfw)));
  const anyPinned = $derived(visible.some((s) => s.pinned));
  const asked = $derived(pinnedOnly && anyPinned ? visible.filter((s) => s.pinned) : visible);

  onMount(async () => {
    try {
      if (migrateId) {
        const d = await api.series(migrateId);
        from = d.series;
        fromDownloads = d.chapters.filter((/** @type {{ downloaded: boolean }} */ c) => c.downloaded).length;
      }
      const r = await api.sources();
      bridge = r.bridge;
      sources = r.sources;
    } catch (e) {
      error = String(/** @type {Error} */ (e).message);
    }
  });

  // Ask whenever the words or the set of sources change (the pinned toggle). Answers already in stay.
  $effect(() => {
    const ids = asked.map((s) => s.id);
    if (sources && query) untrack(() => run(query, ids));
  });
  onMount(() => () => stop());

  /** Sources with results first, then pinned, then by name (Mihon's order). */
  const rows = $derived(
    asked
      .map((s) => ({ s, r: search.query === query ? search.results[s.id] : undefined }))
      .filter(({ r }) => !withResults || (r?.status === "done" && r.mangas.length > 0))
      .sort((a, b) => {
        const ra = a.r?.mangas.length ? 0 : 1;
        const rb = b.r?.mangas.length ? 0 : 1;
        return ra - rb || Number(b.s.pinned) - Number(a.s.pinned) || a.s.name.localeCompare(b.s.name);
      }),
  );
  const answered = $derived(asked.filter((s) => ["done", "failed"].includes(search.results[s.id]?.status ?? "")).length);
  const found = $derived(asked.reduce((n, s) => n + (search.results[s.id]?.mangas.length ?? 0), 0));

  /** @param {SubmitEvent} e */
  function submit(e) {
    e.preventDefault();
    const q = typed.trim();
    if (q && q !== query) navigate(`/browse/search?${migrateId ? `migrate=${migrateId}&` : ""}q=${encodeURIComponent(q)}`, { replace: true });
  }

  const local = $derived(from?.source === "0");
  /** @param {Source} s @param {Manga} m */
  const isFrom = (s, m) => !!from && from.source === s.id && from.url === m.url;

  /** @param {Source} source @param {Manga} manga */
  function pick(source, manga) {
    target = { source, manga };
    moveError = "";
    sheet = true;
  }

  /** @param {boolean} copy */
  async function move(copy) {
    if (!from || !target) return;
    moving = copy ? "Copying…" : "Moving…";
    moveError = "";
    try {
      const r = await api.migrate(from.id, target.source.id, target.manga, { ...opts, copy, remove_downloads: opts.remove_downloads && !copy });
      sheet = false;
      navigate(`/series/${r.series_id}`);
    } catch (e) {
      moveError = String(/** @type {Error} */ (e).message);
    } finally {
      moving = "";
    }
  }

  /** @param {string} id */
  function retry(id) {
    delete search.results[id];
    run(query, asked.map((s) => s.id));
  }

  /** @param {string} id @param {{ url: string }} m */
  function open(id, m) {
    remember(id, m);
    navigate(`/browse/source/${id}/series?url=${encodeURIComponent(m.url)}`);
  }
</script>

{#snippet card(/** @type {Source} */ src, /** @type {Manga} */ m, /** @type {number|undefined} */ lib)}
  {@render cardBody(src.id, m, lib, src)}
{/snippet}

{#snippet cardBody(/** @type {string} */ id, /** @type {Manga} */ m, /** @type {number|undefined} */ lib, /** @type {Source} */ src)}
  {#if migrateId && isFrom(src, m)}
    <span class="card in">
      <span class="cover">
        {#if m.thumbnail_url}<img src={thumbUrl(id, m.thumbnail_url)} alt="" loading="lazy" />{/if}
        <span class="mark label">This one</span>
      </span>
      <span class="title">{m.title}</span>
    </span>
  {:else if migrateId}
    <button class="card pick" onclick={() => pick(src, m)} aria-label="Move here: {m.title} on {src.name}">
      <span class="cover">
        {#if m.thumbnail_url}<img src={thumbUrl(id, m.thumbnail_url)} alt="" loading="lazy" />{/if}
        {#if lib}<span class="mark label">In library</span>{/if}
      </span>
      <span class="title">{m.title}</span>
    </button>
  {:else if lib}
    <a href="/series/{lib}" class="card in">
      <span class="cover">
        {#if m.thumbnail_url}<img src={thumbUrl(id, m.thumbnail_url)} alt="" loading="lazy" />{/if}
        <span class="mark label">In library</span>
      </span>
      <span class="title">{m.title}</span>
    </a>
  {:else}
    <a href="/browse/source/{id}/series?url={encodeURIComponent(m.url)}" class="card" onclick={(e) => { e.preventDefault(); open(id, m); }}>
      <span class="cover">{#if m.thumbnail_url}<img src={thumbUrl(id, m.thumbnail_url)} alt="" loading="lazy" />{/if}</span>
      <span class="title">{m.title}</span>
    </a>
  {/if}
{/snippet}

<header>
  <a class="btn icon" href={migrateId ? `/series/${migrateId}` : "/browse"} aria-label={migrateId ? "Back to the series" : "Back to Browse"}><Icon name="back" /></a>
  <form class="find" onsubmit={submit} role="search">
    <!-- svelte-ignore a11y_autofocus -->
    <input class="field" type="search" placeholder="Search all sources" bind:value={typed} aria-label="Search all sources" autofocus={!query} />
  </form>
</header>
{#if migrateId}
  <div class="moving">
    <Icon name="migrate" size={18} />
    <p>{#if from}Moving <strong>{from.title}</strong>. Pick where it goes.{:else}Loading the series…{/if}</p>
  </div>
{/if}
<div class="bar">
  <button class={["chip", { on: pinnedOnly && anyPinned }]} aria-pressed={pinnedOnly && anyPinned} disabled={!anyPinned} title={anyPinned ? "" : "Pin sources in Browse to search only those"} onclick={() => (pinnedOnly = !pinnedOnly)}>
    <Icon name="bookmarked" size={14} />Pinned only
  </button>
  <button class={["chip", { on: withResults }]} aria-pressed={withResults} onclick={() => (withResults = !withResults)}>With results only</button>
  {#if query && asked.length}
    <span class="label status">
      {#if search.running}{answered} of {asked.length} sources answered{:else}{found} found in {asked.filter((s) => search.results[s.id]?.mangas.length).length} of {asked.length} sources{/if}
    </span>
    {#if search.running}<button class="btn small" onclick={stop}>Stop</button>{/if}
  {/if}
</div>

{#if error}
  <p class="note err">{error}</p>
{:else if !sources}
  <p class="note">Loading…</p>
{:else if !bridge}
  <div class="empty"><h2>Online sources are off</h2><p>This server runs without the extension helper, so there is nothing to search.</p></div>
{:else if !visible.length}
  <div class="empty"><h2>No sources to search</h2><p><a href="/browse?tab=extensions">Install an extension</a>, or show more languages in Browse.</p></div>
{:else if !query}
  <div class="empty"><h2>Search every source</h2><p>Type a title above. {asked.length === 1 ? "1 source" : `${asked.length} sources`} will be asked{pinnedOnly && anyPinned ? " (the pinned ones)" : ""}.</p></div>
{:else}
  {#each rows as { s, r } (s.id)}
    <section>
      <h2>
        <a href="/browse/source/{s.id}?q={encodeURIComponent(query)}" class="src">
          {#if s.icon_url}<img class="ico" src="/api/extensions/{encodeURIComponent(s.pkg)}/icon" alt="" loading="lazy" />{/if}
          <span class="name">{s.name}</span>
          <span class="label">{langName(s.lang)}</span>
          <Icon name="next" size={16} />
        </a>
        {#if r?.status === "asking"}<span class="label busy">Asking…</span>{:else if r?.status === "waiting"}<span class="label">Waiting</span>{/if}
      </h2>
      {#if r?.status === "failed"}
        <p class="note err">{r.error} <button class="link" onclick={() => retry(s.id)}>Try again</button></p>
      {:else if r?.status === "done" && !r.mangas.length}
        <p class="note">Nothing found.</p>
      {:else if r?.status === "done"}
        <ul class="strip">
          {#each r.mangas as m (m.url)}<li>{@render card(s, m, r.library[m.url])}</li>{/each}
        </ul>
      {:else}
        <ul class="strip" aria-hidden="true">{#each [0, 1, 2, 3] as i (i)}<li><span class="card"><span class="cover ghost"></span></span></li>{/each}</ul>
      {/if}
    </section>
  {:else}
    <div class="empty"><h2>Nothing found yet</h2><p>{search.running ? "Still asking sources…" : "No source has this title. Try fewer or other words."}</p></div>
  {/each}
{/if}

<Sheet bind:open={sheet} title={local ? "Add from another source" : "Move to another source"}>
  {#if target && from}
    <p class="help">
      <strong>{target.manga.title}</strong> on {target.source.name} ({langName(target.source.lang)}).
      {local ? "The series stays in your library folder; the new one is added beside it." : ""}
    </p>
    <fieldset>
      <legend class="label">Bring along</legend>
      <label class="radio"><input type="checkbox" bind:checked={opts.chapters} />What you read, bookmarks and where you were</label>
      <label class="radio"><input type="checkbox" bind:checked={opts.categories} />Categories</label>
      {#if fromDownloads && !local}
        <label class="radio"><input type="checkbox" bind:checked={opts.remove_downloads} />Delete the {fromDownloads === 1 ? "downloaded chapter" : `${fromDownloads} downloaded chapters`} of the old one (when moving)</label>
      {/if}
    </fieldset>
    {#if moveError}<p class="help err">{moveError}</p>{/if}
  {/if}
  {#snippet footer()}
    {#if moving}
      <span class="label busy">{moving} asking the new source</span>
    {:else}
      <button class="btn" onclick={() => move(true)} title="Keep both in the library">{local ? "Add" : "Copy"}</button>
      {#if !local}<button class="btn primary" onclick={() => move(false)} title="The old one leaves the library">Move</button>{/if}
    {/if}
  {/snippet}
</Sheet>

<style>
  .moving {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 28px;
    border-bottom: 1px solid var(--rule-soft);
    background: var(--hover);
    color: var(--text);
    font-size: 14px;
  }
  .moving p {
    margin: 0;
  }
  .moving :global(svg) {
    flex-shrink: 0;
    color: var(--accent);
  }
  .moving strong {
    color: var(--ink);
    font-weight: 600;
  }
  .pick {
    border: 0;
    padding: 0;
    background: none;
    text-align: left;
    font: inherit;
    cursor: pointer;
  }
  .pick:hover .cover {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .help.err {
    color: var(--warn);
  }
  header {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px 28px 14px 20px;
    border-bottom: 1px solid var(--rule);
  }
  .find {
    flex: 1;
    max-width: 560px;
  }
  .find input {
    width: 100%;
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 10px 28px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 11px;
    border: 1px solid var(--rule);
    border-radius: 999px;
    background: none;
    color: var(--muted);
    font-size: 13px;
    cursor: pointer;
  }
  .chip.on {
    border-color: var(--accent);
    color: var(--accent);
  }
  .chip:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .status {
    margin-left: auto;
    color: var(--faint);
  }
  .btn.small {
    padding: 4px 10px;
    font-size: 13px;
  }
  section {
    border-bottom: 1px solid var(--rule-soft);
    padding: 4px 0 14px;
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0;
    padding: 12px 28px 8px;
    font-size: 15px;
    font-weight: 500;
  }
  .src {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    color: var(--ink);
    text-decoration: none;
  }
  .src:hover .name {
    text-decoration: underline;
  }
  .ico {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    object-fit: cover;
  }
  .name {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .label {
    color: var(--faint);
  }
  .busy {
    color: var(--accent);
  }
  .strip {
    list-style: none;
    margin: 0;
    padding: 4px 28px 6px;
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 128px;
    gap: 14px;
    overflow-x: auto;
    scrollbar-width: thin;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    text-decoration: none;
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
  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .ghost {
    box-shadow: none;
    animation: pulse 1.4s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.5;
    }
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
    font-size: 13px;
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
    padding: 4px 28px 6px;
    font-size: 13px;
    color: var(--muted);
  }
  .note.err {
    color: var(--warn);
  }
  .link {
    border: 0;
    background: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  @media (max-width: 760px) {
    header {
      padding: 12px 16px;
    }
    .bar {
      padding: 10px 16px;
    }
    .status {
      margin-left: 0;
      width: 100%;
    }
    h2 {
      padding: 12px 16px 8px;
    }
    .strip {
      padding: 4px 16px 6px;
      grid-auto-columns: 104px;
      gap: 12px;
    }
    .note {
      padding: 4px 16px 6px;
    }
  }
</style>
