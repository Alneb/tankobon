<script>
  // More → Library updates: how often the library asks its sources for new chapters, which series it asks about, and
  // which new chapters download on their own. Every change is saved at once.
  import { api } from "../lib/api.js";
  import Icon from "../lib/Icon.svelte";
  import { updates, reload } from "../lib/updates.svelte.js";

  /** @typedef {import("../lib/updates.svelte.js").Settings} Settings */
  /** @type {{ id: number, name: string }[]} */
  let cats = $state([]);
  let error = $state("");
  let saved = $state(false);

  reload();
  api
    .categories()
    .then((r) => (cats = [...r.categories, { id: 0, name: "No category" }]))
    .catch(() => {});

  const s = $derived(updates.settings);

  /** @param {Partial<Settings>} change */
  async function save(change) {
    if (!s) return;
    const next = { ...s, ...change };
    updates.settings = next;
    try {
      updates.settings = await api.setUpdateSettings(next);
      error = "";
      saved = true;
      setTimeout(() => (saved = false), 1500);
      reload();
    } catch (e) {
      error = /** @type {Error} */ (e).message;
    }
  }

  const intervals = [
    [0, "Never"],
    [6, "Every 6 hours"],
    [12, "Every 12 hours"],
    [24, "Every day"],
    [48, "Every 2 days"],
    [168, "Every week"],
  ];

  /** A category whose series are never cleaned. @param {number} id */
  const kept = (id) => !!s?.delete_exclude.includes(id);
  /** @param {number} id */
  function keep(id) {
    if (!s) return;
    save({ delete_exclude: kept(id) ? s.delete_exclude.filter((x) => x !== id) : [...s.delete_exclude, id] });
  }

  const behind = [
    [-1, "never"],
    [0, "the chapter you just finished"],
    [1, "the chapter before it"],
    [2, "2 chapters back"],
    [3, "3 chapters back"],
    [5, "5 chapters back"],
  ];

  /**
   * A category's state in an include/exclude pair: Mihon's three-state chip. Tapping goes
   * neutral → included → excluded → neutral.
   * @param {number[]} inc @param {number[]} exc @param {number} id
   */
  const stateOf = (inc, exc, id) => (exc.includes(id) ? "exclude" : inc.includes(id) ? "include" : "");
  /** @param {"include"|"download_include"} incKey @param {"exclude"|"download_exclude"} excKey @param {number} id */
  function cycle(incKey, excKey, id) {
    if (!s) return;
    const inc = s[incKey].filter((x) => x !== id);
    const exc = s[excKey].filter((x) => x !== id);
    const now = stateOf(s[incKey], s[excKey], id);
    if (now === "") inc.push(id);
    else if (now === "include") exc.push(id);
    save({ [incKey]: inc, [excKey]: exc });
  }

  /** In words, what a pair of lists means. @param {number[]} inc @param {number[]} exc */
  function scope(inc, exc) {
    const name = (/** @type {number} */ id) => cats.find((c) => c.id === id)?.name ?? "?";
    const parts = [inc.length ? `Only ${inc.map(name).join(", ")}` : "Every category"];
    if (exc.length) parts.push(`never ${exc.map(name).join(", ")}`);
    return parts.join("; ");
  }
</script>

<header>
  <a class="btn icon" href="/more" aria-label="Back to More"><Icon name="back" /></a>
  <h1>Library updates</h1>
  {#if saved}<span class="label ok" role="status">Saved</span>{/if}
</header>

{#if error}<p class="err" role="alert">{error}</p>{/if}

{#if !s}
  <div class="empty" aria-busy="true">Loading…</div>
{:else}
  <section>
    <h2 class="label">Automatic updates</h2>
    <p>The library asks the sources of its online series for new chapters, and reads the library folder again.</p>
    <div class="choice" role="radiogroup" aria-label="How often">
      {#each intervals as [h, label] (h)}
        <label class={{ on: s.interval_hours === h }}>
          <input type="radio" name="interval" checked={s.interval_hours === h} onchange={() => save({ interval_hours: Number(h) })} />{label}
        </label>
      {/each}
    </div>
    <p class="mono note">{updates.next_run ? `Next update: ${new Date(updates.next_run * 1000).toLocaleString([], { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })}` : "Updates only when you ask (Updates → Update library)."}</p>
  </section>

  <section>
    <h2 class="label">Which series</h2>
    <p>Tap a category to update only it; tap again to never update it.</p>
    {@render chips("include", "exclude")}
    <p class="mono note">{scope(s.include, s.exclude)}</p>
    <div class="toggles">
      {@render toggle("skip_completed", "Skip completed series", "Their source says they are finished.")}
      {@render toggle("skip_unread", "Skip series with unread chapters", "You have not caught up with them yet.")}
      {@render toggle("skip_not_started", "Skip series you have not started", "")}
      {@render toggle("smart", "Skip series not expected to have a new chapter", "Each series is checked around when its next chapter is due, judged from how often it has come out (between every day and every 4 weeks). A series' page shows when that is.")}
    </div>
  </section>

  <section>
    <h2 class="label">Download new chapters</h2>
    <div class="toggles">
      {@render toggle("auto_download", "Download new chapters on their own", "When an update finds them. A series can say otherwise on its page.")}
    </div>
    {#if s.auto_download}
      <p class="for">For these categories:</p>
      {@render chips("download_include", "download_exclude")}
      <p class="mono note">{scope(s.download_include, s.download_exclude)}</p>
      <div class="toggles">
        {@render toggle("download_new_only", "Not chapters you already read", "A chapter whose number you read under another group or upload is left alone.")}
        {@render toggle("download_if_caught_up", "Only for series you have caught up with", "Nothing downloads for a series with other unread chapters.")}
      </div>
      <label class="limit">
        At most
        <select value={s.download_limit} onchange={(e) => save({ download_limit: Number(e.currentTarget.value) })}>
          {#each [0, 1, 2, 3, 5, 10] as n (n)}<option value={n}>{n === 0 ? "every new chapter" : `${n} chapter${n === 1 ? "" : "s"}`}</option>{/each}
        </select>
        per series in an update
      </label>
    {/if}
    <label class="limit">
      While you read a downloaded chapter, keep
      <select value={s.download_ahead} onchange={(e) => save({ download_ahead: Number(e.currentTarget.value) })}>
        {#each [0, 1, 2, 3, 5, 10] as n (n)}<option value={n}>{n === 0 ? "nothing more" : `the next ${n === 1 ? "chapter" : `${n} chapters`}`}</option>{/each}
      </select>
      downloaded
    </label>
  </section>

  <section>
    <h2 class="label">Delete after reading</h2>
    <p>Downloaded chapters of online series can go once you have read them; they stay readable online. Chapters in the library folder are never deleted.</p>
    <label class="limit">
      Delete
      <select value={s.delete_after_read ?? -1} onchange={(e) => { const n = Number(e.currentTarget.value); save({ delete_after_read: n < 0 ? null : n }); }}>
        {#each behind as [n, label] (n)}<option value={n}>{label}</option>{/each}
      </select>
    </label>
    {#if s.delete_after_read !== null}
      <p class="mono note">Deleted a few minutes after you stop reading the series, so you can still go back. Bookmarked chapters are kept.</p>
      <div class="toggles">
        {@render toggle("delete_on_mark_read", "Also when you mark chapters read", "Marking chapters read on a series page deletes their downloads at once.")}
      </div>
      <p class="for">Never in these categories:</p>
      <div class="chips">
        {#each cats as c (c.id)}
          <button class={["chip", kept(c.id) && "exclude"]} aria-pressed={kept(c.id)} onclick={() => keep(c.id)}>
            {#if kept(c.id)}<Icon name="close" size={14} />{/if}{c.name}
          </button>
        {/each}
      </div>
    {/if}
  </section>
{/if}

{#snippet toggle(/** @type {"skip_completed"|"skip_unread"|"skip_not_started"|"smart"|"auto_download"|"download_new_only"|"download_if_caught_up"|"delete_on_mark_read"} */ key, /** @type {string} */ title, /** @type {string} */ help)}
  <label class="toggle">
    <input type="checkbox" checked={s?.[key]} onchange={(e) => save({ [key]: e.currentTarget.checked })} />
    <span><strong>{title}</strong>{#if help}<br />{help}{/if}</span>
  </label>
{/snippet}

{#snippet chips(/** @type {"include"|"download_include"} */ inc, /** @type {"exclude"|"download_exclude"} */ exc)}
  <div class="chips">
    {#each cats as c (c.id)}
      <button
        class={["chip", stateOf(s?.[inc] ?? [], s?.[exc] ?? [], c.id)]}
        onclick={() => cycle(inc, exc, c.id)}
        aria-label="{c.name}: {stateOf(s?.[inc] ?? [], s?.[exc] ?? [], c.id) || 'not chosen'}"
      >
        {#if stateOf(s?.[inc] ?? [], s?.[exc] ?? [], c.id) === "include"}<Icon name="check" size={14} />{:else if stateOf(s?.[inc] ?? [], s?.[exc] ?? [], c.id) === "exclude"}<Icon name="close" size={14} />{/if}{c.name}
      </button>
    {/each}
  </div>
{/snippet}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 28px;
    border-bottom: 1px solid var(--rule);
  }
  h1 {
    margin: 0;
    font-size: 24px;
    font-weight: 600;
    color: var(--ink);
  }
  .ok {
    color: var(--ok);
  }
  .err {
    margin: 0;
    padding: 10px 28px;
    color: var(--bad);
    font-size: 14px;
  }
  section {
    padding: 20px 28px;
    border-bottom: 1px solid var(--rule-soft);
    max-width: 720px;
  }
  h2 {
    margin: 0 0 12px;
  }
  p {
    margin: 0 0 12px;
    color: var(--muted);
    font-size: 14px;
  }
  .for {
    margin-top: 18px;
  }
  .note {
    margin: 10px 0 0;
    font-size: 12px;
  }
  .choice,
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .choice label,
  .chip {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 7px 12px;
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 14px;
    cursor: pointer;
  }
  .choice label.on,
  .chip.include {
    border-color: var(--accent);
    color: var(--ink);
  }
  .chip.exclude {
    border-color: var(--bad);
    color: var(--bad);
    text-decoration: line-through;
  }
  .choice input {
    accent-color: var(--accent);
    margin: 0;
  }
  .toggles {
    display: grid;
    gap: 14px;
    margin-top: 16px;
  }
  .toggle {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    font-size: 14px;
    color: var(--muted);
    cursor: pointer;
  }
  .toggle strong {
    color: var(--ink);
    font-weight: 500;
  }
  .toggle input {
    width: 18px;
    height: 18px;
    margin: 2px 0 0;
    flex-shrink: 0;
    accent-color: var(--accent);
  }
  .limit {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 16px;
    font-size: 14px;
    color: var(--muted);
  }
  select {
    font: inherit;
    padding: 5px 8px;
    border: 1px solid var(--rule-soft);
    border-radius: var(--radius);
    background: var(--panel);
    color: var(--ink);
  }
  @media (max-width: 760px) {
    header,
    section,
    .err {
      padding-left: 16px;
      padding-right: 16px;
    }
  }
</style>
