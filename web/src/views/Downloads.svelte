<script>
  // The download queue, as Mihon's: in order, grouped by series, live progress, pause, and moving things up or down.
  import { api } from "../lib/api.js";
  import Icon from "../lib/Icon.svelte";
  import { queue, watch, reload } from "../lib/downloads.svelte.js";

  $effect(() => watch());

  let note = $state("");

  /** Consecutive chapters of one series under one heading. */
  const groups = $derived.by(() => {
    /** @type {{ key: string, series_id: number, title: string, items: import("../lib/downloads.svelte.js").QueueItem[] }[]} */
    const out = [];
    for (const it of queue.items) {
      const last = out.at(-1);
      if (last && last.series_id === it.series_id) last.items.push(it);
      else out.push({ key: `${it.series_id}-${it.chapter_id}`, series_id: it.series_id, title: it.series_title, items: [it] });
    }
    return out;
  });
  const failed = $derived(queue.items.filter((i) => i.state === "error"));
  const busy = $derived(queue.items.filter((i) => i.state === "downloading").length);
  const waiting = $derived(queue.items.length - failed.length - busy);
  const summary = $derived([busy ? `${busy} downloading` : "", waiting ? `${waiting} waiting` : ""].filter(Boolean).join(" · "));

  /** Runs an action and shows its error, if any. @param {() => Promise<unknown>} f */
  async function act(f) {
    note = "";
    try {
      await f();
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    }
    await reload();
  }

  /** @param {import("../lib/downloads.svelte.js").QueueItem} it */
  function stateText(it) {
    if (it.state === "downloading") return it.total ? `${it.done ?? 0} / ${it.total}` : "Starting";
    if (it.state === "error") return "Failed";
    return queue.paused ? "Paused" : "Queued";
  }
</script>

<header class="top">
  <h1>Downloads</h1>
  <span class="label count">
    {summary}{#if failed.length}{summary ? " · " : ""}<span class="warn">{failed.length} failed</span>{/if}
  </span>
  <span class="spacer"></span>
  {#if failed.length}
    <button class="btn" onclick={() => act(() => api.download({ chapters: failed.map((i) => i.chapter_id) }))}>Retry failed</button>
    <button class="btn" onclick={() => act(() => api.dequeue())}>Clear failed</button>
  {/if}
  {#if queue.items.length}
    <button class={["btn", { primary: queue.paused }]} onclick={() => act(() => api.pauseDownloads(!queue.paused))}>
      <Icon name={queue.paused ? "play" : "pause"} size={16} />{queue.paused ? "Resume" : "Pause"}
    </button>
  {/if}
</header>
{#if note}<p class="note" role="status">{note}</p>{/if}

{#if !queue.loaded}
  <div class="empty" aria-busy="true">Loading…</div>
{:else if !queue.items.length}
  <div class="empty">
    <h2>Nothing to download</h2>
    <p>On a series page, use the download button on a chapter, or select chapters and choose Download. Downloaded chapters are kept in the library folder and read without the source.</p>
  </div>
{:else}
  {#if queue.paused}<p class="paused label">Paused · nothing downloads until you resume</p>{/if}
  {#each groups as g (g.key)}
    <section class="group">
      <div class="ghead">
        <a class="gtitle" href="/series/{g.series_id}">{g.title}</a>
        <span class="label">{g.items.length}</span>
        <span class="spacer"></span>
        <button class="btn icon sm" title="Move this series to the top" aria-label="Move {g.title} to the top" onclick={() => act(() => api.moveDownload(g.items[0].chapter_id, true, true))}><Icon name="top" size={16} /></button>
        <button class="btn icon sm" title="Move this series to the bottom" aria-label="Move {g.title} to the bottom" onclick={() => act(() => api.moveDownload(g.items[0].chapter_id, false, true))}><Icon name="bottom" size={16} /></button>
        <button class="btn icon sm" title="Take this series out of the queue" aria-label="Take {g.title} out of the queue" onclick={() => act(() => api.dequeue(g.items.map((i) => i.chapter_id)))}><Icon name="close" size={16} /></button>
      </div>
      <ul>
        {#each g.items as it (it.chapter_id)}
          <li class={it.state}>
            <div class="text">
              <span class="name">{it.chapter_name}</span>
              {#if it.state === "error"}<span class="mono err">{it.error}</span>{/if}
              {#if it.state === "downloading"}
                <span class="bar" role="progressbar" aria-label="Pages downloaded" aria-valuemin="0" aria-valuemax={it.total ?? 0} aria-valuenow={it.done ?? 0}>
                  <span style:width="{it.total ? ((it.done ?? 0) / it.total) * 100 : 0}%"></span>
                </span>
              {/if}
            </div>
            <span class="label st">{stateText(it)}</span>
            <span class="acts">
              <button class="btn icon sm" title="Move to the top" aria-label="Move {it.chapter_name} to the top" onclick={() => act(() => api.moveDownload(it.chapter_id, true))}><Icon name="top" size={16} /></button>
              <button class="btn icon sm" title="Move to the bottom" aria-label="Move {it.chapter_name} to the bottom" onclick={() => act(() => api.moveDownload(it.chapter_id, false))}><Icon name="bottom" size={16} /></button>
              <button class="btn icon sm" title={it.state === "downloading" ? "Stop and take it out of the queue" : "Take it out of the queue"} aria-label="Take {it.chapter_name} out of the queue" onclick={() => act(() => api.dequeue([it.chapter_id]))}><Icon name="close" size={16} /></button>
            </span>
          </li>
        {/each}
      </ul>
    </section>
  {/each}
{/if}

<style>
  .top {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 12px;
    padding: 22px 28px 14px;
    border-bottom: 1px solid var(--rule);
  }
  h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
  }
  .count {
    color: var(--muted);
  }
  .warn,
  .err {
    color: var(--warn);
  }
  .spacer {
    flex: 1;
  }
  .note,
  .paused {
    margin: 0;
    padding: 10px 28px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .paused {
    color: var(--muted);
  }
  .group {
    border-bottom: 1px solid var(--rule);
  }
  /* A long line is hard to follow from a chapter's name to its buttons. */
  .group,
  .paused,
  .note {
    max-width: 1000px;
  }
  .ghead {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 28px 6px;
  }
  .gtitle {
    min-width: 0;
    font-weight: 600;
    font-size: 14px;
    color: var(--ink);
    text-decoration: none;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .gtitle:hover {
    text-decoration: underline;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 0 6px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 7px 28px;
  }
  li:hover {
    background: var(--hover);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .name {
    font-size: 14px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .err {
    font-size: 11px;
    overflow-wrap: anywhere;
  }
  .bar {
    display: block;
    height: 3px;
    background: var(--rule-soft);
    border-radius: 2px;
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 0.2s;
  }
  .st {
    min-width: 64px;
    text-align: right;
    color: var(--muted);
  }
  li.downloading .st {
    color: var(--accent);
  }
  li.error .st {
    color: var(--warn);
  }
  .acts {
    display: flex;
    gap: 2px;
  }
  .sm {
    width: 30px;
    height: 30px;
    padding: 0;
    justify-content: center;
  }
  /* Touch screens have no hover: the buttons stay; on mice they show with the row. */
  @media (hover: hover) {
    li .acts,
    .ghead .sm {
      opacity: 0;
    }
    li:hover .acts,
    li:focus-within .acts,
    .ghead:hover .sm,
    .ghead:focus-within .sm {
      opacity: 1;
    }
  }
  @media (max-width: 760px) {
    .top,
    .ghead,
    li,
    .note,
    .paused {
      padding-left: 16px;
      padding-right: 16px;
    }
    .st {
      min-width: 0;
    }
  }
</style>
