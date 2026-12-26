<script>
  // Prepare, step two: every chapter as it will be written, to be corrected before anything is.
  import { api } from "../lib/api.js";
  import Icon from "../lib/Icon.svelte";
  import { navigate } from "../lib/router.svelte.js";
  import Conversion from "../prepare/Conversion.svelte";
  import Marker from "../prepare/Marker.svelte";
  import Titles from "../prepare/Titles.svelte";
  import { fileName, join, key, loadConversion, loadWork, renumber, rows, saveConversion, saveWork, toBreaks, twice } from "../prepare/model.js";

  /** @type {{ path: string }} */
  let { path } = $props();

  // The screen is made anew for every path (App.svelte), so what is loaded here stays its own.
  // svelte-ignore state_referenced_locally
  let work = $state(loadWork(path));
  let conversion = $state(loadConversion());
  /** @type {{ series: string, volumes: import("../prepare/model.js").Volume[], formats: Record<string, number> }|null} */
  let scan = $state(null);
  /** @type {{ key: string, volume: number|null }[]} */
  let there = $state([]);
  let error = $state("");
  let busy = $state(false);
  /** @type {string|null} */
  let marking = $state(null);
  let titling = $state(false);
  let asked = 0;

  $effect(() => saveWork(path, $state.snapshot(work)));
  $effect(() => saveConversion($state.snapshot(conversion)));

  const look = () => ({ series: work.series || null, find: work.find, replace: work.replace, breaks: work.breaks });
  async function load() {
    const turn = ++asked;
    try {
      const r = await api.prepareAsk("scan", { path, options: look() });
      if (turn !== asked) return;
      scan = r.scan;
      there = r.there;
      // What is known from before fills what was not written here.
      for (const [k, t] of Object.entries(r.titles)) work.titles[k] ??= t;
      error = "";
    } catch (e) {
      if (turn === asked) error = /** @type {Error} */ (e).message;
    }
  }
  load();

  const HOW = /** @type {Record<string, string>} */ ({
    marked: "marked by hand",
    page_names: "chapter numbers in the page names",
    folders: "a folder for each chapter",
    folders_in_order: "a folder for each chapter, some without a number: check them",
    page_numbers: "page numbers that start again: check the chapter numbers",
    whole: "one chapter: nothing says where another begins",
  });
  const volumes = $derived(scan?.volumes ?? []);
  const doubles = $derived(twice(volumes, work.exclude));
  const out = (/** @type {string} */ v, /** @type {string} */ k) => !!work.exclude[v]?.includes(k);
  const has = (/** @type {number|null} */ volume, /** @type {string} */ k) => there.some((t) => t.key === k && t.volume === volume);
  const chosen = $derived(volumes.flatMap((v) => v.chapters.filter((c) => !out(v.name, c.key)).map((c) => ({ v, c }))));
  const made = $derived(chosen.filter(({ v, c }) => !has(v.number, c.key)).length);
  const keys = $derived([...new Set(chosen.map(({ c }) => c.key))]);
  const untitled = $derived(keys.filter((k) => !work.titles[k]?.trim()).length);
  const open = $derived(volumes.find((v) => v.name === marking));

  /** @param {string} volume @param {string} k @param {boolean} take */
  function choose(volume, k, take) {
    const l = (work.exclude[volume] ?? []).filter((x) => x !== k);
    if (!take) l.push(k);
    if (l.length) work.exclude[volume] = l;
    else delete work.exclude[volume];
  }
  /** @param {import("../prepare/model.js").Volume} v @param {boolean} take */
  function chooseAll(v, take) {
    if (take) delete work.exclude[v.name];
    else work.exclude[v.name] = v.chapters.map((c) => c.key);
  }
  /** @param {import("../prepare/model.js").Volume} v @param {number} i @param {HTMLInputElement} input */
  function number(v, i, input) {
    const old = v.chapters[i].key;
    const b = renumber(v, i, input.value);
    if (!b) {
      input.value = old;
      return;
    }
    const now = /** @type {string} */ (key(input.value));
    // The title goes with the chapter, unless that number has one.
    if (work.titles[old] && !work.titles[now]) {
      work.titles[now] = work.titles[old];
      delete work.titles[old];
    }
    if (out(v.name, old)) choose(v.name, old, true);
    work.breaks[v.name] = b;
    load();
  }
  /** @param {string} volume @param {import("../prepare/model.js").Mark[]} marks */
  function marked(volume, marks) {
    work.breaks[volume] = toBreaks(marks);
    delete work.exclude[volume];
    load();
  }
  /** @param {string} volume */
  function unmark(volume) {
    delete work.breaks[volume];
    delete work.exclude[volume];
    load();
  }
  function startOver() {
    if (!confirm("Forget the marks, numbers and titles written for this folder?")) return;
    work = { series: "", find: "", replace: "", breaks: {}, titles: {}, exclude: {} };
    load();
  }
  async function queue() {
    busy = true;
    try {
      const titles = Object.fromEntries(keys.filter((k) => work.titles[k]?.trim()).map((k) => [k, work.titles[k].trim()]));
      await api.prepareAsk("jobs", { path, options: { ...look(), series: scan?.series, conversion, titles, exclude: work.exclude } });
      navigate("/more/prepare");
    } catch (e) {
      error = /** @type {Error} */ (e).message;
    } finally {
      busy = false;
    }
  }
  const up = $derived(path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");
</script>

<header class="top">
  <a class="btn icon" href="/more/prepare{up ? `?path=${encodeURIComponent(up)}` : ''}" aria-label="Back"><Icon name="back" /></a>
  <div class="head">
    <h1>{scan?.series || path.split("/").at(-1)}</h1>
    <span class="path mono">{path}</span>
  </div>
</header>
{#if error}<p class="note" role="alert">{error}</p>{/if}

{#if !scan}
  {#if !error}<div class="empty" aria-busy="true">Reading the volumes…</div>{/if}
{:else}
  <section class="form">
    <label class="line">
      <span>Series<small>The folder in the library</small></span>
      <input class="input" value={scan.series} onchange={(e) => { work.series = e.currentTarget.value.trim(); load(); }} />
    </label>
    <details>
      <summary>Clean the volume names</summary>
      <p class="hint">Text in every file name that confuses the numbers, such as a release's name. The files keep their names.</p>
      <div class="pair">
        <input class="input" bind:value={work.find} onchange={load} placeholder="Text to take out" aria-label="Text to take out" />
        <input class="input" bind:value={work.replace} onchange={load} placeholder="Put this in its place" aria-label="Put this in its place" />
      </div>
    </details>
    <div class="tools">
      <button class="btn" onclick={() => (titling = true)}>Chapter titles</button>
      <span class="hint">{untitled ? `${untitled} of ${keys.length} chapters have no title` : "Every chapter has a title"}</span>
      <span class="spacer"></span>
      <button class="btn" onclick={startOver}>Start over</button>
    </div>
  </section>

  {#each volumes as v (v.name)}
    <section class="volume">
      <header>
        <div class="vname">
          <h2>{v.name}</h2>
          <span class={["hint", { warn: v.method === "whole" && v.pages.length > 80 }]}>{v.pages.length} pages · {HOW[v.method] ?? v.method}</span>
        </div>
        {#if work.breaks[v.name]}<button class="btn" onclick={() => unmark(v.name)}>Undo marks</button>{/if}
        <button class="btn" onclick={() => (marking = v.name)} disabled={!v.pages.length}>Mark chapters</button>
      </header>
      <table>
        <thead>
          <tr class="label">
            <th><input type="checkbox" checked={!work.exclude[v.name]?.length} onchange={(e) => chooseAll(v, e.currentTarget.checked)} aria-label="All chapters of {v.name}" /></th>
            <th>Chapter</th>
            <th class="wide">Title</th>
            <th class="num">Pages</th>
          </tr>
        </thead>
        <tbody>
          {#each v.chapters as c, i (c.key + i)}
            {const off = $derived(out(v.name, c.key))}
            {const double = $derived(!off && doubles.has(`${v.number}|${c.key}`))}
            <tr class={{ off }}>
              <td><input type="checkbox" checked={!off} onchange={(e) => choose(v.name, c.key, e.currentTarget.checked)} aria-label="Chapter {c.key}" /></td>
              <td><input class={["input", "short", "mono", { guess: !c.known, double }]} value={c.key} onchange={(e) => number(v, i, e.currentTarget)} inputmode="decimal" aria-label="Number of chapter {c.key}" /></td>
              <td class="wide">
                <input class="input" value={work.titles[c.key] ?? ""} oninput={(e) => (work.titles[c.key] = e.currentTarget.value)} placeholder="No title" aria-label="Title of chapter {c.key}" />
                <span class="file mono">
                  {fileName(c.key, v.number, work.titles[c.key] ?? "")}
                  {#if double}<b class="bad">twice: renumber one, or leave it out</b>{:else if !off && has(v.number, c.key)}<b>in the library already: kept</b>{:else if !c.known}<b class="warn">number counted, not found</b>{/if}
                </span>
              </td>
              <td class="num mono">{c.pages}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/each}

  <Conversion bind:value={conversion} {path} options={look} formats={scan.formats} />

  <footer>
    <span>{chosen.length} chapters{chosen.length - made ? `, ${chosen.length - made} already in the library` : ""}{doubles.size ? ` · ${doubles.size} numbers used twice` : ""}</span>
    <span class="spacer"></span>
    <button class="btn primary" onclick={queue} disabled={busy || !made || doubles.size > 0}>{busy ? "Adding…" : "Add to the queue"}</button>
  </footer>

  <Titles bind:open={titling} series={scan.series} {keys} bind:titles={work.titles} />
  {#if open}
    <Marker volume={open} path={join(path, open.path)} titles={work.titles} onclose={() => (marking = null)} onsave={(marks) => {
      for (const m of marks) if (m.title.trim()) work.titles[m.num] = m.title.trim();
      const front = rows(marks).find((r) => r.front);
      if (front && !work.titles[front.key]) work.titles[front.key] = front.title;
      marked(open.name, marks);
      marking = null;
    }} />
  {/if}
{/if}

<style>
  .top {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 18px 28px 14px;
    border-bottom: 1px solid var(--rule);
  }
  h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .path {
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .note {
    margin: 0;
    padding: 10px 28px;
    border-bottom: 1px solid var(--rule-soft);
    color: var(--bad);
  }
  section {
    max-width: 1000px;
    padding: 16px 28px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .form {
    display: grid;
    gap: 14px;
  }
  .line {
    display: grid;
    grid-template-columns: 180px 1fr;
    align-items: center;
    gap: 12px;
    font-size: 14px;
  }
  small {
    display: block;
    color: var(--muted);
    font-size: 12px;
  }
  .input {
    width: 100%;
    min-width: 0;
    padding: 7px 10px;
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    background: var(--panel);
    font-size: 14px;
  }
  summary {
    cursor: pointer;
    font-size: 14px;
    color: var(--muted);
  }
  .hint {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
  }
  details .hint {
    padding: 6px 0 8px;
  }
  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .tools,
  .volume header,
  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
  }
  .spacer {
    flex: 1;
  }
  .vname {
    flex: 1 1 260px;
    min-width: 0;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  table {
    width: 100%;
    margin-top: 10px;
    border-collapse: collapse;
  }
  th {
    padding: 6px 8px 6px 0;
    text-align: left;
  }
  td {
    padding: 5px 8px 5px 0;
    vertical-align: top;
    border-top: 1px solid var(--rule-soft);
  }
  td input[type="checkbox"] {
    margin-top: 10px;
  }
  input[type="checkbox"] {
    width: 16px;
    height: 16px;
    accent-color: var(--accent);
  }
  .wide {
    width: 100%;
  }
  .num {
    padding-right: 0;
    text-align: right;
    font-size: 13px;
  }
  th.num {
    font-size: 11px;
  }
  td.num {
    padding-top: 13px;
  }
  .short {
    width: 76px;
  }
  .guess {
    border-color: var(--warn);
  }
  .double {
    border-color: var(--bad);
  }
  .off .input,
  .off .file {
    opacity: 0.45;
  }
  .file {
    display: block;
    padding: 3px 0 0;
    font-size: 11px;
    color: var(--faint);
    overflow-wrap: anywhere;
  }
  .file b {
    margin-left: 6px;
    font-weight: 500;
    color: var(--ok);
  }
  .warn,
  .file b.warn {
    color: var(--warn);
  }
  .bad,
  .file b.bad {
    color: var(--bad);
  }
  footer {
    position: sticky;
    bottom: 0;
    padding: 12px 28px;
    background: var(--panel);
    border-top: 1px solid var(--rule);
    font-size: 14px;
  }
  @media (max-width: 760px) {
    .top,
    .note,
    section,
    footer {
      padding-left: 16px;
      padding-right: 16px;
    }
    .line {
      grid-template-columns: 1fr;
      gap: 6px;
    }
    .short {
      width: 60px;
    }
    footer {
      bottom: calc(64px + env(safe-area-inset-bottom));
    }
  }
</style>
