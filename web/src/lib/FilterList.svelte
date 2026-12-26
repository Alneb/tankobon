<script>
  // A source's own filters (docs/BRIDGE.md), edited in place: text, select, checkbox, include/exclude, sort, and
  // groups of them (genres, usually), which fold.
  import Icon from "./Icon.svelte";
  import Self from "./FilterList.svelte";

  /** @type {{ list: any[] }} */
  let { list } = $props();

  /** Ignore → include → exclude. @param {any} f */
  const cycle = (f) => (f.state = (f.state + 1) % 3);
  /** How many of a group's boxes are on. @param {any} f */
  const active = (f) => f.state.filter((/** @type {any} */ c) => (c.type === "tristate" ? c.state !== 0 : c.type === "checkbox" ? c.state : false)).length;
  /** @param {any} f @param {number} i */
  function sortBy(f, i) {
    f.state = f.state && f.state.index === i ? { index: i, ascending: !f.state.ascending } : { index: i, ascending: false };
  }
</script>

<div class="filters">
  {#each list as f, i (i)}
    {#if f.type === "header"}
      <p class="label head">{f.name}</p>
    {:else if f.type === "separator"}
      <hr />
    {:else if f.type === "text"}
      <label class="row">{f.name}<input class="field" type="text" bind:value={f.state} /></label>
    {:else if f.type === "select"}
      <label class="row">{f.name}<select class="field" bind:value={f.state}>{#each f.values as v, j (j)}<option value={j}>{v}</option>{/each}</select></label>
    {:else if f.type === "checkbox"}
      <label class="radio"><input type="checkbox" bind:checked={f.state} />{f.name}</label>
    {:else if f.type === "tristate"}
      <button class="tri" onclick={() => cycle(f)} aria-label="{f.name}: {f.state === 1 ? 'include' : f.state === 2 ? 'exclude' : 'off'}">
        <span class={["box", { yes: f.state === 1, no: f.state === 2 }]} aria-hidden="true">{#if f.state === 1}<Icon name="check" size={14} />{:else if f.state === 2}<Icon name="close" size={14} />{/if}</span>
        {f.name}
      </button>
    {:else if f.type === "sort"}
      <details class="group">
        <summary>{f.name}<span class="label hint">{f.state ? `${f.values[f.state.index]} · ${f.state.ascending ? "ascending" : "descending"}` : ""}</span></summary>
        <ul class="opts">
          {#each f.values as v, j (j)}
            <li>
              <button class={["sortopt", { on: f.state?.index === j }]} onclick={() => sortBy(f, j)}>
                <span class="arrow" aria-hidden="true">{#if f.state?.index === j}<Icon name={f.state.ascending ? "up" : "down"} size={15} />{/if}</span>{v}
              </button>
            </li>
          {/each}
        </ul>
      </details>
    {:else if f.type === "group"}
      <details class="group">
        <summary>{f.name}{#if active(f)}<span class="label hint">{active(f)} on</span>{/if}</summary>
        <div class="inner"><Self list={f.state} /></div>
      </details>
    {/if}
  {/each}
</div>

<style>
  .filters {
    display: flex;
    flex-direction: column;
  }
  .head {
    margin: 14px 20px 4px;
    color: var(--faint);
  }
  hr {
    border: 0;
    border-top: 1px solid var(--rule-soft);
    margin: 6px 0;
    width: 100%;
  }
  .row {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 20px;
    font-size: 14px;
    color: var(--ink);
  }
  .radio {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 20px;
    font-size: 14px;
    color: var(--ink);
  }
  .tri {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px 20px;
    border: 0;
    background: none;
    font: inherit;
    font-size: 14px;
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }
  .tri:hover {
    background: var(--hover);
  }
  .box {
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border: 1.5px solid var(--rule);
    border-radius: 4px;
    flex-shrink: 0;
  }
  .box.yes {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }
  .box.no {
    border-color: var(--warn, #b3261e);
    color: var(--warn, #b3261e);
  }
  .group {
    border-bottom: 1px solid var(--rule-soft);
  }
  summary {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 20px;
    font-size: 14px;
    font-weight: 500;
    color: var(--ink);
    cursor: pointer;
  }
  summary:hover {
    background: var(--hover);
  }
  .hint {
    margin-left: auto;
    color: var(--faint);
  }
  .inner {
    padding-bottom: 8px;
  }
  .opts {
    list-style: none;
    margin: 0;
    padding: 0 0 8px;
  }
  .sortopt {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px 20px;
    border: 0;
    background: none;
    font: inherit;
    font-size: 14px;
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }
  .sortopt:hover {
    background: var(--hover);
  }
  .sortopt.on {
    color: var(--accent);
    font-weight: 500;
  }
  .arrow {
    width: 16px;
    display: grid;
    place-items: center;
  }
</style>
