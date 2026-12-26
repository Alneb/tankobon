<script>
  // Updates (chapters as they arrived) and History (the last chapter you read in each series), grouped by day.
  import PageHead from "../lib/PageHead.svelte";
  import { api, coverUrl, recall } from "../lib/api.js";
  import Cover from "../lib/Cover.svelte";
  import Icon from "../lib/Icon.svelte";
  import { viewer } from "../lib/base.js";
  import { updates, start, why, reload as reloadUpdates } from "../lib/updates.svelte.js";

  /** @type {{ kind: "updates" | "history" }} */
  let { kind } = $props();
  /** @typedef {{ chapter_id: number, chapter: string, number: number|null, series_id: number, series: string, at: number, read: boolean, last_page: number, page_count: number|null, read_seconds: number, resume: number|null }} Event */
  /** @type {Event[]|null} */
  let items = $state(null);
  let error = $state("");

  function load() {
    (kind === "updates" ? api.updates() : api.history())
      .then((r) => {
        items = r.chapters;
        // Looking at Updates clears its badge (then the count is fetched again, so one fetched earlier cannot bring
        // the badge back).
        if (kind === "updates" && !viewer.readonly) api.seenUpdates().then(reloadUpdates, () => {});
      })
      .catch((/** @type {Error} */ e) => (error = e.message));
  }
  $effect(() => {
    items = recall(kind)?.chapters ?? null;
    load();
  });
  // An update that ends brings its chapters into the list.
  let seenVersion = updates.version;
  $effect(() => {
    if (kind === "updates" && updates.version !== seenVersion) {
      seenVersion = updates.version;
      load();
    }
  });

  let details = $state(false);
  let startError = $state("");
  async function update() {
    startError = await start();
  }

  /** "today 14:05", "tomorrow 02:00", "Thu 3 Dec 14:05"; without the time when `dateOnly`. @param {number} secs */
  function at(secs, dateOnly = false) {
    const d = new Date(secs * 1000);
    const time = dateOnly ? "" : " " + d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    const days = Math.round((new Date(d).setHours(0, 0, 0, 0) - new Date().setHours(0, 0, 0, 0)) / 86400000);
    if (days === 0) return `today${time}`;
    if (days === 1) return `tomorrow${time}`;
    if (days === -1) return `yesterday${time}`;
    return `${d.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" })}${time}`;
  }

  /** @template T @param {T[]} list @param {(t: T) => string} key */
  function grouped(list, key) {
    /** @type {Map<string, T[]>} */
    const m = new Map();
    for (const t of list) m.set(key(t), [...(m.get(key(t)) ?? []), t]);
    return [...m.entries()].map(([k, v]) => ({ key: k, items: v }));
  }

  /** @param {number} n @param {string} one @param {string} [many] */
  const count = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

  /** Reading time, short: "45 min", "3 h 10 min". @param {number} secs */
  function spent(secs) {
    const m = Math.round(secs / 60);
    if (m < 1) return "";
    return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
  }

  /** @param {Event} i */
  async function forget(i) {
    items = (items ?? []).filter((x) => x.series_id !== i.series_id);
    await api.forgetHistory(i.series_id).catch(load);
  }

  let confirming = $state(false);
  async function clearAll() {
    if (!confirming) {
      confirming = true;
      setTimeout(() => (confirming = false), 4000);
      return;
    }
    confirming = false;
    items = [];
    await api.clearHistory().catch(load);
  }

  /** @param {number} secs */
  function day(secs) {
    const d = new Date(secs * 1000);
    const today = new Date();
    const yesterday = new Date(Date.now() - 86400000);
    if (d.toDateString() === today.toDateString()) return "Today";
    if (d.toDateString() === yesterday.toDateString()) return "Yesterday";
    return d.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long", year: d.getFullYear() === today.getFullYear() ? undefined : "numeric" });
  }

  const groups = $derived.by(() => {
    /** @type {{ day: string, items: Event[] }[]} */
    const out = [];
    for (const i of items ?? []) {
      const d = day(i.at);
      if (out.at(-1)?.day !== d) out.push({ day: d, items: [] });
      out.at(-1)?.items.push(i);
    }
    return out;
  });

  /** Which rows of several chapters are open, by day and series. @type {Record<string, boolean>} */
  let open = $state({});
  /** A day's chapters, one entry a series: a series that got many takes one row until it is opened. @param {string} day @param {Event[]} list */
  const bySeries = (day, list) => grouped(list, (i) => String(i.series_id)).map((s) => ({ ...s, id: `${day}/${s.key}`, left: s.items.filter((i) => !i.read).length }));
  /** " · 1199 to 1203", when the chapters have numbers. @param {Event[]} list */
  function span(list) {
    const n = list.map((i) => i.number).filter((x) => x != null);
    if (n.length !== list.length) return "";
    const [lo, hi] = [Math.min(...n), Math.max(...n)];
    return lo === hi ? "" : ` · ${lo} to ${hi}`;
  }

  /** @param {Event} i */
  function status(i) {
    if (kind === "history") return i.read ? "READ" : i.page_count ? `PAGE ${i.last_page + 1} / ${i.page_count}` : `PAGE ${i.last_page + 1}`;
    return i.read ? "READ" : i.last_page > 0 ? `PAGE ${i.last_page + 1}` : "";
  }
</script>

<PageHead title={kind === "updates" ? "Updates" : "History"}>
  {#if kind === "updates" && !viewer.readonly}
    {#if updates.running}
      <button class="btn" onclick={() => api.cancelUpdate().catch(() => {})} disabled={updates.running.cancelling}>{updates.running.cancelling ? "Stopping…" : "Stop"}</button>
    {:else}
      <button class="btn" onclick={update}><Icon name="refresh" size={16} />Update library</button>
    {/if}
  {/if}
  {#if kind === "history" && items?.length}
    <button class={["btn", { danger: confirming }]} onclick={clearAll}>{confirming ? "Tap again to clear History" : "Clear"}</button>
  {/if}
</PageHead>

{#if kind === "updates"}
  {#if updates.running}
    {@render progress(updates.running)}
  {:else if updates.last || startError}
    {@render report()}
  {/if}
{/if}

{#snippet progress(/** @type {import("../lib/updates.svelte.js").Running} */ run)}
  <div class="status" role="status">
    <div class="line">
      <span class="label">{run.total ? `Updating · ${run.done} of ${run.total}` : "Updating · looking at the library"}</span>
      {#if run.new_chapters}<span class="label good">{count(run.new_chapters, "new chapter")}</span>{/if}
      {#if run.errors}<span class="label bad">{count(run.errors, "failed", "failed")}</span>{/if}
    </div>
    <div class="meter" aria-hidden="true"><span style:width="{run.total ? (100 * run.done) / run.total : 0}%"></span></div>
    {#if run.current.length}<p class="cur">Asking about {run.current.join(" · ")}</p>{/if}
  </div>
{/snippet}

{#snippet report()}
  <div class="status">
    {#if startError}<p class="cur bad" role="alert">{startError}</p>{/if}
    {#if updates.last}
      {@render summary(updates.last)}
    {/if}
  </div>
{/snippet}

{#snippet summary(/** @type {import("../lib/updates.svelte.js").Report} */ last)}
  <div class="line">
    <span class="label">Last update {at(last.finished_at ?? last.started_at)}</span>
    <span class="facts">
      {[
        last.new_chapters ? count(last.new_chapters, "new chapter") : "No new chapters",
        last.queued ? `${last.queued} downloading` : "",
        last.errors.length ? count(last.errors.length, "series", "series") + " failed" : "",
        last.skipped.length ? `${last.skipped.length} skipped` : "",
        last.cancelled ? "stopped early" : "",
      ]
        .filter(Boolean)
        .join(" · ")}
    </span>
    <span class="spacer"></span>
    {#if last.found.length || last.errors.length || last.skipped.length}
      <button class="linkish" onclick={() => (details = !details)} aria-expanded={details}>{details ? "Hide details" : "Details"}</button>
    {/if}
    <a class="linkish" href="/more/updates">Settings</a>
  </div>
  <p class="cur">{updates.next_run ? `Next update ${at(updates.next_run)}` : "Automatic updates are off"}</p>
  {#if details}
    <div class="details">
      {#if last.found.length}
        <h3 class="label">New chapters</h3>
        <ul class="plain">
          {#each last.found as f (f.series_id)}
            <li><a href="/series/{f.series_id}">{f.title}</a><span class="mono dim">+{f.new_chapters}{f.queued ? ` · ${f.queued} downloading` : ""}</span></li>
          {/each}
        </ul>
      {/if}
      {#each grouped(last.errors, (e) => e.source_name || "The update") as g (g.key)}
        <h3 class="label bad">Failed · {g.key}</h3>
        <ul class="plain">
          {#each g.items as e (e.series_id + e.error)}
            <li>{#if e.series_id}<a href="/series/{e.series_id}">{e.title}</a>{/if}<span class="dim">{e.error}</span></li>
          {/each}
        </ul>
      {/each}
      {#each grouped(last.skipped, why) as g (g.key)}
        <details>
          <summary class="label">Skipped · {g.key} · {g.items.length}</summary>
          <ul class="plain">
            {#each g.items as k (k.series_id)}
              <li><a href="/series/{k.series_id}">{k.title}</a>{#if k.until}<span class="mono dim">expected around {at(k.until, true)}</span>{/if}</li>
            {/each}
          </ul>
        </details>
      {/each}
    </div>
  {/if}
{/snippet}

{#if error}
  <div class="empty"><h2>This did not load</h2><p>{error}</p></div>
{:else if items === null}
  <div class="empty" aria-busy="true">Loading…</div>
{:else if items.length === 0}
  <div class="empty">
    {#if kind === "updates"}
      <h2>No new chapters</h2><p>New chapters show up here when the library is updated.</p>
    {:else}
      <h2>Nothing read yet</h2><p>The chapters you read show up here.</p>
    {/if}
  </div>
{:else}
  <div class="feed">
  {#each groups as g (g.day)}
    <h2 class="label day">{g.day}</h2>
    <ul>
      {#if kind === "history"}
        {#each g.items as i (i.chapter_id)}{@render row(i, true)}{/each}
      {:else}
        {#each bySeries(g.day, g.items) as s (s.key)}
          {#if s.items.length === 1}
            {@render row(s.items[0], true)}
          {:else}
            <li class={{ read: !s.left }}>
              <a href="/series/{s.items[0].series_id}" class="cover" aria-label={s.items[0].series}><Cover src={coverUrl(s.items[0].series_id, 48)} title={s.items[0].series} small /></a>
              <button class="text" onclick={() => (open[s.id] = !open[s.id])} aria-expanded={!!open[s.id]}>
                <span class="series">{s.items[0].series}</span>
                <span class="chapter">{s.items.length} new chapters{span(s.items)}</span>
              </button>
              <span class="label st">{s.left ? (s.left < s.items.length ? `${s.left} unread` : "") : "Read"}</span>
              <button class={["btn", "icon", "ghost", "turn", { open: open[s.id] }]} onclick={() => (open[s.id] = !open[s.id])} aria-label="{open[s.id] ? 'Hide' : 'Show'} the chapters of {s.items[0].series}"><Icon name="down" size={16} /></button>
            </li>
            {#if open[s.id]}{#each s.items as i (i.chapter_id)}{@render row(i, false)}{/each}{/if}
          {/if}
        {/each}
      {/if}
    </ul>
  {/each}
  </div>
{/if}

{#snippet row(/** @type {Event} */ i, /** @type {boolean} */ whole)}
  <li class={{ read: kind === "updates" && i.read, inner: !whole }}>
    {#if whole}<a href="/series/{i.series_id}" class="cover" aria-label={i.series}><Cover src={coverUrl(i.series_id, 48)} title={i.series} small /></a>{/if}
    <a href="/read/{kind === "history" ? (i.resume ?? i.chapter_id) : i.chapter_id}" class="text" title={kind === "history" && i.resume && i.resume !== i.chapter_id ? "Opens the next chapter" : undefined}>
      {#if whole}<span class="series">{i.series}</span>{/if}
      <span class="chapter">{i.chapter}{#if kind === "history" && spent(i.read_seconds)}<span class="mono time"> · {spent(i.read_seconds)}</span>{/if}</span>
      {#if kind === "history" && !i.read && i.page_count}<span class="meter" aria-hidden="true"><span style:width="{(100 * (i.last_page + 1)) / i.page_count}%"></span></span>{/if}
    </a>
    <span class={["label", "st", { quiet: i.read }]}>{kind === "history" && i.read && i.resume == null ? "DONE" : status(i)}</span>
    {#if kind === "history"}
      <button class="btn icon ghost forget" onclick={() => forget(i)} aria-label="Remove {i.series} from History" title="Remove from History"><Icon name="close" size={16} /></button>
    {/if}
  </li>
{/snippet}

<style>
  .danger {
    color: var(--bad);
    border-color: var(--bad);
  }
  .ghost {
    color: var(--faint);
  }
  @media (hover: hover) {
    .forget {
      opacity: 0;
    }
    li:hover .forget,
    .forget:focus-visible {
      opacity: 1;
    }
  }
  .turn :global(svg) {
    transition: transform 0.15s;
  }
  .turn.open :global(svg) {
    transform: rotate(180deg);
  }
  .feed {
    max-width: 960px;
    padding-bottom: 48px;
  }
  .time {
    font-size: 12px;
    color: var(--faint);
  }
  .day {
    margin: 0;
    padding: 18px 28px 8px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    border-top: 1px solid var(--rule-soft);
  }
  li {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px 28px;
    border-bottom: 1px solid var(--rule-soft);
  }
  li:hover {
    background: var(--hover);
  }
  .cover {
    display: block;
    flex-shrink: 0;
    width: 40px;
    aspect-ratio: 2 / 3;
    border-radius: 2px;
    overflow: hidden;
    background: var(--hover);
  }
  /* A chapter under its series' row: in line with the text above it. */
  li.inner {
    min-height: 44px;
    padding-left: 82px;
  }
  button.text {
    padding: 0;
    border: 0;
    background: none;
    text-align: left;
    cursor: pointer;
  }
  .text .meter {
    width: min(180px, 100%);
    margin-top: 6px;
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    text-decoration: none;
  }
  .series {
    font-size: 14px;
    color: var(--ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .chapter {
    font-size: 13px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  li.read .series,
  li.read .chapter {
    color: var(--faint);
  }
  .st {
    flex-shrink: 0;
    color: var(--accent);
  }
  .st.quiet,
  li.read .st {
    color: var(--faint);
  }
  .status {
    padding: 12px 28px 14px;
    border-bottom: 1px solid var(--rule);
    background: var(--nav);
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px 14px;
  }
  .facts {
    font-size: 13px;
    color: var(--ink);
  }
  .spacer {
    flex: 1;
  }
  .cur {
    margin: 6px 0 0;
    font-size: 13px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .good {
    color: var(--ok);
  }
  .bad {
    color: var(--bad);
  }
  .status .meter {
    margin-top: 8px;
  }
  .status .meter span {
    transition: width 0.3s;
  }
  .linkish {
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    font-size: 13px;
    color: var(--accent);
    cursor: pointer;
    text-decoration: none;
  }
  .details {
    margin-top: 10px;
    display: grid;
    gap: 6px;
  }
  .details h3 {
    margin: 8px 0 2px;
  }
  .details summary {
    cursor: pointer;
    padding: 4px 0;
  }
  ul.plain {
    border: 0;
  }
  ul.plain li {
    padding: 3px 0;
    border: 0;
    gap: 10px;
    font-size: 13px;
    background: none;
  }
  ul.plain a {
    color: var(--ink);
    text-decoration: none;
  }
  ul.plain a:hover {
    text-decoration: underline;
  }
  .dim {
    color: var(--muted);
    font-size: 12px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  @media (max-width: 760px) {
    .status,
    .day,
    li {
      padding-left: 16px;
      padding-right: 16px;
    }
    li.inner {
      padding-left: 70px;
    }
  }
</style>
