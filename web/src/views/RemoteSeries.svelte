<script>
  // A series as a source has it (Mihon's series page for a series not in the library): details, genres and the
  // chapter list, asked of the source each time it opens. What the browse grid knew shows while that loads.
  import { api, thumbUrl, plain } from "../lib/api.js";
  import { route, navigate } from "../lib/router.svelte.js";
  import { recall } from "../lib/remote.js";
  import { langName } from "../lib/langs.js";
  import Icon from "../lib/Icon.svelte";

  /** @type {{ id: string }} */
  let { id } = $props();

  const url = route.current.query.get("url") ?? "";
  // The page is re-created per series ({#key} in App), so reading `id` once is right.
  const first = () => recall(id, url) ?? { url, title: "" };
  /** @type {any} */
  let manga = $state(first());
  /** @type {any[]|null} */
  let chapters = $state(null);
  /** @type {any} */
  let source = $state(null);
  let error = $state("");
  let expanded = $state(false);
  let newestFirst = $state(true);
  /** The series' id in the library, when it is there. @type {number|null} */
  let library = $state(null);
  let busy = $state(false);

  const STATUS = ["", "Ongoing", "Completed", "Licensed", "Publishing finished", "Cancelled", "On hiatus"];

  /** @param {boolean} [fresh] ask the source even if the server remembers a recent answer */
  async function load(fresh = false) {
    error = "";
    try {
      const r = await api.remoteSeries(id, $state.snapshot(manga), fresh);
      // Keep the cover and title we had if the source leaves them out of the details.
      manga = { ...manga, ...Object.fromEntries(Object.entries(r.manga).filter(([, v]) => v != null && v !== "")) };
      chapters = r.chapters;
      source = r.source;
      library = r.library ?? null;
    } catch (e) {
      error = String(/** @type {Error} */ (e).message);
    }
  }
  load();

  const genres = $derived((manga.genre ?? "").split(",").map((/** @type {string} */ g) => g.trim()).filter(Boolean));
  const who = $derived([manga.author, manga.artist].filter((v, i, a) => v && a.indexOf(v) === i).join(" · "));
  const shown = $derived(chapters ? (newestFirst ? chapters : [...chapters].reverse()) : []);
  const site = $derived(source?.base_url && manga.url?.startsWith("/") ? source.base_url + manga.url : manga.url?.startsWith("http") ? manga.url : null);

  async function add() {
    busy = true;
    try {
      const r = await api.keepSeries(id, $state.snapshot(manga), true);
      navigate(`/series/${r.series_id}`);
    } catch (e) {
      error = String(/** @type {Error} */ (e).message);
      busy = false;
    }
  }

  /** Reads a chapter without adding the series: the series is kept in the index, then the reader opens. @param {any} c */
  async function read(c) {
    if (busy) return;
    busy = true;
    try {
      const r = await api.keepSeries(id, $state.snapshot(manga), false);
      const s = await api.series(r.series_id);
      const found = s.chapters.find((/** @type {any} */ x) => x.url === c.url) ?? null;
      navigate(found ? `/read/${found.id}` : `/series/${r.series_id}`);
    } catch (e) {
      error = String(/** @type {Error} */ (e).message);
    } finally {
      busy = false;
    }
  }

  /** @param {number} ms */
  const day = (ms) => (ms > 0 ? new Date(ms).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" }) : "");
</script>

<div class="layout">
  <div class="info">
    <section class="hero">
      {#if manga.thumbnail_url}<img class="backdrop" src={thumbUrl(id, manga.thumbnail_url, 400)} alt="" aria-hidden="true" />{/if}
      <a class="back btn icon" href="/browse/source/{id}" aria-label="Back to the source"><Icon name="back" /></a>
      <div class="head">
        {#if manga.thumbnail_url}<img class="cover" src={thumbUrl(id, manga.thumbnail_url, 160)} alt="" />{:else}<span class="cover"></span>{/if}
        <div class="facts">
          <h1 class={{ long: (manga.title ?? "").length > 60 }}>{manga.title || "…"}</h1>
          {#if who}<div class="who">{who}</div>{/if}
          <div class="label status">{STATUS[manga.status] ? `${STATUS[manga.status]} · ` : ""}{source ? `${source.name} (${langName(source.lang)})` : ""}</div>
        </div>
      </div>
    </section>

    <div class="actions">
      {#if library}
        <a class="btn go" href="/series/{library}"><Icon name="check" /> In your library</a>
      {:else}
        <button class="btn primary go" disabled={busy || !chapters} onclick={add}>{busy ? "Adding…" : "Add to library"}</button>
      {/if}
      {#if site}<a class="btn" href={site} target="_blank" rel="noopener noreferrer">Open the site</a>{/if}
    </div>

    {#if manga.description}
      <p class={["desc", { open: expanded }]}>{plain(manga.description)}</p>
      {#if manga.description.length > 220}<button class="more" onclick={() => (expanded = !expanded)}>{expanded ? "Less" : "More"}</button>{/if}
    {/if}
    {#if genres.length}<ul class="genres">{#each genres as g (g)}<li class="label">{g}</li>{/each}</ul>{/if}
  </div>

  <div class="list">
    <div class="bar">
      <span class="label">{chapters ? `${chapters.length} chapters` : error ? "" : "Asking the source…"}</span>
      <span class="spacer"></span>
      {#if chapters?.length}
        <button class="btn icon" onclick={() => (newestFirst = !newestFirst)} aria-label={newestFirst ? "Show oldest first" : "Show newest first"} title={newestFirst ? "Newest first" : "Oldest first"}><Icon name={newestFirst ? "down" : "up"} /></button>
      {/if}
      <button class="btn icon" onclick={() => load(true)} aria-label="Ask the source again" title="Ask the source again"><Icon name="refresh" /></button>
    </div>
    {#if error}
      <div class="empty"><h2>The source did not answer</h2><p>{error}</p><p><button class="btn" onclick={() => load(true)}>Try again</button></p></div>
    {:else if chapters && !chapters.length}
      <div class="empty"><h2>No chapters</h2><p>The source lists none for this series (in this language).</p></div>
    {:else}
      <ul class="chapters">
        {#each shown as c (c.url)}
          <li>
            <button class="row" onclick={() => read(c)} disabled={busy}>
              <span class="name">{c.name}</span>
              <span class="label meta">{[c.scanlator, day(c.date_upload)].filter(Boolean).join(" · ")}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</div>

<style>
  @media (min-width: 1100px) {
    .layout {
      display: grid;
      grid-template-columns: minmax(340px, 420px) 1fr;
      align-items: start;
    }
    .info {
      position: sticky;
      top: 0;
      min-height: 100dvh;
      max-height: 100dvh;
      overflow-y: auto;
      border-right: 1px solid var(--rule);
      padding-bottom: 24px;
    }
    .info .hero {
      padding-top: 72px;
    }
    .info .cover {
      width: 132px;
    }
    .go {
      flex: 1;
      min-width: 0;
    }
  }
  .hero {
    position: relative;
    overflow: hidden;
    border-bottom: 1px solid var(--rule);
    padding: 64px 28px 24px;
  }
  .backdrop {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: blur(28px) saturate(1.1);
    opacity: 0.35;
    transform: scale(1.2);
  }
  .hero::after {
    content: "";
    position: absolute;
    inset: 40% 0 0 0;
    background: linear-gradient(transparent, var(--panel));
  }
  .back {
    position: absolute;
    top: 14px;
    left: 20px;
    z-index: 2;
  }
  .head {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: flex-end;
    gap: 20px;
  }
  .cover {
    display: block;
    width: 120px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: var(--radius-cover);
    box-shadow: var(--cover-shadow);
    background: var(--hover);
    flex-shrink: 0;
  }
  .facts {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  h1 {
    margin: 0;
    font-size: 26px;
    line-height: 1.15;
    font-weight: 600;
    color: var(--ink);
  }
  h1.long {
    font-size: 20px;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .who {
    color: var(--muted);
    font-size: 14px;
  }
  .status {
    color: var(--ok);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    padding: 14px 28px 6px;
  }
  .go {
    min-width: 240px;
  }
  .desc {
    margin: 0;
    padding: 14px 28px 0;
    max-width: 80ch;
    color: var(--muted);
    font-size: 14px;
    white-space: pre-line;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .desc.open {
    display: block;
  }
  .more {
    margin: 4px 28px 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font-size: 13px;
    cursor: pointer;
  }
  .genres {
    list-style: none;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 12px 0 0;
    padding: 0 28px;
  }
  .genres li {
    border: 1px solid var(--rule-soft);
    border-radius: 3px;
    padding: 4px 7px;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 16px 28px 8px;
    border-bottom: 1px solid var(--rule);
    margin-top: 12px;
  }
  .spacer {
    flex: 1;
  }
  .chapters {
    list-style: none;
    margin: 0;
    padding: 0 0 96px;
  }
  .chapters li {
    border-bottom: 1px solid var(--rule-soft);
  }
  .row {
    all: unset;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 3px;
    width: 100%;
    padding: 11px 28px;
    cursor: pointer;
  }
  .row:hover {
    background: var(--hover);
  }
  .row:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .row:disabled {
    cursor: progress;
  }
  .name {
    color: var(--ink);
    font-size: 14px;
  }
  .meta {
    color: var(--faint);
  }
  @media (max-width: 760px) {
    .hero {
      padding: 60px 16px 18px;
    }
    .actions,
    .desc,
    .genres,
    .bar,
    .row {
      padding-left: 16px;
      padding-right: 16px;
    }
    .more {
      margin-left: 16px;
      padding-left: 0;
    }
    .go {
      flex: 1;
      min-width: 0;
    }
  }
</style>
