<script>
  // Which shelves the chosen series sit on (Mihon's category dialog). A box is ticked when all of them are on that
  // shelf, half-ticked when only some are; leaving a half-ticked box alone changes nothing.
  import { api } from "./api.js";
  import Sheet from "./Sheet.svelte";

  /** @type {{ open: boolean, series: { id: number, categories: number[] }[], onsaved?: () => void }} */
  let { open = $bindable(), series, onsaved } = $props();

  /** @type {{ id: number, name: string }[]|null} */
  let cats = $state(null);
  /** @type {Record<number, "all"|"some"|"none">} */
  let picked = $state({});
  let error = $state("");
  let saving = $state(false);
  let newName = $state("");

  /** @param {number} id @returns {"all"|"some"|"none"} */
  function initial(id) {
    const n = series.filter((s) => s.categories.includes(id)).length;
    return n === 0 ? "none" : n === series.length ? "all" : "some";
  }

  async function load() {
    try {
      cats = (await api.categories()).categories;
      picked = Object.fromEntries((cats ?? []).map((c) => [c.id, initial(c.id)]));
      error = "";
    } catch (e) {
      error = /** @type {Error} */ (e).message;
    }
  }
  $effect(() => {
    if (open) load();
  });

  /** @param {number} id */
  function toggle(id) {
    // all → none → all; a half-ticked box becomes all first.
    picked[id] = picked[id] === "all" ? "none" : "all";
  }

  /** @param {SubmitEvent} e */
  async function create(e) {
    e.preventDefault();
    if (!newName.trim()) return;
    try {
      const { id } = await api.createCategory(newName);
      newName = "";
      await load();
      picked[id] = "all";
    } catch (err) {
      error = /** @type {Error} */ (err).message;
    }
  }

  async function save() {
    saving = true;
    try {
      /** @type {number[]} */
      const add = [];
      /** @type {number[]} */
      const remove = [];
      for (const c of cats ?? []) {
        if (picked[c.id] === initial(c.id)) continue;
        if (picked[c.id] === "all") add.push(c.id);
        else if (picked[c.id] === "none") remove.push(c.id);
      }
      if (add.length || remove.length) await api.setSeriesCategories(series.map((s) => s.id), add, remove);
      open = false;
      onsaved?.();
    } catch (e) {
      error = /** @type {Error} */ (e).message;
    } finally {
      saving = false;
    }
  }
</script>

<Sheet bind:open title={series.length === 1 ? "Categories" : `Categories for ${series.length} series`}>
  {#if cats === null && !error}
    <p class="note">Loading…</p>
  {:else}
    {#if cats?.length === 0}<p class="note">No categories yet. A series on no category is on the Default shelf.</p>{/if}
    <ul>
      {#each cats ?? [] as c (c.id)}
        <li>
          <label>
            <input type="checkbox" checked={picked[c.id] === "all"} indeterminate={picked[c.id] === "some"} onchange={() => toggle(c.id)} />
            {c.name}
          </label>
        </li>
      {/each}
    </ul>
    <form onsubmit={create}>
      <label class="field"><span class="sr-only">New category</span><input placeholder="New category" bind:value={newName} maxlength="64" /></label>
      <button class="btn" disabled={!newName.trim()}>Add</button>
    </form>
  {/if}
  {#if error}<p class="note bad" role="alert">{error}</p>{/if}
  {#snippet footer()}
    <button class="btn" onclick={() => (open = false)}>Cancel</button>
    <button class="btn primary" onclick={save} disabled={saving || cats === null}>{saving ? "Saving…" : "Save"}</button>
  {/snippet}
</Sheet>

<style>
  ul {
    list-style: none;
    margin: 0;
    padding: 8px 0;
  }
  label:not(.field) {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 20px;
    font-size: 15px;
    cursor: pointer;
  }
  label:not(.field):hover {
    background: var(--hover);
  }
  input[type="checkbox"] {
    width: 18px;
    height: 18px;
    margin: 0;
    accent-color: var(--accent);
  }
  form {
    display: flex;
    gap: 8px;
    padding: 8px 20px 16px;
  }
  form .field {
    flex: 1;
  }
  .note {
    margin: 0;
    padding: 16px 20px 0;
    color: var(--muted);
    font-size: 14px;
  }
  .bad {
    color: var(--bad);
  }
</style>
