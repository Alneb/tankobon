<script>
  // How pages become JPEG XL. Page by page is right for nearly everything; the rest is for those who know why.
  import { api } from "../lib/api.js";
  import { DEFAULTS, ranges } from "./model.js";
  import { prepare } from "./jobs.svelte.js";

  /** @type {{ value: typeof DEFAULTS, path: string, options: () => object, formats: Record<string, number> }} */
  let { value = $bindable(), path, options, formats } = $props();
  /** @type {{ name: string, pages: number, groups: { action: string, why: string, pages: number[] }[] }[]|null} */
  let plan = $state(null);
  let error = $state("");
  const said = $derived(Object.entries(formats).map(([f, n]) => `${n} ${f.toUpperCase()}`).join(", "));

  /** @param {Event & { currentTarget: HTMLDetailsElement }} e */
  async function show(e) {
    if (!e.currentTarget.open) return;
    try {
      plan = (await api.prepareAsk("plan", { path, options: options() })).volumes;
      error = "";
    } catch (x) {
      error = /** @type {Error} */ (x).message;
    }
  }
</script>

<section>
  <h2>Conversion</h2>
  <p class="hint">{said}. A page never gets bigger: when nothing makes it smaller, the original is kept.</p>
  <label class="check"><input type="checkbox" bind:checked={value.auto} /> Choose the best method for each page</label>
  <div class="grid">
    <label>Loss<input class="input" type="number" min="0" max="15" step="0.1" bind:value={value.distance} /><small>1 cannot be seen, 0 loses nothing</small></label>
    <label>Effort<input class="input" type="number" min="1" max="9" bind:value={value.effort} /><small>9 is smallest and slowest</small></label>
    <label>Pages at once<input class="input" type="number" min="1" max={Math.max(1, prepare.cpus)} bind:value={value.workers} /><small>One processor each</small></label>
    {#if !value.auto}
      <label>JPEG pages<select class="input" bind:value={value.jpeg}>
          <option value="modular">Re-encode for line art</option>
          <option value="vardct">Re-encode for photographs</option>
          <option value="lossless">Repack, reversible</option>
        </select></label>
      <label>PNG and WebP pages<select class="input" bind:value={() => value.png_distance !== null, (v) => (value.png_distance = v ? 1 : null)}>
          <option value={false}>Lossless</option>
          <option value={true}>With loss</option>
        </select></label>
      {#if value.png_distance !== null}<label>Their loss<input class="input" type="number" min="0" max="15" step="0.1" bind:value={value.png_distance} /></label>
        <label>Method for them<select class="input" bind:value={value.png_modular}>
            <option value={false}>For photographs</option>
            <option value={true}>For line art</option>
          </select></label>{/if}
    {/if}
    <label>Faster to open<select class="input" bind:value={value.faster_decoding}>
        <option value={0}>No, smallest files</option>
        {#each [1, 2, 3, 4] as n (n)}<option value={n}>{n}{n === 4 ? ", fastest" : ""}</option>{/each}
      </select><small>For slow readers</small></label>
  </div>
  <label class="check"><input type="checkbox" bind:checked={value.progressive} /> Show pages while they load, for a slightly larger file</label>
  {#if value.auto}
    <details ontoggle={show}>
      <summary>What each page gets</summary>
      {#if error}<p class="bad" role="alert">{error}</p>{:else if !plan}<p class="hint">Reading the pages…</p>{/if}
      {#each plan ?? [] as v (v.name)}
        <h3>{v.name}</h3>
        <ul>
          {#each v.groups as g (g.action + g.why)}
            <li><span class="mono n">{g.pages.length}</span><span>{g.action}<small>{g.why}{v.groups.length > 1 ? ` · pages ${ranges(g.pages)}` : ""}</small></span></li>
          {/each}
        </ul>
      {/each}
    </details>
  {/if}
</section>

<style>
  section {
    max-width: 1000px;
    padding: 16px 28px;
    border-bottom: 1px solid var(--rule-soft);
  }
  h2,
  h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  h3 {
    margin-top: 12px;
    font-size: 14px;
  }
  .hint,
  small {
    font-size: 13px;
    color: var(--muted);
  }
  .hint {
    margin: 2px 0 12px;
  }
  small {
    display: block;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .bad {
    color: var(--bad);
  }
  .check {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 14px;
  }
  .check input {
    width: 16px;
    height: 16px;
    margin: 0;
    accent-color: var(--accent);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 12px;
    margin: 12px 0;
    font-size: 14px;
  }
  .input {
    display: block;
    width: 100%;
    height: 36px;
    margin: 4px 0;
    padding: 0 10px;
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    background: var(--panel);
  }
  summary {
    cursor: pointer;
    font-size: 14px;
    color: var(--muted);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: flex;
    gap: 12px;
    padding: 4px 0;
    font-size: 14px;
  }
  .n {
    min-width: 40px;
    text-align: right;
  }
  @media (max-width: 760px) {
    section {
      padding-left: 16px;
      padding-right: 16px;
    }
  }
</style>
