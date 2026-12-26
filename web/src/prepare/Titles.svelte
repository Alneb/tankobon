<script>
  // Chapter titles: looked up online, or read from a pasted list or page. Nothing written by hand is replaced unless the
  // owner takes a whole list.
  import { api } from "../lib/api.js";
  import Sheet from "../lib/Sheet.svelte";

  /** @type {{ open: boolean, series: string, keys: string[], titles: Record<string, string> }} */
  let { open = $bindable(), series, keys, titles = $bindable() } = $props();
  /** @type {{ source: string, titles: Record<string, string> }[]|null} */
  let found = $state(null);
  let text = $state("");
  let busy = $state(false);
  let said = $state("");
  const order = (/** @type {string} */ a, /** @type {string} */ b) => Number(a) - Number(b);
  const mine = $derived([...keys].sort(order));

  /** @param {Record<string, string>} from @param {boolean} replace */
  function take(from, replace) {
    let n = 0;
    for (const k of keys) {
      if (!from[k] || (!replace && titles[k]?.trim()) || titles[k] === from[k]) continue;
      titles[k] = from[k];
      n++;
    }
    said = n ? `${n} titles filled in.` : "No chapter needed one of these.";
  }
  /** @param {() => Promise<void>} f */
  async function run(f) {
    busy = true;
    said = "";
    try {
      await f();
    } catch (e) {
      said = /** @type {Error} */ (e).message;
    } finally {
      busy = false;
    }
  }
  const search = () =>
    run(async () => {
      const r = await api.prepareAsk("titles", { series, keys, every: true });
      found = r.found;
      if (!r.found.length) said = `Nothing found for “${series}”.`;
    });
  const read = () => run(async () => take((await api.prepareAsk("titles/read", { text })).titles, true));
</script>

<Sheet bind:open title="Chapter titles">
  <div class="pad">
    <p>Looks for “{series}” on Wikipedia, MangaDex and Fandom. Only the series' name is sent.</p>
    <button class="btn primary" onclick={search} disabled={busy}>{busy ? "Looking…" : "Look online"}</button>
    {#if said}<p role="status">{said}</p>{/if}
    {#each found ?? [] as f (f.source)}
      {const n = $derived(mine.filter((k) => f.titles[k]).length)}
      <section>
        <h3>{f.source}</h3>
        <p>{n} of your {mine.length} chapters</p>
        <ol>
          {#each mine.filter((k) => f.titles[k]).slice(0, 4) as k (k)}<li><span class="mono">{k}</span> {f.titles[k]}</li>{/each}
        </ol>
        <div class="acts">
          <button class="btn" onclick={() => take(f.titles, false)} disabled={!n}>Fill the empty ones</button>
          <button class="btn" onclick={() => take(f.titles, true)} disabled={!n}>Use all of these</button>
        </div>
      </section>
    {/each}
    <section>
      <h3>Paste a list</h3>
      <p>Lines such as “12 - Title”, or the source of a web page that lists them.</p>
      <textarea bind:value={text} rows="8" aria-label="A list of titles"></textarea>
      <button class="btn" onclick={read} disabled={busy || !text.trim()}>Use this list</button>
    </section>
  </div>
</Sheet>

<style>
  .pad {
    padding-top: 16px;
  }
  p {
    margin: 0 0 10px;
    font-size: 14px;
    color: var(--muted);
  }
  section {
    margin-top: 18px;
    padding-top: 14px;
    border-top: 1px solid var(--rule-soft);
  }
  h3 {
    margin: 0 0 2px;
    font-size: 15px;
    font-weight: 600;
  }
  ol {
    list-style: none;
    margin: 0 0 10px;
    padding: 0;
    font-size: 14px;
  }
  li .mono {
    display: inline-block;
    min-width: 40px;
    color: var(--muted);
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  textarea {
    width: 100%;
    margin-bottom: 8px;
    padding: 8px 10px;
    font: 13px/1.5 var(--mono);
    color: inherit;
    background: var(--panel);
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    resize: vertical;
  }
</style>
