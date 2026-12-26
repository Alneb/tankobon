<script>
  // More → Categories: add, rename, reorder and delete the shelves that become Library tabs.
  import { api } from "../lib/api.js";
  import Icon from "../lib/Icon.svelte";

  /** @typedef {{ id: number, name: string, position: number, count: number }} Cat */
  /** @type {Cat[]|null} */
  let cats = $state(null);
  let error = $state("");
  let name = $state("");
  /** @type {number|null} */
  let editing = $state(null);
  let editName = $state("");

  async function load() {
    try {
      cats = (await api.categories()).categories;
      error = "";
    } catch (e) {
      error = /** @type {Error} */ (e).message;
    }
  }
  load();

  /** @param {() => Promise<unknown>} f */
  async function run(f) {
    try {
      await f();
      error = "";
    } catch (e) {
      error = /** @type {Error} */ (e).message;
    }
    await load();
  }

  /** @param {SubmitEvent} e */
  function add(e) {
    e.preventDefault();
    const n = name;
    run(async () => {
      await api.createCategory(n);
      name = "";
    });
  }

  /** @param {number} i @param {number} d */
  function move(i, d) {
    if (!cats) return;
    const ids = cats.map((c) => c.id);
    [ids[i], ids[i + d]] = [ids[i + d], ids[i]];
    run(() => api.reorderCategories(ids));
  }

  /** @param {Cat} c */
  function startRename(c) {
    editing = c.id;
    editName = c.name;
  }
  /** @param {SubmitEvent} e @param {Cat} c */
  function rename(e, c) {
    e.preventDefault();
    editing = null;
    if (editName.trim() && editName.trim() !== c.name) run(() => api.updateCategory(c.id, { name: editName }));
  }
  /** @param {Cat} c */
  function remove(c) {
    const what = c.count ? ` Its ${c.count} series stay in the library.` : "";
    if (confirm(`Delete the category “${c.name}”?${what}`)) run(() => api.deleteCategory(c.id));
  }
</script>

<header>
  <a class="btn icon" href="/more" aria-label="Back to More"><Icon name="back" /></a>
  <h1>Categories</h1>
</header>

<p class="intro">Categories are the tabs of your library. A series can be in several; one in none is on the Default tab.</p>

<form onsubmit={add}>
  <label class="field"><span class="sr-only">New category name</span><input placeholder="New category" bind:value={name} maxlength="64" /></label>
  <button class="btn primary" disabled={!name.trim()}>Add</button>
</form>
{#if error}<p class="error" role="alert">{error}</p>{/if}

{#if cats === null}
  <div class="empty" aria-busy="true">Loading…</div>
{:else if cats.length === 0}
  <div class="empty"><p>No categories yet.</p></div>
{:else}
  <ul>
    {#each cats as c, i (c.id)}
      <li>
        {#if editing === c.id}
          <form class="rename" onsubmit={(e) => rename(e, c)}>
            <!-- svelte-ignore a11y_autofocus -->
            <label class="field"><span class="sr-only">Name</span><input bind:value={editName} maxlength="64" autofocus onkeydown={(e) => e.key === "Escape" && (editing = null)} /></label>
            <button class="btn">Save</button>
          </form>
        {:else}
          <span class="name">{c.name}</span>
          <span class="label">{c.count} series</span>
          <span class="actions">
            <button class="btn icon" onclick={() => move(i, -1)} disabled={i === 0} aria-label="Move {c.name} up" title="Move up"><Icon name="up" /></button>
            <button class="btn icon" onclick={() => move(i, 1)} disabled={i === cats.length - 1} aria-label="Move {c.name} down" title="Move down"><Icon name="down" /></button>
            <button class="btn" onclick={() => startRename(c)}>Rename</button>
            <button class="btn" onclick={() => remove(c)}>Delete</button>
          </span>
        {/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 14px 28px 14px 18px;
    border-bottom: 1px solid var(--rule);
  }
  header .btn {
    border: 0;
  }
  h1 {
    margin: 0;
    font-size: 24px;
    font-weight: 600;
    color: var(--ink);
  }
  .intro {
    margin: 0;
    padding: 16px 28px 0;
    color: var(--muted);
    font-size: 14px;
    max-width: 680px;
  }
  form {
    display: flex;
    gap: 8px;
    padding: 16px 28px;
    max-width: 680px;
  }
  form .field {
    flex: 1;
  }
  .error {
    margin: 0;
    padding: 0 28px 12px;
    color: var(--bad);
    font-size: 14px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    max-width: 680px;
    border-top: 1px solid var(--rule-soft);
  }
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 56px;
    padding: 6px 28px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .name {
    flex: 1;
    color: var(--ink);
  }
  .actions {
    display: flex;
    gap: 4px;
  }
  .rename {
    flex: 1;
    padding: 0;
  }
  @media (max-width: 760px) {
    header {
      padding: 10px 16px 10px 8px;
    }
    .intro,
    form,
    .error {
      padding-left: 16px;
      padding-right: 16px;
    }
    li {
      flex-wrap: wrap;
      padding: 8px 16px;
    }
    .actions {
      width: 100%;
      justify-content: flex-end;
    }
  }
</style>
