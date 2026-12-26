<script>
  // A series: what it is, where you are (Continue), and its chapters, newest first as in Mihon.
  import { api, recall, coverUrl, chLabel, when, plain } from "../lib/api.js";
  import { navigate } from "../lib/router.svelte.js";
  import Icon from "../lib/Icon.svelte";
  import { viewer } from "../lib/base.js";
  import Cover from "../lib/Cover.svelte";
  import CategoryPicker from "../lib/CategoryPicker.svelte";
  import Sheet from "../lib/Sheet.svelte";
  import ShareList from "../lib/ShareList.svelte";
  import { missing, work, viewOf, applyView, scanlators, filtering, saveDefault } from "../lib/chapters.js";
  import { queue, watch, entry, reload as reloadQueue } from "../lib/downloads.svelte.js";

  /** @typedef {{ id: number, name: string, number: number|null, scanlator: string|null, uploaded_at: number|null, fetched_at: number, downloaded: boolean, page_count: number|null, read: boolean, bookmarked: boolean, last_page: number, last_read_at: number|null }} Chapter */

  /** @type {{ id: number }} */
  let { id } = $props();
  /** @type {any} */
  let series = $state(null);
  /** @type {Chapter[]} */
  let chapters = $state([]);
  let error = $state("");
  /** @type {import("../lib/chapters.js").ChapterView} */
  let view = $state(viewOf(null));
  let panel = $state(false);
  /** @type {"filter"|"sort"|"display"} */
  let panelTab = $state("filter");
  let savedDefault = $state(false);
  let expanded = $state(false);
  let picking = $state(false);
  /** @type {{ id: number, name: string }[]} */
  let cats = $state([]);
  /** @type {Set<number>|null} */
  let selected = $state(null);
  /** An online series' source: `{ name, lang, base_url }`, null when its extension is gone. @type {any} */
  let source = $state(null);
  let refreshing = $state(false);
  let note = $state("");
  let updSheet = $state(false);
  let shareSheet = $state(false);

  /** "day", "3 days", "4 weeks". @param {number} d */
  const every = (d) => (d === 1 ? "day" : d % 7 === 0 ? (d === 7 ? "week" : `${d / 7} weeks`) : `${d} days`);
  /** "Thu 3 Dec", or "today". @param {number} secs */
  function dayOf(secs) {
    const d = new Date(secs * 1000);
    const diff = Math.round((new Date(d).setHours(0, 0, 0, 0) - new Date().setHours(0, 0, 0, 0)) / 86400000);
    if (diff <= 0) return "at the next update";
    if (diff === 1) return "tomorrow";
    return d.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" });
  }
  /** @param {boolean|null} on */
  async function setAuto(on) {
    try {
      await api.setAutoDownload(id, on);
      await load();
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    }
  }
  /** @param {number|null} days */
  async function setEvery(days) {
    try {
      await api.setFetchInterval(id, days);
      await load();
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    }
  }

  /** @param {any} r */
  function show(r) {
    series = r.series;
    chapters = r.chapters;
    source = r.source;
    view = viewOf(series.chapter_view);
  }
  function showKept() {
    const r = recall(`series/${id}`);
    if (!r) return;
    show(r);
    cats = (recall("categories")?.categories ?? []).filter((/** @type {{id: number}} */ c) => series.categories.includes(c.id));
  }
  showKept();

  async function load() {
    try {
      show(await api.series(id));
      error = "";
      if (series.categories.length) cats = (await api.categories()).categories.filter((/** @type {{id: number}} */ c) => series.categories.includes(c.id));
      else cats = [];
    } catch (e) {
      error = /** @type {Error} */ (e).message;
    }
  }
  load();

  /** Saves the view on the server, for this series only. @param {Partial<import("../lib/chapters.js").ChapterView>} change */
  function setView(change) {
    view = { ...view, ...change };
    savedDefault = false;
    api.setChapterView(id, view).catch(() => {});
  }

  /** @param {"downloaded"|"unread"|"bookmarked"} k */
  const cycle = (k) => setView({ [k]: view[k] === 0 ? 1 : view[k] === 1 ? -1 : 0 });
  /** @param {"source"|"number"|"date"} k */
  const pickSort = (k) => setView(view.sort === k ? { desc: !view.desc } : { sort: k, desc: true });
  /** @param {string} name */
  const toggleScanlator = (name) =>
    setView({ excluded: view.excluded.includes(name) ? view.excluded.filter((s) => s !== name) : [...view.excluded, name] });

  const FILTERS = /** @type {const} */ ([["downloaded", "Downloaded"], ["unread", "Unread"], ["bookmarked", "Bookmarked"]]);
  const SORTS = /** @type {const} */ ([["source", "By source"], ["number", "By chapter number"], ["date", "By upload date"]]);
  const groups = $derived(scanlators(chapters));
  const shown = $derived(applyView(chapters, view));
  const hidden = $derived(chapters.length - shown.length);
  /** What a row is called: the source's name, or "Chapter 12.5" when the view says so. @param {Chapter} c */
  const title = (c) => (view.title === "number" && c.number != null ? `Chapter ${chLabel(c)}` : c.name);
  /** The list with "N missing" rows between chapters of the same work whose numbers jump. */
  const rows = $derived.by(() => {
    /** @type {({ c: Chapter } | { gap: number, key: string })[]} */
    const out = [];
    // Compared with the previous chapter of the same work, so interleaved side stories do not hide or fake a gap.
    /** @type {Map<string, Chapter>} */
    const last = new Map();
    const gaps = view.sort !== "date" && !filtering(view);
    shown.forEach((c) => {
      const before = last.get(work(c));
      last.set(work(c), c);
      const gap = gaps && before ? missing(before, c) : 0;
      if (gap) out.push({ gap, key: `gap-${c.id}` });
      out.push({ c });
    });
    return out;
  });
  const unread = $derived(chapters.filter((c) => !c.read).length);
  const lastRead = $derived(Math.max(0, ...chapters.map((c) => c.last_read_at ?? 0)));
  const latest = $derived(Math.max(0, ...chapters.map((c) => c.uploaded_at ?? c.fetched_at ?? 0)));
  // Continue: the chapter you are in the middle of, else the first unread one after the last one read.
  const next = $derived.by(() => {
    const reading = chapters.find((c) => !c.read && c.last_page > 0);
    if (reading) return reading;
    let lastRead = -1;
    chapters.forEach((c, i) => c.read && (lastRead = i));
    return chapters.slice(lastRead + 1).find((c) => !c.read) ?? chapters.find((c) => !c.read) ?? null;
  });
  const dayAgo = Date.now() / 1000 - 86400;

  /** @param {Chapter} c */
  function status(c) {
    if (c.read) return { text: "READ", cls: "read" };
    if (c.last_page > 0) return { text: c.page_count ? `PAGE ${c.last_page + 1} / ${c.page_count}` : `PAGE ${c.last_page + 1}`, cls: "reading" };
    if (c.fetched_at > dayAgo) return { text: "NEW", cls: "new" };
    return { text: "", cls: "" };
  }

  /** @param {Chapter} c */
  function meta(c) {
    // Titles shown as numbers keep the source's name here, so two "Chapter 4" stay apart.
    const named = view.title === "number" && c.number != null ? c.name : "";
    return [named, when(c.uploaded_at ?? c.fetched_at), c.page_count ? `${c.page_count} pages` : "", c.scanlator ?? ""].filter(Boolean).join(" · ");
  }

  /** @param {Chapter} c */
  function open(c) {
    navigate(`/read/${c.id}`);
  }

  /** @param {Chapter} c */
  function toggle(c) {
    if (!selected) return;
    const s = new Set(selected);
    if (s.has(c.id)) s.delete(c.id);
    else s.add(c.id);
    selected = s;
  }

  /** @param {boolean} read @param {number[]} ids */
  async function mark(read, ids) {
    await api.markRead(ids, read);
    selected = null;
    await load();
  }

  const online = $derived(series && series.source !== "0");

  // Downloads (online series): follow the queue while this page is open; a chapter leaving it was downloaded
  // (or taken out), so the list is loaded again to show it.
  let downloading = $state(false);
  $effect(() => (online && !viewer.readonly ? watch() : undefined));
  /** @type {Set<number>} */
  let wasQueued = new Set();
  $effect(() => {
    void queue.version;
    const now = new Set(queue.items.filter((i) => i.series_id === id).map((i) => i.chapter_id));
    if ([...wasQueued].some((c) => !now.has(c))) load();
    wasQueued = now;
  });
  const downloadedCount = $derived(chapters.filter((c) => c.downloaded).length);

  /** Runs a download action; its error shows in the note. @param {() => Promise<unknown>} f */
  async function dl(f) {
    note = "";
    try {
      await f();
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    }
    await reloadQueue();
  }

  /** Queues the next `n` unread chapters from where you are (all unread when n is 0), in reading order. @param {number} n */
  function downloadNext(n) {
    const ordered = applyView(chapters, { ...view, downloaded: 0, unread: 0, bookmarked: 0 }, { order: false });
    const from = next ? Math.max(0, ordered.findIndex((c) => c.id === next.id)) : 0;
    const want = ordered.slice(from).filter((c) => !c.read && !c.downloaded && !entry(c.id));
    downloading = false;
    const ids = (n ? want.slice(0, n) : want).map((c) => c.id);
    if (!ids.length) {
      note = "Nothing to download: those chapters are downloaded or queued already.";
      return;
    }
    dl(async () => {
      const r = await api.download({ chapters: ids });
      note = `${r.queued} chapter${r.queued === 1 ? "" : "s"} queued`;
    });
  }

  /** @param {number[]} ids */
  function deleteFiles(ids) {
    const n = ids.length;
    if (!confirm(`Delete ${n === 1 ? "this downloaded chapter" : `${n} downloaded chapters`}? ${n === 1 ? "It" : "They"} can still be read online.`)) return;
    dl(async () => {
      await api.deleteDownloads(ids);
      selected = null;
      await load();
    });
  }

  /** The row's download button: what it shows and does. @param {Chapter} c */
  function dlState(c) {
    const q = entry(c.id);
    if (c.downloaded) return { icon: "downloaded", cls: "done", label: "Downloaded · delete the file", run: () => deleteFiles([c.id]) };
    if (q?.state === "downloading")
      return { icon: "", cls: "busy", text: q.total ? `${Math.round(((q.done ?? 0) / q.total) * 100)}%` : "…", label: "Downloading · stop", run: () => dl(() => api.dequeue([c.id])) };
    if (q?.state === "error") return { icon: "refresh", cls: "err", label: `Failed: ${q.error ?? ""} · try again`, run: () => dl(() => api.download({ chapters: [c.id] })) };
    if (q) return { icon: "download", cls: "queued", label: "Queued · take it out of the queue", run: () => dl(() => api.dequeue([c.id])) };
    return { icon: "download", cls: "", label: "Download", run: () => dl(() => api.download({ chapters: [c.id] })) };
  }
  const site = $derived(source?.base_url && series?.url?.startsWith("/") ? source.base_url + series.url : series?.url?.startsWith("http") ? series.url : null);

  /** Asks the source again (an online series) or scans the folder (a local one). */
  async function refresh() {
    refreshing = true;
    note = "";
    try {
      const r = await api.refreshSeries(id);
      await load();
      note = r.no_chapters
        ? "The source listed no chapters this time; the ones here are kept."
        : r.new_chapters
          ? `${r.new_chapters} new chapter${r.new_chapters === 1 ? "" : "s"}${r.queued ? ` · ${r.queued} downloading` : ""}`
          : "No new chapters";
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    } finally {
      refreshing = false;
    }
  }

  async function toggleLibrary() {
    try {
      await api.setInLibrary(id, !series.in_library);
      await load();
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    }
  }

  function markPrevious() {
    if (!selected || selected.size !== 1) return;
    const [only] = selected;
    // "Earlier" in reading order, among the chapters the list shows (Mihon works on the displayed list too).
    const ordered = applyView(chapters, view, { order: false });
    const i = ordered.findIndex((c) => c.id === only);
    mark(true, ordered.slice(0, i).map((c) => c.id));
  }
</script>

<svelte:head><title>{series?.title ?? "Series"} · tankobon</title></svelte:head>

{#if error}
  <div class="empty"><h2>This series did not load</h2><p>{error}</p><a class="btn" href="/library">Back to the library</a></div>
{:else if series}
  <div class="layout">
  <div class="info">
  <section class="hero">
    <img class="backdrop" src={coverUrl(id, 400)} alt="" aria-hidden="true" />
    <a class="back btn icon" href="/library" aria-label="Back to the library"><Icon name="back" /></a>
    <div class="head">
      <span class="cover"><Cover src={coverUrl(id, 160)} title={series.title} lazy={false} /></span>
      <div class="facts">
        <h1>{series.title}</h1>
        {#if series.author || series.artist}
          <div class="who">{[series.author, series.artist].filter((v, i, a) => v && a.indexOf(v) === i).join(" · ")}</div>
        {/if}
        <div class="label status">{series.status === "unknown" ? "" : `${series.status} · `}{series.source === "0" ? "Local" : (source?.name ?? "Online (its extension is not installed)")}</div>
      </div>
    </div>
  </section>

  <div class="actions">
    {#if next}
      <a class="btn primary go" href="/read/{next.id}">
        <Icon name="play" size={16} />{next.last_page > 0 ? "Continue" : chapters.some((c) => c.read) ? "Continue" : "Start reading"} · {next.number != null ? `ch. ${chLabel(next)}` : next.name}
      </a>
    {:else if chapters.length}
      <a class="btn go" href="/read/{chapters[0].id}">Read again from the start</a>
    {/if}
    {#if !viewer.readonly}
    {#if online && !series.in_library}
      <button class="btn primary" onclick={toggleLibrary}>Add to library</button>
    {:else}
      <button class="btn cats" onclick={() => (picking = true)} title="Categories"><Icon name="tag" size={16} /><span>{cats.length ? cats.map((c) => c.name).join(", ") : "Categories"}</span></button>
    {/if}
    {#if online && series.in_library}
      <button class="btn icon kept" onclick={toggleLibrary} aria-label="In the library: take it out" title="In the library. Take it out (where you are is kept)"><Icon name="check" /></button>
    {/if}
    {#if !online || series.in_library}
      <a class="btn icon" href="/browse/search?migrate={series.id}&q={encodeURIComponent(series.title)}" aria-label="Move to another source" title="Move to another source"><Icon name="migrate" /></a>
    {/if}
    <button class="btn icon" onclick={() => (shareSheet = true)} aria-label="Share with a link" title="Share with a link"><Icon name="share" /></button>
    {/if}
    {#if site}<a class="btn icon" href={site} target="_blank" rel="noopener noreferrer" aria-label="Open the site" title="Open the site"><Icon name="browse" /></a>{/if}
  </div>
  {#if note}<p class="note" role="status">{note}</p>{/if}
  {#if chapters.length}
    <div class="progress">
      <span class="meter" aria-hidden="true"><span style:width="{(100 * (chapters.length - unread)) / chapters.length}%"></span></span>
      <dl>
        <div><dt class="label">Read</dt><dd>{chapters.length - unread} of {chapters.length}</dd></div>
        <div><dt class="label">Last read</dt><dd>{lastRead ? when(lastRead) : "Never"}</dd></div>
        <div><dt class="label">{online ? "Newest" : "Added"}</dt><dd>{latest ? when(latest) : "Unknown"}</dd></div>
      </dl>
    </div>
  {/if}
  <Sheet bind:open={shareSheet} title="Share with a link">
    {#if shareSheet}<ShareList series={{ id: series.id, title: series.title, onDisk: chapters.filter((c) => c.downloaded).length }} />{/if}
  </Sheet>
  <CategoryPicker bind:open={picking} series={[{ id: series.id, categories: series.categories }]} onsaved={load} />

  {#if series.description}
    <p class={["desc", { open: expanded }]}>{plain(series.description)}</p>
    {#if series.description.length > 220}
      <button class="more" onclick={() => (expanded = !expanded)}>{expanded ? "Less" : "More"}</button>
    {/if}
  {/if}
  {#if series.genres.length}
    <ul class="genres">{#each series.genres as g (g)}<li class="label">{g}</li>{/each}</ul>
  {/if}
  {#if online && series.in_library && !viewer.readonly}
    <button class="upd" onclick={() => (updSheet = true)} title="How often it is checked, and downloading its new chapters">
      <Icon name="refresh" size={14} />
      <span>
        {series.interval_set ? "Checked every" : "Comes out about every"} {every(series.fetch_interval)}{series.next_update ? ` · next check ${dayOf(series.next_update)}` : ""}{series.auto_download === true ? " · new chapters download" : series.auto_download === false ? " · new chapters never download" : ""}
      </span>
    </button>
  {/if}

  </div>
  <div class="list">
  <div class={["bar", { picking: selected }]}>
    <span class="label">{chapters.length}<span class="long-label">{" "}chapters</span><span class="short-label">{" "}ch.</span> · {unread} unread{#if online && downloadedCount}<span class="long-label">{" · "}{downloadedCount} downloaded</span>{/if}{#if hidden}{" · "}<button class="linkish" onclick={() => { panelTab = "filter"; panel = true; }}>{hidden} hidden</button>{/if}</span>
    <span class="spacer"></span>
    {#if selected}
      <span class="label">{selected.size} selected</span>
      <button class="btn" disabled={!selected.size} onclick={() => selected && mark(true, [...selected])}>Mark read</button>
      <button class="btn" disabled={!selected.size} onclick={() => selected && mark(false, [...selected])}>Mark unread</button>
      <button class="btn" disabled={selected.size !== 1} onclick={markPrevious} title="Mark every chapter before the selected one as read">Mark earlier read</button>
      {#if online}
        <button class="btn" disabled={!selected.size} onclick={() => selected && dl(async () => { await api.download({ chapters: [...(selected ?? [])] }); selected = null; })}><Icon name="download" size={16} />Download</button>
        <button class="btn" disabled={!chapters.some((c) => c.downloaded && selected?.has(c.id))} onclick={() => deleteFiles(chapters.filter((c) => c.downloaded && selected?.has(c.id)).map((c) => c.id))}><Icon name="trash" size={16} />Delete downloads</button>
      {/if}
      <button class="btn icon" onclick={() => (selected = null)} aria-label="Stop selecting"><Icon name="close" /></button>
    {:else}
      {#if !viewer.readonly}<button class="btn icon" onclick={() => (selected = new Set())} aria-label="Select chapters" title="Select chapters"><Icon name="select" /></button>{/if}
      <button class="btn icon" onclick={() => setView({ desc: !view.desc })} aria-label={view.desc ? "Show oldest first" : "Show newest first"} title={view.desc ? "Newest first" : "Oldest first"}><Icon name={view.desc ? "down" : "up"} /></button>
      {#if online && !viewer.readonly}<button class="btn icon" onclick={() => (downloading = true)} aria-label="Download chapters" title="Download chapters"><Icon name="download" /></button>{/if}
      {#if !viewer.readonly}<button class="btn icon" onclick={refresh} disabled={refreshing} aria-label={online ? "Look for new chapters" : "Scan the folder again"} title={online ? "Look for new chapters" : "Scan the folder again"}><Icon name="refresh" /></button>{/if}
      <button class={["btn icon", { dot: filtering(view) }]} onclick={() => (panel = true)} aria-label="Filter, sort and display" title="Filter, sort and display"><Icon name="filter" /></button>
    {/if}
  </div>

  {#if chapters.length === 0}
    <div class="empty"><p>{online ? "The source lists no chapters for this series." : "No chapters in this folder yet."}</p></div>
  {:else if shown.length === 0}
    <div class="empty"><p>Every chapter is hidden by the filters.</p><button class="btn" onclick={() => setView({ downloaded: 0, unread: 0, bookmarked: 0, excluded: [] })}>Show all chapters</button></div>
  {:else}
    <ul class="chapters">
      {#each rows as r ("c" in r ? r.c.id : r.key)}
        {#if "gap" in r}
          <li class="gap"><span class="label">{r.gap} missing chapter{r.gap === 1 ? "" : "s"}</span></li>
        {:else}
        {@render chapterRow(r.c)}
        {/if}
      {/each}
    </ul>
  {/if}
  </div>
  </div>
{:else}
  <div class="layout" aria-busy="true" aria-label="Loading the series">
    <div class="info"><section class="hero"><div class="head"><span class="cover skel"></span></div></section></div>
    <div class="list waiting">{#each { length: 12 }, n (n)}<span class="skel"></span>{/each}</div>
  </div>
{/if}

<Sheet bind:open={panel} title="Chapters">
  <div class="ptabs" role="tablist">
    {#each [["filter", "Filter"], ["sort", "Sort"], ["display", "Display"]] as [v, label] (v)}
      <button role="tab" aria-selected={panelTab === v} class={{ on: panelTab === v }} onclick={() => (panelTab = /** @type {any} */ (v))}>{label}</button>
    {/each}
  </div>
  {#if panelTab === "filter"}
    <ul class="opts">
      {#each FILTERS as [k, label] (k)}
        <li>
          <button class="tri" onclick={() => cycle(k)} aria-label="{label}: {view[k] === 1 ? 'only these' : view[k] === -1 ? 'leave these out' : 'off'}">
            <span class={["box", { yes: view[k] === 1, no: view[k] === -1 }]} aria-hidden="true">{#if view[k] === 1}<Icon name="check" size={14} />{:else if view[k] === -1}<Icon name="close" size={14} />{/if}</span>
            {label}
            <span class="label hint">{view[k] === 1 ? "only" : view[k] === -1 ? "excluded" : ""}</span>
          </button>
        </li>
      {/each}
    </ul>
    <p class="help">Tap once to show only those chapters, twice to leave them out.</p>
    {#if groups.length > 1 || view.excluded.length}
      <fieldset>
        <legend class="label">Scanlators</legend>
        {#each groups as g (g.name)}
          <label class="radio"><input type="checkbox" checked={!view.excluded.includes(g.name)} onchange={() => toggleScanlator(g.name)} />{g.name}<span class="label hint">{g.count}</span></label>
        {/each}
        <p class="help inline">Unticked groups are hidden here and skipped by the reader.</p>
      </fieldset>
    {/if}
  {:else if panelTab === "sort"}
    <ul class="opts">
      {#each SORTS as [k, label] (k)}
        <li>
          <button class={["sortopt", { on: view.sort === k }]} onclick={() => pickSort(k)}>
            <span class="arrow" aria-hidden="true">{#if view.sort === k}<Icon name={view.desc ? "down" : "up"} size={15} />{/if}</span>
            {label}
            {#if view.sort === k}<span class="label hint">{view.desc ? "newest first" : "oldest first"}</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
  {:else}
    <fieldset>
      <legend class="label">Chapter titles</legend>
      <label class="radio"><input type="radio" name="title" value="name" checked={view.title === "name"} onchange={() => setView({ title: "name" })} />As the source names them</label>
      <label class="radio"><input type="radio" name="title" value="number" checked={view.title === "number"} onchange={() => setView({ title: "number" })} />Chapter number</label>
    </fieldset>
  {/if}
  {#snippet footer()}
    <button class="btn" onclick={() => { saveDefault(view); savedDefault = true; }} title="Series you have not set up yet start with these filters, sort and titles (scanlators are not included)">{savedDefault ? "Saved as default" : "Use for every series"}</button>
  {/snippet}
</Sheet>

<Sheet bind:open={downloading} title="Download">
  <ul class="opts">
    {#each [[1, "Next chapter"], [5, "Next 5 chapters"], [10, "Next 10 chapters"], [0, "Every unread chapter"]] as [n, label] (n)}
      <li><button class="sortopt" onclick={() => downloadNext(Number(n))}><span class="arrow" aria-hidden="true"><Icon name="download" size={15} /></span>{label}</button></li>
    {/each}
    <li><button class="sortopt" onclick={() => { downloading = false; dl(async () => { const r = await api.download({ series: id, which: "all" }); note = `${r.queued} chapter${r.queued === 1 ? "" : "s"} queued`; }); }}><span class="arrow" aria-hidden="true"><Icon name="download" size={15} /></span>Every chapter</button></li>
  </ul>
  <p class="help">From where you are, in reading order; chapters already downloaded or queued are skipped. <a href="/more/downloads">See the queue</a></p>
</Sheet>

<Sheet bind:open={updSheet} title="Updates">
  {#if series}
    <h3 class="label sheet-h">New chapters</h3>
    <ul class="opts">
      {#each [[null, "As the settings say", "by category"], [true, "Always download", ""], [false, "Never download", ""]] as [v, label, hint] (String(v))}
        <li>
          <button class={["sortopt", { on: series.auto_download === v }]} onclick={() => setAuto(/** @type {boolean|null} */ (v))}>
            <span class="arrow" aria-hidden="true">{#if series.auto_download === v}<Icon name="check" size={15} />{/if}</span>{label}
            {#if hint}<span class="label hint">{hint}</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
    <h3 class="label sheet-h">How often it is checked</h3>
    <ul class="opts">
      <li>
        <button class={["sortopt", { on: !series.interval_set }]} onclick={() => setEvery(null)}>
          <span class="arrow" aria-hidden="true">{#if !series.interval_set}<Icon name="check" size={15} />{/if}</span>As it comes out
          <span class="label hint">{series.interval_set ? "measured from its chapters" : `about every ${every(series.fetch_interval)}`}</span>
        </button>
      </li>
      {#each [1, 2, 3, 7, 14, 28] as d (d)}
        <li>
          <button class={["sortopt", { on: series.interval_set && series.fetch_interval === d }]} onclick={() => setEvery(d)}>
            <span class="arrow" aria-hidden="true">{#if series.interval_set && series.fetch_interval === d}<Icon name="check" size={15} />{/if}</span>Every {every(d)}
          </button>
        </li>
      {/each}
    </ul>
    <p class="help">
      {series.next_update ? `Next check ${dayOf(series.next_update)}. ` : ""}A library update skips a series until its next chapter is due (unless that is turned off in <a href="/more/updates">Library updates</a>). The refresh button here always asks.
    </p>
  {/if}
</Sheet>

{#snippet dlButton(/** @type {Chapter} */ c, /** @type {ReturnType<typeof dlState>} */ d)}
  <button class={["dl", d.cls]} onclick={d.run} aria-label="{d.label}: {c.name}" title={d.label}>
    {#if d.icon}<Icon name={d.icon} size={18} />{:else}<span class="mono pct">{d.text}</span>{/if}
  </button>
{/snippet}

{#snippet chapterRow(/** @type {Chapter} */ c)}
        <li class={{ read: c.read }}>
          {#if selected}
            <label class="row">
              <input type="checkbox" checked={selected.has(c.id)} onchange={() => toggle(c)} />
              <span class="name">{title(c)}</span>
              <span class="label st {status(c).cls}">{status(c).text}</span>
            </label>
          {:else}
            <a class="row" href="/read/{c.id}" onclick={(e) => { e.preventDefault(); open(c); }}>
              <span class="text">
                <span class="name">{#if c.bookmarked}<span class="mark"><Icon name="bookmark" size={13} /></span>{/if}{title(c)}</span>
                <span class="mono sub">{meta(c)}</span>
              </span>
              {#if c.read}<span class="seen"><Icon name="check" size={15} /><span class="sr-only">Read</span></span>{:else}<span class="label st {status(c).cls}">{status(c).text}</span>{/if}
            </a>
            {#if online && !viewer.readonly}{@render dlButton(c, dlState(c))}{/if}
          {/if}
        </li>
{/snippet}

<style>
  /* Wide screens: what the series is on the left (it stays put), its chapters on the right. */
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
    .list {
      min-height: 100dvh;
    }
    .info .hero {
      padding-top: 76px;
    }
    .info .cover {
      width: 148px;
    }
    /* The narrow column: Continue gets a row of its own, the rest share the next. */
    .info .go {
      flex: 1 1 100%;
      min-width: 0;
    }
    .info .cats {
      flex: 1 1 0;
      max-width: none;
    }
  }
  .linkish {
    border: 0;
    padding: 0;
    background: none;
    font: inherit;
    color: var(--accent);
    text-transform: inherit;
    letter-spacing: inherit;
    cursor: pointer;
  }
  .dot {
    position: relative;
  }
  .dot::after {
    content: "";
    position: absolute;
    top: 6px;
    right: 6px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
  }
  li.gap {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 28px;
    border-bottom: 1px solid var(--rule-soft);
  }
  li.gap::before,
  li.gap::after {
    content: "";
    flex: 1;
    border-top: 1px dashed var(--rule-soft);
  }
  li.gap .label {
    color: var(--warn);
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
    overflow: hidden;
    width: 120px;
    aspect-ratio: 2 / 3;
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
    gap: 8px;
    padding: 16px 28px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .short-label {
    display: none;
  }
  .note {
    margin: 0;
    padding: 10px 28px;
    font-size: 13px;
    color: var(--muted);
    border-bottom: 1px solid var(--rule-soft);
  }
  .go {
    min-width: 240px;
    min-height: 44px;
  }
  .go :global(path) {
    fill: currentColor;
  }
  .cats {
    min-width: 0;
    max-width: 320px;
  }
  .cats span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .kept {
    color: var(--accent);
  }
  .progress {
    padding: 16px 28px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .progress dl {
    display: flex;
    flex-wrap: wrap;
    gap: 12px 28px;
    margin: 14px 0 0;
  }
  .progress dt {
    color: var(--faint);
  }
  .progress dd {
    margin: 5px 0 0;
    font-size: 14px;
    color: var(--ink);
  }
  .waiting {
    display: grid;
    align-content: start;
    gap: 12px;
    padding: 84px 28px 0;
  }
  .waiting .skel {
    height: 40px;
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
  .upd {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 14px 28px 0;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    font-size: 13px;
    color: var(--muted);
    text-align: left;
    cursor: pointer;
  }
  .upd:hover span {
    color: var(--ink);
    text-decoration: underline;
  }
  .sheet-h {
    margin: 4px 0 6px;
    padding: 0 20px;
  }
  .sheet-h:not(:first-child) {
    margin-top: 18px;
  }
  .genres li {
    border: 1px solid var(--rule-soft);
    border-radius: 3px;
    padding: 4px 7px;
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    min-height: 68px;
    padding: 12px 28px;
    border-bottom: 1px solid var(--rule);
    position: sticky;
    top: 0;
    z-index: 3;
    background: var(--panel);
  }
  .spacer {
    flex: 1;
  }
  .chapters {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .chapters li {
    /* Hundreds of rows: those out of sight are not laid out until they come near. */
    content-visibility: auto;
    contain-intrinsic-size: auto 60px;
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--rule-soft);
  }
  .chapters li:not(.gap):hover {
    background: var(--hover);
  }
  .chapters li > .row {
    flex: 1;
    min-width: 0;
  }
  /* The download button at the end of an online chapter's row (Mihon's). */
  .dl {
    flex-shrink: 0;
    width: 40px;
    height: 40px;
    margin-right: 16px;
    display: grid;
    place-items: center;
    border: 0;
    border-radius: var(--radius, 6px);
    background: none;
    color: var(--faint);
    cursor: pointer;
  }
  .dl:hover {
    background: var(--hover);
    color: var(--ink);
  }
  .dl.done {
    color: var(--accent);
  }
  .dl.queued {
    color: var(--muted);
    animation: wait 1.6s ease-in-out infinite;
  }
  .dl.busy {
    color: var(--accent);
  }
  .dl.err {
    color: var(--warn);
  }
  .pct {
    font-size: 11px;
  }
  @keyframes wait {
    50% {
      opacity: 0.35;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dl.queued {
      animation: none;
    }
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 11px 28px;
    text-decoration: none;
    cursor: pointer;
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .name {
    flex: 1;
    min-width: 0;
    font-size: 14px;
    color: var(--ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mark {
    color: var(--accent);
    margin-right: 6px;
    vertical-align: -2px;
  }
  .sub {
    font-size: 11px;
    line-height: 1.6;
    color: var(--faint);
  }
  li.read .name {
    color: var(--faint);
  }
  .st.read {
    color: var(--faint);
  }
  .seen {
    display: flex;
    color: var(--faint);
  }
  .st.reading,
  .st.new {
    color: var(--accent);
  }
  @media (max-width: 760px) {
    .hero {
      padding: 64px 16px 18px;
    }
    .cover {
      width: 104px;
    }
    h1 {
      font-size: 21px;
    }
    .actions,
    .progress,
    .note,
    .bar,
    .row {
      padding-left: 16px;
      padding-right: 16px;
    }
    /* The counts and the chapter tools share one row. */
    .bar {
      flex-wrap: nowrap;
      gap: 0;
      min-height: 56px;
      padding-top: 6px;
      padding-bottom: 6px;
    }
    .bar > .label:first-child {
      flex: 1 1 0;
      letter-spacing: 0;
    }
    .bar.picking {
      flex-wrap: wrap;
      gap: 6px;
    }
    .bar.picking > .label:first-child {
      display: none;
    }
    .bar .btn.icon {
      flex-shrink: 0;
      width: 36px;
      border-color: transparent;
      background: none;
    }
    .bar .spacer {
      display: none;
    }
    .go {
      flex: 1 1 100%;
      min-width: 0;
    }
    /* The buttons under Continue share one row; the site is an icon. */
    .actions .btn:not(.go, .icon) {
      flex: 1 1 0;
      min-width: 0;
      max-width: none;
      justify-content: center;
    }
    .long-label {
      display: none;
    }
    .short-label {
      display: inline;
    }
    .desc,
    .genres {
      padding-left: 16px;
      padding-right: 16px;
    }
    .upd {
      margin-left: 16px;
      margin-right: 16px;
    }
    .more {
      margin-left: 16px;
    }
  }
</style>
