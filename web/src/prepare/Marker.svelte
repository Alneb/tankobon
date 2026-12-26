<script>
  // Marks which pages begin a chapter: every page small, a click marks it. Suggestions come from the pages themselves
  // and from a contents page; none is applied by itself.
  import { onMount, untrack } from "svelte";
  import { api } from "../lib/api.js";
  import { base } from "../lib/base.js";
  import Icon from "../lib/Icon.svelte";
  import { add, edit, every, fromContents, marksOf, numberFrom, rows, shifted, toggle } from "./model.js";

  /** @typedef {import("./model.js").Mark} Mark */
  /** @type {{ volume: import("./model.js").Volume, path: string, titles: Record<string, string>, onsave: (marks: Mark[]) => void, onclose: () => void }} */
  let { volume, path, titles, onsave, onclose } = $props();
  const count = $derived(volume.pages.length);

  // Opened anew for each volume, so its marks are read once.
  let marks = $state.raw(untrack(() => marksOf(volume, titles)));
  /** @type {Mark[][]} */
  let undo = $state.raw([]);
  /** The page shown large. @type {number|null} */
  let large = $state(null);
  /** @type {{ suggestions: { index: number, score: number, reason: string }[], blank: number[], contents: Contents|null, note: string|null }|null} */
  let found = $state(null);
  /** @typedef {{ page: number, offset: number, entries: import("./model.js").Entry[], rejected: string[] }} Contents */
  /** @type {Contents|null} */
  let contents = $state(null);
  let busy = $state("");
  let said = $state("");
  let step = $state(20);
  /** @type {HTMLDialogElement|undefined} */
  let dlg = $state();
  /** @type {HTMLElement|undefined} */
  let grid = $state();
  let closed = false;

  onMount(() => {
    dlg?.showModal();
    return () => (closed = true);
  });

  const list = $derived(rows(marks));
  /** Page → the chapter that starts there. */
  const starts = $derived(new Map(list.map((r) => [r.page, r])));
  const hints = $derived(new Map(found?.suggestions.map((s) => [s.index, s]) ?? []));
  const free = $derived((found?.suggestions ?? []).filter((s) => !starts.has(s.index)));
  const lines = $derived(contents ? shifted(contents.entries, contents.offset, count) : []);
  const fits = $derived(lines.filter((e) => e.index !== null).length);

  /** @param {Mark[]} next */
  function set(next) {
    undo = [...undo, marks].slice(-50);
    marks = next;
  }
  /** @param {number} page @param {number} w */
  const src = (page, w) => `${base}/api/prepare/page?path=${encodeURIComponent(path)}&id=${encodeURIComponent(volume.pages[page])}&w=${w}`;
  /** @param {number} page */
  const show = (page) => grid?.querySelector(`[data-page="${page}"]`)?.scrollIntoView({ block: "center" });

  /** @param {string} what @param {() => Promise<void>} f */
  async function run(what, f) {
    busy = what;
    said = "";
    try {
      await f();
    } catch (e) {
      said = /** @type {Error} */ (e).message;
    } finally {
      busy = "";
    }
  }
  const analyse = () =>
    run("Looking at every page…", async () => {
      let r = await api.prepareAsk("analysis", { path, refresh: found !== null });
      while (r.pending && !closed) {
        await new Promise((ok) => setTimeout(ok, 1500));
        if (!closed) r = await api.prepareAsk("analysis", { path });
      }
      if (closed) return;
      found = r.analysis;
      contents ??= r.analysis.contents;
      said = r.analysis.suggestions.length ? "" : "No page looks like the start of a chapter.";
      if (r.analysis.note) said = `${said} ${r.analysis.note}`.trim();
    });
  /** @param {number} page */
  const read = (page) =>
    run("Reading the page…", async () => {
      contents = await api.prepareAsk("contents", { path, id: volume.pages[page], signs: found?.suggestions.map((s) => s.index) ?? [] });
      large = null;
      if (!contents?.entries.length) {
        said = "No list of chapters was recognised on that page.";
        contents = null;
      }
    });
  /** The marks as they are saved: every number written out. */
  function save() {
    onsave(list.filter((r) => !r.front).map((r) => ({ page: r.page, num: r.key, title: r.title })));
  }
  function leave() {
    if (undo.length && !confirm("Leave without keeping these marks?")) return;
    onclose();
  }
  /** @param {KeyboardEvent} e */
  function keys(e) {
    if (large === null || /** @type {HTMLElement} */ (e.target).matches("input")) return;
    if (e.key === "ArrowLeft") large = Math.max(0, large - 1);
    else if (e.key === "ArrowRight") large = Math.min(count - 1, large + 1);
    else if (e.key === "Enter" || e.key === " ") set(toggle(marks, large));
    else return;
    e.preventDefault();
  }
</script>

<svelte:window onkeydown={keys} />
<dialog bind:this={dlg} aria-label="Mark chapters" oncancel={(e) => { e.preventDefault(); if (large !== null) large = null; else leave(); }}>
  <header>
    <div class="head">
      <h2>{volume.name}</h2>
      <span class="hint">{count} pages · {list.length} chapters. Click a page to mark it as the start of a chapter.</span>
    </div>
    <button class="btn" onclick={() => { marks = /** @type {Mark[]} */ (undo.at(-1)); undo = undo.slice(0, -1); }} disabled={!undo.length}>Undo</button>
    <button class="btn" onclick={leave}>Cancel</button>
    <button class="btn primary" onclick={save}>Keep these chapters</button>
  </header>
  <div class="cols">
    <div class="pages" bind:this={grid}>
      {#each volume.pages as id, i (id)}
        {const at = $derived(starts.get(i))}
        {const hint = $derived(hints.get(i))}
        <div class={["page", { start: at && !at.front, hint: hint && !at }]} data-page={i}>
          <button class="thumb" onclick={() => set(toggle(marks, i))} aria-pressed={!!at && !at.front} aria-label="Page {i + 1}{at ? `, chapter ${at.key} starts here` : ''}" title={hint ? `Suggested: ${hint.reason}` : undefined}>
            <img src={src(i, 180)} alt="" loading="lazy" decoding="async" />
          </button>
          <span class="under mono">{i + 1}{#if at}<b>ch. {at.key}</b>{:else if hint}<i>start?</i>{/if}</span>
          <button class="zoom" onclick={() => (large = i)} aria-label="Show page {i + 1} large"><Icon name="expand" size={14} /></button>
        </div>
      {/each}
    </div>
    <aside>
      {#if busy || said}<p class="said" role="status">{busy || said}</p>{/if}
      <section>
        <h3>Suggestions</h3>
        {#if !found}
          <p class="hint">Looks for contents pages, blank pages and title pages. A large volume takes a few minutes.</p>
          <button class="btn" onclick={analyse} disabled={!!busy}>Look at the pages</button>
        {:else if free.length}
          <ul>
            {#each free as s (s.index)}
              <li><button class="link" onclick={() => show(s.index)}>Page {s.index + 1}</button><span class="hint">{s.reason}</span><button class="btn small" onclick={() => set(toggle(marks, s.index))}>Mark</button></li>
            {/each}
          </ul>
          <button class="btn" onclick={() => set(add(marks, free.map((s) => s.index)))}>Mark all {free.length}</button>
        {:else}
          <p class="hint">Nothing left to suggest.</p>
        {/if}
      </section>
      {#if contents}
        <section>
          <h3>Contents, from page {contents.page + 1}</h3>
          <label class="row">Pages before page 1 <input class="input" type="number" bind:value={contents.offset} /></label>
          <p class="hint">Printed page 1 is page {contents.offset + 1} here. Change it until each chapter opens on its first page.</p>
          <ul>
            {#each lines as e, i (i)}
              <li><span class="mono n">{e.num ?? "·"}</span><span class="grow">{e.title}</span>{#if e.index !== null}{const page = $derived(e.index)}<button class="link" onclick={() => (large = page)}>Page {page + 1}</button>{:else}<span class="hint">not in this volume</span>{/if}</li>
            {/each}
          </ul>
          {#if contents.rejected.length}
            <details><summary>{contents.rejected.length} lines were not understood</summary>{#each contents.rejected as r, i (i)}<p class="hint mono">{r}</p>{/each}</details>
          {/if}
          <button class="btn" onclick={() => set(fromContents(lines))} disabled={!fits}>Use these {fits} chapters</button>
        </section>
      {/if}
      <section>
        <h3>Chapters</h3>
        <ul>
          {#each list as r (r.page)}
            <li class="chapter">
              <input class="input num mono" value={r.key} placeholder={r.key} disabled={r.front || !marks.length} onchange={(e) => set(edit(marks, r.page, { num: e.currentTarget.value }))} aria-label="Number of the chapter on page {r.page + 1}" />
              <input class="input grow" value={r.title} placeholder="No title" disabled={r.front || !marks.length} onchange={(e) => set(edit(marks, r.page, { title: e.currentTarget.value }))} aria-label="Title of the chapter on page {r.page + 1}" />
              <button class="link" onclick={() => show(r.page)}>Page {r.page + 1}</button>
              {#if !r.front && marks.length}<button class="x" onclick={() => set(toggle(marks, r.page))} aria-label="Remove the chapter on page {r.page + 1}"><Icon name="close" size={14} /></button>{/if}
            </li>
          {/each}
        </ul>
        <label class="row">Number from <input class="input" type="number" min="0" value={list.find((r) => !r.front)?.key.split(".")[0]} onchange={(e) => set(numberFrom(marks, Number(e.currentTarget.value)))} disabled={!marks.length} /></label>
        <div class="row">
          <label class="row">Every <input class="input" type="number" min="2" bind:value={step} /> pages</label>
          <button class="btn small" onclick={() => set(every(step, count))} disabled={!(step >= 2)}>Mark</button>
        </div>
      </section>
    </aside>
  </div>
  {#if large !== null}
    {const at = $derived(starts.get(large))}
    <div class="large" role="group" aria-label="Page {large + 1}">
      <img src={src(large, 1400)} alt="Page {large + 1}" />
      <div class="bar">
        <button class="btn icon" onclick={() => (large = Math.max(0, (large ?? 0) - 1))} disabled={large === 0} aria-label="Previous page"><Icon name="back" /></button>
        <span class="mono">{large + 1} / {count}</span>
        <button class="btn icon" onclick={() => (large = Math.min(count - 1, (large ?? 0) + 1))} disabled={large === count - 1} aria-label="Next page"><Icon name="next" /></button>
        <button class={["btn", { primary: !(at && !at.front) }]} onclick={() => set(toggle(marks, large ?? 0))}>{at && !at.front ? `Not a start (ch. ${at.key})` : "A chapter starts here"}</button>
        <button class="btn" onclick={() => read(large ?? 0)} disabled={!!busy}>This is the contents page</button>
        <button class="btn" onclick={() => (large = null)}>Close</button>
      </div>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: 100vw;
    height: 100dvh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background: var(--panel);
    color: var(--text);
  }
  dialog[open] {
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 12px 20px;
    border-bottom: 1px solid var(--rule);
  }
  .head {
    flex: 1 1 260px;
    min-width: 0;
  }
  h2,
  h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .hint {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
  }
  .cols {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 1fr 380px;
  }
  .pages {
    overflow-y: auto;
    padding: 16px 20px;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
    align-content: start;
    gap: 14px 10px;
    background: var(--page);
  }
  .page {
    position: relative;
  }
  .thumb {
    display: block;
    width: 100%;
    padding: 0;
    aspect-ratio: 5 / 7;
    background: var(--panel);
    border: 0;
    outline: 1px solid var(--rule-soft);
    cursor: pointer;
  }
  .thumb:focus-visible,
  .start .thumb {
    outline: 3px solid var(--accent);
  }
  .hint .thumb {
    outline: 2px dashed var(--warn);
  }
  .thumb img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .under {
    display: flex;
    justify-content: space-between;
    gap: 6px;
    padding-top: 5px;
    font-size: 12px;
    color: var(--muted);
  }
  .under b {
    color: var(--accent);
  }
  .under i {
    font-style: normal;
    color: var(--warn);
  }
  .zoom {
    position: absolute;
    top: 4px;
    right: 4px;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    background: var(--panel);
    color: var(--text);
    cursor: pointer;
  }
  aside {
    overflow-y: auto;
    border-left: 1px solid var(--rule-soft);
  }
  .said {
    margin: 0;
    padding: 12px 16px;
    font-size: 14px;
    border-bottom: 1px solid var(--rule-soft);
    color: var(--warn);
  }
  section {
    display: grid;
    gap: 8px;
    justify-items: start;
    padding: 14px 16px;
    border-bottom: 1px solid var(--rule-soft);
  }
  ul {
    list-style: none;
    width: 100%;
    margin: 0;
    padding: 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 0;
    font-size: 14px;
  }
  li .hint,
  .grow {
    flex: 1;
    min-width: 0;
  }
  .n {
    min-width: 28px;
    text-align: right;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
  }
  .input {
    min-width: 0;
    height: 32px;
    padding: 0 8px;
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    background: var(--panel);
    font-size: 14px;
  }
  .row .input {
    width: 76px;
  }
  .num {
    width: 62px;
  }
  .small {
    min-height: 30px;
    padding: 4px 10px;
    font-size: 13px;
  }
  .link {
    padding: 4px 0;
    border: 0;
    background: none;
    color: var(--accent);
    font-size: 13px;
    white-space: nowrap;
    text-decoration: underline;
    cursor: pointer;
  }
  .x {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border: 0;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }
  summary {
    cursor: pointer;
    font-size: 13px;
    color: var(--muted);
  }
  .large {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    background: var(--page);
  }
  .large img {
    flex: 1;
    min-height: 0;
    width: 100%;
    object-fit: contain;
  }
  .large .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 10px;
    background: var(--panel);
    border-top: 1px solid var(--rule);
  }
  @media (max-width: 860px) {
    .cols {
      grid-template-columns: 1fr;
      grid-template-rows: 3fr 2fr;
    }
    .pages {
      padding: 12px;
      grid-template-columns: repeat(auto-fill, minmax(92px, 1fr));
    }
    aside {
      border-left: 0;
      border-top: 1px solid var(--rule);
    }
  }
</style>
