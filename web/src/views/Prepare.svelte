<script>
  // More → Prepare: the queue, and the folder of raw volumes to choose from (docs/PREPARE.md).
  import { api } from "../lib/api.js";
  import Icon from "../lib/Icon.svelte";
  import { navigate } from "../lib/router.svelte.js";
  import { prepare, reload, watch } from "../prepare/jobs.svelte.js";
  import { join, loadWork, saveConversion, saveWork, size } from "../prepare/model.js";

  /** @type {{ path: string }} */
  let { path } = $props();
  $effect(() => watch());

  /** @type {{ folders: string[], archives: { name: string, bytes: number }[], pages: number }|null} */
  let here = $state(null);
  let error = $state("");
  let note = $state("");
  let filter = $state("");
  /** @type {{ id: number, text: string }|null} */
  let log = $state(null);

  $effect(() => {
    if (!prepare.ready) return;
    api.prepareFolder(path).then((r) => (here = r)).catch((e) => (error = e.message));
  });
  const crumbs = $derived(path.split("/").filter(Boolean));
  const has = (/** @type {string} */ name) => name.toLowerCase().includes(filter.trim().toLowerCase());
  const folders = $derived(here?.folders.filter(has) ?? []);
  const archives = $derived(here?.archives.filter((a) => has(a.name)) ?? []);
  /** @param {string} p */
  const open = (p) => `/more/prepare${p ? `?path=${encodeURIComponent(p)}` : ""}`;
  /** @param {string} p */
  const review = (p) => `/more/prepare/review?path=${encodeURIComponent(p)}`;

  /** @param {() => Promise<unknown>} f */
  async function act(f) {
    note = "";
    try {
      await f();
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    }
    await reload();
  }
  /** @param {import("../prepare/jobs.svelte.js").Job} j */
  function restart(j) {
    if (confirm(`Make every chapter of “${j.series}” again? Those already in the library are replaced.`)) act(() => api.prepareJob(j.id, "restart"));
  }
  /** @param {import("../prepare/jobs.svelte.js").Job} j */
  function remove(j) {
    if (j.state !== "done" && !confirm(`Take “${j.series}” off the list? Its half-done work is thrown away; chapters already in the library stay.`)) return;
    act(() => api.deletePrepareJob(j.id));
  }
  /** Opens a job's review as it was queued. @param {import("../prepare/jobs.svelte.js").Job} j */
  const again = (j) =>
    act(async () => {
      const { path: p, options: o } = await api.prepareJobInfo(j.id, "options");
      saveWork(p, { ...loadWork(p), series: o.series ?? "", find: o.find, replace: o.replace, breaks: o.breaks, titles: o.titles, exclude: o.exclude });
      saveConversion(o.conversion);
      navigate(review(p));
    });
  /** @param {number} id */
  async function showLog(id) {
    if (log?.id === id) return (log = null);
    await act(async () => (log = { id, text: (await api.prepareJobInfo(id, "log")).log }));
  }
  /** @param {import("../prepare/jobs.svelte.js").Job} j */
  function says(j) {
    if (j.state === "failed") return j.result ?? "It failed.";
    if (j.state === "running") return j.stopping ? "Pausing" : (j.phase ?? "Starting");
    if (j.state !== "done" || !j.outcome) return j.state === "paused" ? "Paused. What is finished is kept." : "Waiting";
    const o = j.outcome;
    const saved = o.bytes_before ? ` · ${size(o.bytes_before)} → ${size(o.bytes_after)}` : "";
    return `${o.chapters} chapters${o.kept ? `, ${o.kept} already there` : ""}${saved}`;
  }
</script>

<header class="top">
  <h1>Prepare</h1>
  <p class="lead">Raw volumes, cut into chapters, made smaller and put in the library. The originals are only read.</p>
</header>
{#if note || prepare.error}<p class="note" role="alert">{note || prepare.error}</p>{/if}

{#if !prepare.loaded}
  <div class="empty" aria-busy="true">Loading…</div>
{:else if !prepare.ready && !prepare.error}
  <div class="empty">
    <h2>No raw folder</h2>
    <p>Start tankobon with <code>--raw</code> and the folder your raw volumes are in, and they are listed here.</p>
  </div>
{:else if prepare.ready}
  {#if !prepare.tools.cjxl}<p class="note">Volumes can be looked at, but not converted: <code>cjxl</code> is not installed on the server.</p>{/if}

  {#if prepare.jobs.length}
    <section aria-label="Queue">
      <h2 class="label">Queue</h2>
      <ul>
        {#each prepare.jobs as j (j.id)}
          <li class={j.state}>
            <div class="text">
              <span class="name">{j.series}</span>
              <span class={["says", { bad: j.state === "failed" }]}>{says(j)}</span>
              {#if j.outcome?.failed}<span class="says bad">{j.outcome.failed} pages could not be converted and were kept as they were</span>{/if}
              {#if j.state === "running"}<span class="bar" role="progressbar" aria-label={j.series} aria-valuenow={j.percent ?? 0} aria-valuemin="0" aria-valuemax="100"><span style:width="{j.percent ?? 0}%"></span></span>{/if}
            </div>
            <div class="acts">
              {#if j.state === "running" || j.state === "queued"}
                <button class="btn icon" onclick={() => act(() => api.prepareJob(j.id, "pause"))} disabled={j.stopping} title="Pause" aria-label="Pause {j.series}"><Icon name="pause" size={16} /></button>
              {:else}
                {#if j.state !== "done"}<button class="btn icon" onclick={() => act(() => api.prepareJob(j.id, "resume"))} title="Resume" aria-label="Resume {j.series}"><Icon name="play" size={16} /></button>{/if}
                <button class="btn icon" onclick={() => again(j)} title="Review again" aria-label="Review {j.series} again"><Icon name="settings" size={16} /></button>
                <button class="btn icon" onclick={() => restart(j)} title="Start over" aria-label="Start {j.series} over"><Icon name="refresh" size={16} /></button>
              {/if}
              <button class="btn icon" onclick={() => showLog(j.id)} aria-expanded={log?.id === j.id} title="Log" aria-label="Log of {j.series}"><Icon name="list" size={16} /></button>
              <button class="btn icon" onclick={() => remove(j)} title="Remove from the list" aria-label="Remove {j.series} from the list"><Icon name="trash" size={16} /></button>
            </div>
            {#if log?.id === j.id}<pre class="log mono">{log.text || "Nothing yet."}</pre>{/if}
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  <section aria-label="Raw folder">
    <div class="bar-top">
      <nav class="crumbs" aria-label="Folder">
        <a href={open("")}>Raw folder</a>
        {#each crumbs as c, i (i)}<span>/</span><a href={open(crumbs.slice(0, i + 1).join("/"))}>{c}</a>{/each}
      </nav>
      <span class="spacer"></span>
      {#if (here?.folders.length ?? 0) + (here?.archives.length ?? 0) > 12}
        <label class="field"><Icon name="search" size={16} /><input type="search" bind:value={filter} placeholder="Filter" aria-label="Filter this folder" /></label>
      {/if}
      {#if path && here && (here.archives.length || here.pages || here.folders.length)}
        <a class="btn primary" href={review(path)}>Prepare this folder</a>
      {/if}
    </div>
    {#if error}
      <p class="note" role="alert">{error}</p>
    {:else if !here}
      <div class="empty" aria-busy="true">Loading…</div>
    {:else}
      {#if here.pages}<p class="hint">{here.pages} loose pages here.</p>{/if}
      <ul class="files">
        {#each folders as f (f)}
          <li><a href={open(join(path, f))}><Icon name="folder" /><span class="name">{f}</span><Icon name="next" size={16} /></a></li>
        {/each}
        {#each archives as a (a.name)}
          <li><a href={review(join(path, a.name))}><Icon name="book" /><span class="name">{a.name}</span><span class="mono size">{size(a.bytes)}</span></a></li>
        {/each}
      </ul>
      {#if !folders.length && !archives.length && !here.pages}<div class="empty">{filter ? "Nothing by that name here." : "Nothing to prepare in this folder."}</div>{/if}
    {/if}
  </section>
{/if}

<style>
  .top {
    padding: 22px 28px 14px;
    border-bottom: 1px solid var(--rule);
  }
  h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
  }
  .lead,
  .hint {
    margin: 4px 0 0;
    font-size: 14px;
    color: var(--muted);
  }
  .hint {
    padding: 8px 28px;
  }
  .note {
    margin: 0;
    padding: 10px 28px;
    border-bottom: 1px solid var(--rule-soft);
    color: var(--warn);
  }
  section {
    max-width: 1000px;
    border-bottom: 1px solid var(--rule-soft);
  }
  h2.label {
    margin: 0;
    padding: 18px 28px 6px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 0 8px;
  }
  section[aria-label="Queue"] li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
    padding: 8px 28px;
  }
  .text {
    flex: 1 1 260px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .name {
    color: var(--ink);
    font-size: 14px;
    overflow-wrap: anywhere;
  }
  .says {
    font-size: 13px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .bad {
    color: var(--bad);
  }
  .bar {
    display: block;
    height: 3px;
    margin-top: 3px;
    background: var(--rule-soft);
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .acts {
    display: flex;
    gap: 4px;
  }
  .log {
    flex-basis: 100%;
    max-height: 320px;
    margin: 0;
    padding: 10px 12px;
    overflow: auto;
    font-size: 12px;
    white-space: pre-wrap;
    background: var(--page);
    border: 1px solid var(--rule-soft);
  }
  .bar-top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
    padding: 14px 28px 8px;
  }
  .crumbs {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 8px;
    font-size: 14px;
    color: var(--faint);
    overflow-wrap: anywhere;
  }
  .crumbs a {
    color: var(--muted);
  }
  .crumbs a:last-child {
    color: var(--ink);
    font-weight: 600;
    text-decoration: none;
  }
  .spacer {
    flex: 1;
  }
  .files a {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 28px;
    color: var(--muted);
    text-decoration: none;
  }
  .files a:hover {
    background: var(--hover);
  }
  .files .name {
    flex: 1;
    min-width: 0;
  }
  .size {
    font-size: 12px;
  }
  @media (max-width: 760px) {
    .top,
    .note,
    .hint,
    h2.label,
    .bar-top,
    .files a,
    section[aria-label="Queue"] li {
      padding-left: 16px;
      padding-right: 16px;
    }
  }
</style>
