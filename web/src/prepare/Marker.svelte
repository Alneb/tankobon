<script>
  // Marks which pages begin a chapter, on the pages themselves: one large at a time, or all of them small. Suggestions
  // come from the pages and from a contents page; none is applied by itself.
  import { onMount, tick, untrack } from "svelte";
  import { api } from "../lib/api.js";
  import { base } from "../lib/base.js";
  import Icon from "../lib/Icon.svelte";
  import { add, between, copied, edit, every, fit, fromContents, key, marksOf, merged, move, numberFrom, rescued, rows, shifted, split, toggle, toggleExtra } from "./model.js";

  /** @typedef {import("./model.js").Mark} Mark */
  /** @typedef {import("./model.js").Breaks} Breaks */
  /** @typedef {import("./model.js").Analysis} Analysis */
  /** @typedef {import("./model.js").Contents} Contents */
  /**
   * `online` holds the titles found for each number, `others` the volumes whose marks can be copied, `after` the last
   * chapter of the volume before.
   * @type {{ volume: import("./model.js").Volume, path: string, breaks: Breaks|undefined, titles: Record<string, string>,
   *   online: Record<string, string>, others: { name: string, breaks: Breaks }[], after: number|null, analysis: Analysis|undefined,
   *   onanalysis: (a: Analysis) => void, onsave: (marks: Mark[]) => void, onclose: () => void }}
   */
  let { volume, path, breaks, titles, online, others, after, analysis, onanalysis, onsave, onclose } = $props();
  const count = $derived(volume.pages.length);

  // Opened anew for each volume, so its marks are read once.
  let marks = $state.raw(untrack(() => marksOf(volume, breaks, titles)));
  /** @type {Mark[][]} */
  let undo = $state.raw([]);
  /** @type {"reader"|"grid"} */
  let view = $state("reader");
  /** The page shown: at first the contents page, to compare it with what was read from it. */
  let at = $state(untrack(() => (breaks ? 0 : (analysis?.contents?.page ?? 0))));
  /** The page whose picture has arrived. */
  let shown = $state(-1);
  /** The contents page as corrected here. @type {Contents|null} */
  let contents = $state.raw(untrack(() => analysis?.contents ?? null));
  /** @type {"chapters"|"contents"|"suggestions"} */
  let tab = $state(untrack(() => (analysis?.contents && !breaks ? "contents" : "chapters")));
  /** An offset typed by hand; without one it follows the marks. @type {number|null} */
  let typed = $state(null);
  let busy = $state("");
  let said = $state("");
  let step = $state(20);
  let parts = $state(8);
  /** @type {HTMLDialogElement|undefined} */
  let dlg = $state();
  /** @type {HTMLElement|undefined} */
  let grid = $state();
  /** @type {HTMLElement|undefined} */
  let stage = $state();
  /** @type {HTMLElement|undefined} */
  let chapters = $state();
  let closed = false;

  onMount(() => {
    dlg?.showModal();
    stage?.focus();
    return () => (closed = true);
  });

  const list = $derived(rows(marks));
  /** Page → the chapter that starts there. */
  const starts = $derived(new Map(list.map((r) => [r.page, r])));
  const marked = $derived(new Set(marks.map((m) => m.page)));
  const hints = $derived(new Map(analysis?.suggestions.map((s) => [s.index, s]) ?? []));
  const firstKey = $derived(list.find((r) => !r.front)?.key.split(".")[0]);
  const free = $derived((analysis?.suggestions ?? []).filter((s) => !marked.has(s.index)));
  const twice = $derived(new Set(list.map((r) => r.key).filter((k, i, all) => all.indexOf(k) !== i)));
  const here = $derived(list.findLast((r) => r.page <= at));
  const fitted = $derived(contents ? fit(contents.entries, marks, contents.offset) : null);
  const offset = $derived(typed ?? fitted?.offset ?? contents?.offset ?? 0);
  const lines = $derived(contents ? shifted(contents.entries, offset, count) : []);
  const usable = $derived(lines.filter((e) => e.index !== null).length);
  const nameable = $derived(list.filter((r) => !r.front && !r.title.trim() && online[r.key]));

  /** @param {Mark[]} next */
  function set(next) {
    if (next === marks) return;
    undo = [...undo, marks].slice(-50);
    marks = next;
  }
  /** @param {number} page @param {number} w */
  const src = (page, w) => `${base}/api/prepare/page?path=${encodeURIComponent(path)}&id=${encodeURIComponent(volume.pages[page])}&w=${w}`;
  /** @param {number} page */
  async function show(page) {
    at = Math.max(0, Math.min(count - 1, page));
    await tick();
    chapters?.querySelector(".now")?.scrollIntoView({ block: "nearest" });
    if (view === "grid") {
      grid?.querySelector(`[data-page="${at}"]`)?.scrollIntoView({ block: "center" });
    }
  }
  /** A click leaves the keys working on the page, not on the button. @param {MouseEvent} e @param {() => void} f */
  function press(e, f) {
    f();
    if (e.detail) stage?.focus();
  }
  function nextHint() {
    const next = free.find((s) => s.index > at) ?? free[0];
    if (next) show(next.index);
  }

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
      const a = await api.analyse(path, analysis !== undefined, () => closed);
      if (!a) return;
      onanalysis(a);
      if (!contents && a.contents) {
        contents = a.contents;
        tab = "contents";
      }
      said = [a.suggestions.length ? "" : "No page looks like the start of a chapter.", a.note ?? ""].join(" ").trim();
    });
  /** @param {number} page */
  const read = (page) =>
    run("Reading the page…", async () => {
      const c = await api.prepareAsk("contents", { path, id: volume.pages[page], signs: analysis?.suggestions.map((s) => s.index) ?? [] });
      if (!c.entries.length && !c.rejected.length) {
        said = "No list of chapters was recognised on that page.";
        return;
      }
      contents = c;
      typed = null;
      tab = "contents";
    });
  /** @param {number} i @param {Partial<import("./model.js").Entry>|null} change null takes the line out */
  function line(i, change) {
    if (!contents) return;
    contents = { ...contents, entries: change ? contents.entries.map((e, k) => (k === i ? { ...e, ...change } : e)) : contents.entries.filter((_, k) => k !== i) };
  }
  /** @param {string} s */
  const count1 = (s) => (/^\d+$/.test(s.trim()) ? Number(s) : null);
  /** @param {string|null} from a line that was not understood, or null for an empty one */
  function addLine(from) {
    if (!contents) return;
    contents = { ...contents, entries: [...contents.entries, rescued(from ?? "")], rejected: contents.rejected.filter((r) => r !== from) };
  }
  /** @param {import("./model.js").Row} r @param {HTMLInputElement} input */
  function renumber(r, input) {
    const v = input.value.trim();
    if (v && key(v) === null) said = `“${v}” is no chapter number.`;
    else set(edit(marks, r.page, { num: v }));
    input.value = rows(marks).find((x) => x.page === r.page)?.key ?? r.key;
  }
  /** @param {import("./model.js").Row} r @param {HTMLInputElement} input */
  function moveTo(r, input) {
    const next = move(marks, r.page, Number(input.value) - 1, count);
    if (next === marks) {
      if (Number(input.value) - 1 !== r.page) said = "Another chapter starts there, or there is no such page.";
      input.value = String(r.page + 1);
    } else set(next);
  }
  /** @param {import("./model.js").Row} r */
  function insert(r) {
    const page = between(marks, r.page, count);
    if (page === null) return;
    set(toggle(marks, page));
    show(page);
  }
  /** @param {Mark[]} next */
  function useContents(next) {
    set(next);
    tab = "chapters";
  }
  /** The marks as they are saved, titles included. */
  const save = () => (marks.length || undo.length ? onsave(marks.length ? marks : toggle([], 0)) : onclose());
  function leave() {
    if (undo.length && !confirm("Leave without keeping these marks?")) return;
    onclose();
  }
  /** @param {KeyboardEvent} e */
  function keys(e) {
    const on = /** @type {HTMLElement} */ (e.target);
    if (e.ctrlKey || e.metaKey || e.altKey || on.matches("input, select, textarea")) return;
    if (e.key === "g") view = "grid";
    else if (e.key === "r") view = "reader";
    else if (e.key === "n") nextHint();
    else if (view === "grid") return;
    else if (e.key === "ArrowLeft") show(at - 1);
    else if (e.key === "ArrowRight") show(at + 1);
    else if (e.key === "c") {
      if (!busy) read(at);
    } else if ((e.key === "Enter" || e.key === " ") && !on.closest("button, summary")) {
      if (!e.repeat) set(toggle(marks, at));
    } else return;
    e.preventDefault();
  }
</script>

<svelte:window onkeydown={keys} />
<dialog bind:this={dlg} aria-label="Mark chapters" oncancel={(e) => { e.preventDefault(); leave(); }}>
  <header>
    <div class="head">
      <h2>{volume.name}</h2>
      <span class="hint">{count} pages · {list.length} {list.length === 1 ? "chapter" : "chapters"}</span>
    </div>
    <div class="views" role="group" aria-label="Pages shown">
      <button class="btn" aria-pressed={view === "reader"} onclick={() => (view = "reader")}>One page</button>
      <button class="btn" aria-pressed={view === "grid"} onclick={() => { view = "grid"; show(at); }}>All pages</button>
    </div>
    <button class="btn undo" onclick={() => { marks = /** @type {Mark[]} */ (undo.at(-1)); undo = undo.slice(0, -1); }} disabled={!undo.length}>Undo</button>
    <span class="ends">
      <button class="btn" onclick={leave}>Cancel</button>
      <button class="btn primary" onclick={save} disabled={twice.size > 0} title={twice.size ? "Two chapters have the same number" : undefined}><span class="more">Keep these chapters</span><span class="less">Keep</span></button>
    </span>
  </header>
  <div class="cols">
    {#if view === "reader"}
      <div class="reader">
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div class="stage" bind:this={stage} tabindex="0" role="group" aria-label="Page {at + 1} of {count}">
          {#if shown !== at}<p class="loading" role="status">Loading page {at + 1}…</p>{/if}
          {#key at}<img src={src(at, 1400)} alt="Page {at + 1}" onload={() => (shown = at)} />{/key}
          {#if at + 1 < count}<img class="ahead" src={src(at + 1, 1400)} alt="" />{/if}
        </div>
        <div class="bar">
          <span class="is" role="status">
            {#if marked.has(at)}<b>Chapter {here?.key} starts here</b>
            {:else if hints.has(at)}<i>May be a start: {hints.get(at)?.reason}</i>
            {:else if here?.front}Before the first chapter: Extras
            {:else}In chapter {here?.key}{/if}
            {#if contents?.page === at} · contents page{/if}
          </span>
          <button class="btn icon" onclick={(e) => press(e, () => show(at - 1))} disabled={at === 0} aria-label="Previous page"><Icon name="back" /></button>
          <label class="mono"><input class="input pageno" type="number" min="1" max={count} value={at + 1} onchange={(e) => show(Number(e.currentTarget.value) - 1)} aria-label="Page" /> / {count}</label>
          <button class="btn icon" onclick={(e) => press(e, () => show(at + 1))} disabled={at === count - 1} aria-label="Next page"><Icon name="next" /></button>
          <button class={["btn mark", { primary: !marked.has(at) }]} onclick={(e) => press(e, () => set(toggle(marks, at)))}>{marked.has(at) ? "Not a start" : "A chapter starts here"} <kbd>space</kbd></button>
          <button class="btn" onclick={(e) => press(e, nextHint)} disabled={!free.length}>Next suggestion <kbd>n</kbd></button>
          <button class="btn" onclick={(e) => press(e, () => read(at))} disabled={!!busy} title="Read the list of chapters off this page">Contents page <kbd>c</kbd></button>
        </div>
      </div>
    {:else}
      <div class="pages" bind:this={grid}>
        {#each volume.pages as id, i (id)}
          {const r = $derived(starts.get(i))}
          {const hint = $derived(hints.get(i))}
          <div class={["page", { start: marked.has(i), hint: hint && !marked.has(i) }]} data-page={i}>
            <button class="thumb" onclick={() => set(toggle(marks, i))} aria-pressed={marked.has(i)} aria-label="Page {i + 1}{r ? `, chapter ${r.key} starts here` : ''}" title={hint ? `Suggested: ${hint.reason}` : undefined}>
              <img src={src(i, 180)} alt="" loading="lazy" decoding="async" />
            </button>
            <span class="under mono">{i + 1}{#if contents?.page === i}<i>contents</i>{:else if r?.front}<em>extras</em>{:else if r}<b>ch. {r.key}</b>{:else if hint}<i>start?</i>{/if}</span>
            <button class="zoom" onclick={() => { at = i; view = "reader"; }} aria-label="Show page {i + 1} large"><Icon name="expand" size={14} /></button>
          </div>
        {/each}
      </div>
    {/if}
    <aside>
      {#if busy || said}<p class="said" role="status">{busy || said}</p>{/if}
      <div class="tabs" role="tablist">
        {#each /** @type {const} */ ([["chapters", "Chapters", list.length], ["contents", "Contents page", lines.length], ["suggestions", "Suggestions", free.length]]) as [id, name, n] (id)}
          <button role="tab" aria-selected={tab === id} aria-controls="t-{id}" onclick={() => (tab = id)}>{name}{#if n}<span class="mono">{n}</span>{/if}</button>
        {/each}
      </div>
      {#if tab === "chapters"}
      <section id="t-chapters" role="tabpanel" bind:this={chapters}>
        {#if twice.size}<p class="hint bad">Used twice: {[...twice].join(", ")}</p>{/if}
        <ul>
          {#each list as r (r.page)}
            {const real = $derived(marked.has(r.page))}
            <li class={["chapter", { now: here?.page === r.page }]}>
              <input class={["input n mono", { double: twice.has(r.key) }]} value={r.key} disabled={!real} onchange={(e) => renumber(r, e.currentTarget)} inputmode="decimal" aria-label="Number of the chapter on page {r.page + 1}" />
              <input class="input grow" value={r.title} placeholder={online[r.key] ?? "No title"} disabled={!real} onchange={(e) => set(edit(marks, r.page, { title: e.currentTarget.value }))} aria-label="Title of the chapter on page {r.page + 1}" />
              <span class="p"><button class="link" onclick={() => show(r.page)} aria-label="Show page {r.page + 1}">page</button><input class="input n mono" value={r.page + 1} disabled={!real} onchange={(e) => moveTo(r, e.currentTarget)} inputmode="numeric" aria-label="Page where chapter {r.key} starts" /></span>
              <span class="acts">{#if real}
                <button class="x word" onclick={() => set(toggleExtra(marks, r.page))} aria-pressed={r.key.includes(".")} aria-label="Chapter {r.key} is an extra" title="A bonus chapter, numbered between its neighbours">extra</button>
                <button class="x" onclick={() => insert(r)} disabled={between(marks, r.page, count) === null} aria-label="Insert a chapter after {r.key}" title="Insert a chapter after this one">+</button>
                <button class="x" onclick={() => set(toggle(marks, r.page))} aria-label="Remove the chapter on page {r.page + 1}"><Icon name="close" size={14} /></button>
              {/if}</span>
            </li>
          {/each}
        </ul>
        {#if nameable.length}<button class="btn small" onclick={() => set(marks.map((m) => { const r = starts.get(m.page); return r && !m.title.trim() && online[r.key] ? { ...m, title: online[r.key] } : m; }))}>Use {nameable.length === 1 ? "the title" : `${nameable.length} titles`} found online</button>{/if}
        <div class="row">
          <label class="row">Number from <input class="input" type="number" min="0" value={firstKey} onchange={(e) => set(numberFrom(marks, Number(e.currentTarget.value)))} disabled={!marks.length} /></label>
          {#if after !== null && marks.length && firstKey !== String(after + 1)}<button class="btn small" onclick={() => set(numberFrom(marks, after + 1))}>Go on from the volume before: {after + 1}</button>{/if}
        </div>
        <details>
          <summary>Replace all marks</summary>
          <div class="row"><label class="row">Every <input class="input" type="number" min="2" bind:value={step} /> pages</label><button class="btn small" onclick={() => set(every(step, count))} disabled={!(step >= 2)}>Mark</button></div>
          <div class="row"><label class="row">Into <input class="input" type="number" min="1" bind:value={parts} /> equal chapters</label><button class="btn small" onclick={() => set(split(parts, count))} disabled={!(parts >= 1)}>Mark</button></div>
          {#each others as o (o.name)}
            <div class="row"><span class="grow hint">As in {o.name} ({o.breaks.starts.length})</span><button class="btn small" onclick={() => set(copied(marks, o.breaks, count))}>Copy</button></div>
          {/each}
          <button class="btn small" onclick={() => set([])} disabled={!marks.length}>Remove all marks</button>
        </details>
      </section>
      {:else if tab === "contents"}
      <section id="t-contents" role="tabpanel">
        {#if contents}
          <p class="hint">Read from <button class="link" onclick={() => show(contents?.page ?? 0)}>page {contents.page + 1}</button>. Correct what was misread.</p>
          <label class="row">Pages before page 1 <input class="input" type="number" value={offset} onchange={(e) => (typed = Math.round(Number(e.currentTarget.value)))} /></label>
          <p class="hint">
            {#if typed !== null}Set by hand. <button class="link" onclick={() => (typed = null)}>Follow my marks</button>
            {:else if fitted}Fits {fitted.hits} of your marks, and follows them.
            {:else}A guess. Mark two chapters and it follows them.{/if}
          </p>
          <ul class="toc">
            {#each lines as e, i (i)}
              <li>
                <input class="input n mono" value={e.num ?? ""} placeholder="–" onchange={(x) => line(i, { num: count1(x.currentTarget.value) })} inputmode="numeric" aria-label="Chapter number, line {i + 1}" />
                <input class="input grow" value={e.title} placeholder="No title" onchange={(x) => line(i, { title: x.currentTarget.value })} aria-label="Title, line {i + 1}" />
                <input class="input n mono" value={e.printed ?? ""} placeholder="page" onchange={(x) => line(i, { printed: count1(x.currentTarget.value), index: null })} inputmode="numeric" aria-label="Printed page, line {i + 1}" />
                {#if e.index !== null}{const page = $derived(e.index)}<button class="link to" onclick={() => show(page)} aria-label="Show page {page + 1}">→ {page + 1}</button>{:else}<span class="to hint" title="Not in this volume">→ ?</span>{/if}
                <button class="x" onclick={() => line(i, null)} aria-label="Take out line {i + 1}"><Icon name="close" size={14} /></button>
              </li>
            {/each}
          </ul>
          {#if contents.rejected.length}
            <p class="hint">Not understood. Click a line to add and correct it:</p>
            <div class="lost">{#each contents.rejected as r, i (i)}<button class="btn small mono" onclick={() => addLine(r)}>{r}</button>{/each}</div>
          {/if}
          <div class="row">
            <button class="btn small primary" onclick={() => useContents(merged(marks, lines))} disabled={!usable}>Use these {usable} chapters</button>
            <button class="btn small" onclick={() => addLine(null)}>Add a line</button>
            <button class="btn small" onclick={() => (contents = null)}>Discard</button>
          </div>
          {#if marks.length}<p class="hint">Your other marks stay. <button class="link" onclick={() => useContents(fromContents(lines))} disabled={!usable}>Replace all my marks instead</button></p>{/if}
        {:else}
          <p class="hint">If the volume has a page that lists its chapters, show it and press “Contents page”. Its numbers, titles and pages are then read from it.</p>
        {/if}
      </section>
      {:else}
      <section id="t-suggestions" role="tabpanel">
        {#if !analysis}
          <p class="hint">Looks for contents pages, blank pages and title pages. A large volume takes a few minutes.</p>
          <button class="btn" onclick={analyse} disabled={!!busy}>Look at the pages</button>
        {:else}
          {#if free.length}
            <ul>
              {#each free as s (s.index)}
                <li><button class="link" onclick={() => show(s.index)}>Page {s.index + 1}</button><span class="hint">{s.reason}</span><button class="btn small" onclick={() => set(toggle(marks, s.index))}>Mark</button></li>
              {/each}
            </ul>
          {:else}
            <p class="hint">Nothing left to suggest.</p>
          {/if}
          <div class="row">
            {#if free.length}<button class="btn small" onclick={() => set(add(marks, free.map((s) => s.index)))}>Mark all {free.length}</button>{/if}
            <button class="btn small" onclick={analyse} disabled={!!busy}>Look again</button>
          </div>
        {/if}
      </section>
      {/if}
    </aside>
  </div>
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
  h2 {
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
    grid-template-columns: 1fr 470px;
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
  @media (hover: hover) {
    .page:not(:hover):not(:focus-within) .zoom {
      opacity: 0;
    }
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
    gap: 6px;
    padding: 4px 0;
    font-size: 14px;
  }
  li .hint,
  .grow {
    flex: 1;
    min-width: 0;
  }
  .n {
    width: 48px;
    padding: 0 6px;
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
  .x:disabled {
    opacity: 0.35;
  }
  .x {
    flex: none;
    display: grid;
    place-items: center;
    width: 24px;
    height: 28px;
    padding: 0;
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
  .btn {
    white-space: nowrap;
  }
  .ends {
    display: flex;
    gap: 8px;
  }
  .tabs {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    background: var(--panel);
    border-bottom: 1px solid var(--rule);
  }
  .tabs button {
    flex: 1 1 auto;
    padding: 12px 8px;
    border: 0;
    border-bottom: 3px solid transparent;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 14px;
    white-space: nowrap;
    cursor: pointer;
  }
  .tabs button[aria-selected="true"] {
    border-bottom-color: var(--accent);
    color: var(--text);
    font-weight: 600;
  }
  .less {
    display: none;
  }
  .tabs .mono {
    margin-left: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  .chapter {
    border-left: 3px solid transparent;
    padding-left: 6px;
    margin-left: -9px;
  }
  .chapter.now {
    border-left-color: var(--accent);
  }
  .word {
    width: auto !important;
    padding: 0 6px !important;
    font-size: 12px;
  }
  .acts {
    display: flex;
    align-items: center;
    flex: none;
    width: 92px;
  }
  .under em {
    font-style: normal;
  }
  .views {
    display: flex;
  }
  .views [aria-pressed="true"],
  .x[aria-pressed="true"] {
    background: var(--accent);
    color: var(--panel);
  }
  .reader {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--page);
  }
  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .stage:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .loading {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    margin: 0;
    color: var(--muted);
  }
  .stage img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .stage .ahead {
    visibility: hidden;
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 10px;
    background: var(--panel);
    border-top: 1px solid var(--rule);
  }
  .is {
    flex: 1 0 100%;
    text-align: center;
    font-size: 14px;
    color: var(--muted);
  }
  .is b {
    color: var(--accent);
  }
  .is i {
    font-style: normal;
    color: var(--warn);
  }
  kbd {
    font: 11px var(--mono);
    opacity: 0.65;
  }
  .pageno {
    width: 64px;
  }
  .toc .to {
    flex: none;
    min-width: 40px;
    text-align: right;
  }
  .lost {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .lost .btn {
    max-width: 100%;
    overflow-wrap: anywhere;
    white-space: normal;
    text-align: left;
  }
  .p {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  .double {
    border-color: var(--bad);
  }
  .hint.bad {
    color: var(--bad);
  }
  details .row {
    padding: 4px 0;
  }
  @media (max-width: 860px) {
    header {
      gap: 8px;
      padding: 8px 12px;
    }
    .head {
      flex: 1 1 0;
      order: 0;
    }
    .ends {
      order: 1;
    }
    .views {
      order: 2;
      flex: 1;
    }
    .undo {
      order: 3;
    }
    .more,
    kbd {
      display: none;
    }
    .less {
      display: inline;
    }
    header::after {
      content: "";
      order: 1;
      flex-basis: 100%;
    }
    .cols {
      grid-template-columns: 1fr;
      grid-template-rows: 3fr 2fr;
    }
    .pages {
      padding: 12px;
      grid-template-columns: repeat(auto-fill, minmax(92px, 1fr));
    }
    .bar {
      gap: 6px;
      padding: 8px;
    }
    .bar .btn:not(.icon) {
      flex: 1 1 auto;
      padding-inline: 8px;
    }
    .bar .mark {
      flex-basis: 140px;
    }
    .pageno {
      width: 52px;
    }
    aside {
      border-left: 0;
      border-top: 1px solid var(--rule);
    }
    .tabs button {
      padding: 10px 4px;
      font-size: 13px;
    }
    .chapter {
      flex-wrap: wrap;
      padding-bottom: 10px;
    }
    .chapter .grow {
      flex: 1 1 calc(100% - 70px);
    }
    .chapter .p {
      flex: 1;
      padding-left: 54px;
    }
    .chapter .acts {
      width: auto;
      gap: 10px;
    }
    .x {
      width: 36px;
      height: 36px;
    }
  }
</style>
