<script>
  // Chapter titles: what each source found, side by side, to choose from or to write by hand. A pasted list is one more
  // source. Nothing changes in the review until the list is taken.
  import { api } from "../lib/api.js";
  import Sheet from "../lib/Sheet.svelte";
  import { firstOf, replaced } from "./model.js";

  /** @typedef {{ source: string, titles: Record<string, string> }} Found */
  /** @type {{ open: boolean, series: string, keys: string[], titles: Record<string, string>, found: Found[], auto: boolean, onauto: (on: boolean) => void, busy: boolean, said: string, search: (name: string) => void, onuse: (titles: Record<string, string>) => void }} */
  let { open = $bindable(), series, keys, titles, found = $bindable(), auto, onauto, busy, said, search, onuse } = $props();
  const MINE = "Your list";
  let name = $state("");
  let text = $state("");
  let note = $state("");
  let change = $state({ find: "", by: "", pattern: false });
  let changed = $state("");
  /** What was chosen or typed here. @type {Record<string, string>} */
  let picked = $state({});
  const order = $derived([...keys].sort((a, b) => Number(a) - Number(b)));
  const first = $derived(firstOf(found));
  const shown = (/** @type {string} */ k) => picked[k] ?? (titles[k]?.trim() || first[k] || "");

  $effect(() => {
    if (open) picked = {};
  });

  /** @param {Found} f */
  function all(f) {
    for (const k of keys) if (f.titles[k]) picked[k] = f.titles[k];
  }
  async function read() {
    note = "";
    try {
      const f = { source: MINE, titles: (await api.prepareAsk("titles/read", { text })).titles };
      const n = keys.filter((k) => f.titles[k]).length;
      note = `${Object.keys(f.titles).length} titles read, ${n} for your chapters.`;
      if (!n) return;
      found = [f, ...found.filter((x) => x.source !== MINE)];
      all(f);
      text = "";
    } catch (e) {
      note = /** @type {Error} */ (e).message;
    }
  }
  function fix() {
    try {
      const n = replaced(Object.fromEntries(keys.map((k) => [k, shown(k)])), keys, change.find, change.by, change.pattern);
      Object.assign(picked, n);
      const c = Object.keys(n).length;
      changed = c === 1 ? "1 title changed." : `${c} titles changed.`;
    } catch {
      changed = "That is not a regular expression.";
    }
  }
  function use() {
    onuse(Object.fromEntries(keys.map((k) => [k, shown(k).trim()])));
    open = false;
  }
</script>

<Sheet bind:open title="Chapter titles">
  <div class="pad">
    <form onsubmit={(e) => { e.preventDefault(); search(name.trim() || series); }}>
      <input class="input" bind:value={name} placeholder={series} aria-label="Name to look for" />
      <button class="btn" disabled={busy}>{busy ? "Looking…" : "Look online"}</button>
    </form>
    <p>Wikipedia, MangaDex and Fandom. Only this name is sent; try the official or the Japanese one if little is found.</p>
    {#if said}<p role="status">{said}</p>{/if}
    <details>
      <summary>Paste a list</summary>
      <p>Lines such as “12 - Title”, or the source of a web page that lists them.</p>
      <textarea bind:value={text} rows="6" aria-label="A list of titles"></textarea>
      <button class="btn" onclick={read} disabled={!text.trim()}>Read this list</button>
    </details>
    <details>
      <summary>Find and replace</summary>
      <form class="fix" onsubmit={(e) => { e.preventDefault(); fix(); }}>
        <input class="input" bind:value={change.find} placeholder={change.pattern ? "\\s*\\[.*?\\]$" : "Find"} aria-label="Find in titles" />
        <input class="input" bind:value={change.by} placeholder="Replace with" aria-label="Replace with" />
        <label class="check"><input type="checkbox" bind:checked={change.pattern} /> Regular expression</label>
        <button class="btn" disabled={!change.find}>Replace</button>
      </form>
      {#if changed}<p role="status">{changed}</p>{/if}
    </details>
    <label class="check"><input type="checkbox" checked={auto} onchange={(e) => onauto(e.currentTarget.checked)} /> Look titles up whenever a folder is opened</label>
    {#if note}<p role="status">{note}</p>{/if}
    {#if found.length}
      <div class="sources">
        {#each found as f (f.source)}
          {const n = $derived(keys.filter((k) => f.titles[k]).length)}
          <button class="btn small" onclick={() => all(f)} disabled={!n}>All from {f.source} ({n} of {keys.length})</button>
        {/each}
      </div>
    {/if}
    <ul>
      {#each order as k (k)}
        <li>
          <span class="mono">{k}</span>
          <div>
            <input class="input" value={shown(k)} oninput={(e) => (picked[k] = e.currentTarget.value)} placeholder="No title" aria-label="Title of chapter {k}" />
            {#each found.filter((f) => f.titles[k]) as f (f.source)}
              <button class="choice" aria-pressed={shown(k) === f.titles[k]} onclick={() => (picked[k] = f.titles[k])}><small>{f.source}</small> {f.titles[k]}</button>
            {/each}
          </div>
        </li>
      {/each}
    </ul>
  </div>
  {#snippet footer()}<button class="btn primary" onclick={use}>Use these titles</button>{/snippet}
</Sheet>

<style>
  .pad {
    padding-top: 16px;
  }
  form {
    display: flex;
    gap: 8px;
    margin-bottom: 8px;
  }
  p {
    margin: 0 0 10px;
    font-size: 13px;
    color: var(--muted);
  }
  summary {
    margin-bottom: 10px;
    font-size: 14px;
    cursor: pointer;
    color: var(--muted);
  }
  .sources {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 6px 0 12px;
  }
  .small {
    min-height: 30px;
    padding: 4px 10px;
    font-size: 13px;
  }
  .input,
  textarea {
    width: 100%;
    min-width: 0;
    padding: 7px 10px;
    font-size: 14px;
    color: inherit;
    background: var(--panel);
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
  }
  textarea {
    margin-bottom: 8px;
    font: 13px/1.5 var(--mono);
    resize: vertical;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: grid;
    grid-template-columns: 44px 1fr;
    gap: 8px;
    padding: 8px 0;
    border-top: 1px solid var(--rule-soft);
  }
  li > .mono {
    padding-top: 8px;
    font-size: 13px;
  }
  li > div {
    min-width: 0;
  }
  .choice {
    display: block;
    width: 100%;
    padding: 5px 10px;
    border: 0;
    border-left: 3px solid transparent;
    background: none;
    color: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .choice[aria-pressed="true"] {
    border-left-color: var(--accent);
  }
  .choice small {
    color: var(--muted);
  }
  .btn {
    white-space: nowrap;
  }
  .fix {
    display: grid;
    grid-template-columns: 1fr 1fr;
    align-items: center;
  }
  .fix .btn {
    justify-self: end;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 12px;
    font-size: 14px;
  }
  .fix .check {
    margin: 0;
  }
  .check input {
    width: 16px;
    height: 16px;
    margin: 0;
    accent-color: var(--accent);
  }
</style>
